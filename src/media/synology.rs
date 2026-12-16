//! Optional control of legacy Video Station servers. Resolve the advertised
//! methods on the configured origin before sending any account details.
use super::{Event as MediaEvent, Msg, Result, message};
use iced::Task;
use reqwest::{Client, Url};
use serde_json::Value;
use std::{sync::Arc, time::Duration};

const AUTH: &str = "SYNO.API.Auth";
const DEVICES: &str = "SYNO.VideoController.Device";
const FOLDER: &str = "SYNO.VideoStation.Folder";
const PLAY: &str = "SYNO.VideoController.Playback";
const LIBRARY: &str = "SYNO.VideoStation2.Library";
const UNSUPPORTED: &str = "This server does not offer compatible Video Station playback. Mount its shared folder and choose a video from it instead.";

fn origin(input: &str) -> Result<Url> {
    let mut url =
        Url::parse(input.trim()).map_err(|_| "Enter your DSM address, including https://.")?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if !(url.scheme() == "https" || local && url.scheme() == "http")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err("Use an HTTPS server address without a path or embedded credentials.".into());
    }
    url.set_path("/webapi/");
    Ok(url)
}

fn endpoint(info: &Value, api: &str, version: u64) -> Result<String> {
    let data = &info[api];
    let path = data["path"].as_str().ok_or(UNSUPPORTED)?;
    if !path.ends_with(".cgi")
        || !path.split('/').all(|s| {
            !s.is_empty()
                && !s.starts_with('.')
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
        })
        || data["minVersion"].as_u64().unwrap_or(1) > version
        || data["maxVersion"].as_u64().is_none_or(|max| max < version)
    {
        return Err(UNSUPPORTED.into());
    }
    Ok(path.into())
}

async fn post(
    client: &Client,
    root: &Url,
    path: &str,
    api: &str,
    version: u64,
    method: &str,
    args: &[(&str, &str)],
) -> Result<Value> {
    let url = root.join(path).map_err(|_| UNSUPPORTED)?;
    if root.origin() != url.origin() || !url.path().starts_with("/webapi/") {
        return Err(UNSUPPORTED.into());
    }
    let v = version.to_string();
    let mut fields = vec![("api", api), ("method", method), ("version", &v)];
    fields.extend_from_slice(args);
    let mut response = client
        .post(url)
        .form(&fields)
        .send()
        .await
        .map_err(|_| "Cannot reach DSM. Check the address and certificate.")?;
    if !response.status().is_success() {
        return Err(format!("DSM returned HTTP {}.", response.status().as_u16()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Incomplete DSM response.")?
    {
        if body.len() + chunk.len() > 4_000_000 {
            return Err("DSM response exceeds 4 MB.".into());
        }
        body.extend_from_slice(&chunk);
    }
    let mut data: Value =
        serde_json::from_slice(&body).map_err(|_| "This address did not return a DSM response.")?;
    if data["success"] != true {
        return Err(match data["error"]["code"].as_u64() {
            Some(102..=104) => UNSUPPORTED,
            Some(106 | 107) => "DSM session expired. Disconnect and sign in again.",
            Some(403 | 404) => "DSM requests a valid verification code.",
            Some(400..=499 | 105) => "Sign-in or access denied. Check the account and permissions.",
            _ => "DSM could not complete this request.",
        }
        .into());
    }
    Ok(data["data"].take())
}

#[derive(Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub folder: bool,
}
impl std::fmt::Display for Item {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.title)
    }
}
fn items(data: &Value, key: &str) -> Result<Vec<Item>> {
    Ok(data[key]
        .as_array()
        .ok_or(UNSUPPORTED)?
        .iter()
        .filter_map(|v| {
            if key == "objects" && !matches!(v["type"].as_str(), Some("file" | "folder")) {
                return None;
            }
            let id = match &v["id"] {
                Value::String(s) if !s.is_empty() => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => return None,
            };
            let title = v["title"]
                .as_str()
                .or_else(|| v["name"].as_str())?
                .to_owned();
            Some(Item {
                id,
                title,
                folder: v["type"] == "folder",
            })
        })
        .collect())
}

pub struct Session {
    client: Client,
    root: Url,
    routes: Value,
    sid: String,
    csrf: String,
}
impl Session {
    async fn connect(host: String, user: String, pass: String, otp: String) -> Result<Browser> {
        let root = origin(&host)?;
        let client = Client::builder()
            .timeout(Duration::from_secs(16))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "Cannot create DSM client.")?;
        let routes = post(
            &client,
            &root,
            "query.cgi",
            "SYNO.API.Info",
            1,
            "query",
            &[("query", "all")],
        )
        .await?;
        for (api, version) in [(DEVICES, 1), (FOLDER, 1), (PLAY, 2)] {
            endpoint(&routes, api, version)?;
        }
        let version = if otp.is_empty() && endpoint(&routes, AUTH, 2).is_ok() {
            2
        } else {
            3
        };
        let auth = endpoint(&routes, AUTH, version)?;
        let mut credentials = vec![
            ("account", user.as_str()),
            ("passwd", pass.as_str()),
            ("session", "VideoStation"),
            ("format", "sid"),
        ];
        if !otp.is_empty() {
            credentials.push(("otp_code", otp.as_str()));
        }
        let data = post(&client, &root, &auth, AUTH, version, "login", &credentials).await?;
        let sid = data["sid"]
            .as_str()
            .filter(|v| !v.is_empty())
            .ok_or("DSM did not return a session.")?
            .to_owned();
        let csrf = data["synotoken"].as_str().unwrap_or_default().to_owned();
        let session = Arc::new(Self {
            client,
            root,
            routes,
            sid,
            csrf,
        });
        let initial = Browser::load(session.clone()).await;
        if initial.is_err() {
            session.logout().await
        }
        initial
    }
    async fn call(
        &self,
        api: &str,
        version: u64,
        method: &str,
        args: &[(&str, &str)],
    ) -> Result<Value> {
        let path = endpoint(&self.routes, api, version)?;
        let mut params = args.to_vec();
        params.push(("_sid", &self.sid));
        if !self.csrf.is_empty() {
            params.push(("SynoToken", &self.csrf))
        }
        post(
            &self.client,
            &self.root,
            &path,
            api,
            version,
            method,
            &params,
        )
        .await
    }
    async fn logout(&self) {
        let v = if endpoint(&self.routes, AUTH, 2).is_ok() {
            2
        } else {
            3
        };
        let _ = self
            .call(AUTH, v, "logout", &[("session", "VideoStation")])
            .await;
    }
    async fn folder(&self, library: &str, id: &str, offset: usize) -> Result<Vec<Item>> {
        let data = self
            .call(
                FOLDER,
                1,
                "list",
                &[
                    ("type", "tvshow"),
                    ("id", id),
                    ("library_id", library),
                    ("sort_by", "title"),
                    ("sort_direction", "asc"),
                    ("offset", &offset.to_string()),
                    ("limit", "100"),
                ],
            )
            .await?;
        items(&data, "objects")
    }
    async fn play(&self, device: &Item, file: &Item) -> Result<()> {
        if file.folder {
            return Err("Select a video file.".into());
        }
        self.call(
            PLAY,
            2,
            "play",
            &[
                ("id", &device.id),
                ("title", &device.title),
                ("file_id", &file.id),
                ("position", "0"),
            ],
        )
        .await?;
        Ok(())
    }
}

#[derive(Clone)]
pub struct Browser {
    pub session: Arc<Session>,
    pub devices: Vec<Item>,
    pub device: Option<Item>,
    pub libraries: Vec<Item>,
    pub library: Option<Item>,
    pub trail: Vec<Item>,
    pub entries: Vec<Item>,
    pub offset: usize,
}
impl Browser {
    async fn load(session: Arc<Session>) -> Result<Self> {
        let devices = items(&session.call(DEVICES, 1, "list", &[]).await?, "devices")?;
        if devices.is_empty() {
            return Err("Video Station found no players. Turn on a compatible device or use a mounted folder.".into());
        }
        let mut libraries = vec![Item {
            id: "0".into(),
            title: "All libraries".into(),
            folder: true,
        }];
        if endpoint(&session.routes, LIBRARY, 1).is_ok()
            && let Ok(d) = session
                .call(LIBRARY, 1, "list", &[("offset", "0"), ("limit", "100")])
                .await
        {
            libraries.extend(
                items(&d, "libraries")
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|v| v.id != "0"),
            );
        }
        let entries = session.folder("0", "", 0).await?;
        Ok(Self {
            session,
            devices,
            device: None,
            library: libraries.first().cloned(),
            libraries,
            entries,
            trail: vec![],
            offset: 0,
        })
    }
    async fn update(mut self, action: Action) -> Result<Self> {
        match action {
            Action::Folder(i) if self.entries.get(i).is_some_and(|v| v.folder) => {
                self.trail.push(self.entries[i].clone());
                self.offset = 0;
            }
            Action::Up => {
                self.trail.pop();
                self.offset = 0;
            }
            Action::Library(item) if self.libraries.contains(&item) => {
                self.library = Some(item);
                self.trail.clear();
                self.offset = 0;
            }
            Action::Next => self.offset += 100,
            Action::Prev => self.offset = self.offset.saturating_sub(100),
            _ => return Err("Choose a valid folder.".into()),
        }
        let folder = self.trail.last().map_or("", |v| v.id.as_str());
        let lib = self.library.as_ref().map_or("0", |v| v.id.as_str());
        self.entries = self.session.folder(lib, folder, self.offset).await?;
        Ok(self)
    }
}

#[derive(Default)]
pub struct State {
    pub expanded: bool,
    pub host: String,
    pub account: String,
    pub password: String,
    pub otp: String,
    pub browser: Option<Browser>,
    pub pending: bool,
    pub notice: String,
    epoch: u64,
}

#[derive(Clone)]
pub enum Action {
    Toggle,
    Host(String),
    Account(String),
    Password(String),
    Otp(String),
    Connect,
    Disconnect,
    Device(Item),
    Library(Item),
    Folder(usize),
    Up,
    Next,
    Prev,
    Play(usize),
    Loaded(u64, Result<Browser>),
    Played(u64, Result<()>),
    LoggedOut,
}
pub fn event(a: Action) -> MediaEvent {
    MediaEvent::Synology(Box::new(a))
}
fn logout(browser: Browser) -> Task<Msg> {
    Task::perform(async move { browser.session.logout().await }, |_| {
        message(event(Action::LoggedOut))
    })
}
impl State {
    pub fn close(&mut self) -> Task<Msg> {
        self.epoch = self.epoch.wrapping_add(1);
        self.password.clear();
        self.otp.clear();
        self.notice.clear();
        self.pending = false;
        self.expanded = false;
        self.browser.take().map(logout).unwrap_or_default()
    }
    pub fn handle(&mut self, a: Action) -> Task<Msg> {
        use Action::*;
        match a {
            Toggle if self.expanded => return self.close(),
            Toggle => self.expanded = true,
            Disconnect => {
                let job = self.close();
                self.expanded = true;
                return job;
            }
            Loaded(epoch, res) if epoch == self.epoch => {
                self.pending = false;
                match res {
                    Ok(b) => {
                        self.browser = Some(b);
                        self.notice.clear()
                    }
                    Err(e) => self.notice = e,
                }
            }
            Loaded(_, Ok(b)) => return logout(b),
            Played(epoch, res) if epoch == self.epoch => {
                self.pending = false;
                self.notice = res
                    .err()
                    .unwrap_or_else(|| "Playback requested on the selected device.".into())
            }
            _ if self.pending || !self.expanded => {}
            Host(v) => self.host = v,
            Account(v) => self.account = v,
            Password(v) => self.password = v,
            Otp(v) => self.otp = v,
            Device(d) => {
                if let Some(b) = &mut self.browser
                    && b.devices.contains(&d)
                {
                    b.device = Some(d)
                }
            }
            Connect if self.browser.is_none() => {
                let (host, user, pass, otp) = (
                    self.host.clone(),
                    self.account.clone(),
                    std::mem::take(&mut self.password),
                    std::mem::take(&mut self.otp),
                );
                let epoch = self.begin();
                return Task::perform(Session::connect(host, user, pass, otp), move |r| {
                    message(event(Loaded(epoch, r)))
                });
            }
            Play(i) => {
                if let Some(b) = &self.browser
                    && let Some(file) = b.entries.get(i).filter(|v| !v.folder).cloned()
                    && let Some(device) = b.device.clone()
                {
                    let session = b.session.clone();
                    let epoch = self.begin();
                    return Task::perform(
                        async move { session.play(&device, &file).await },
                        move |r| message(event(Played(epoch, r))),
                    );
                }
            }
            Folder(_) | Up | Library(_) | Prev | Next => {
                if let Some(b) = self.browser.clone() {
                    let epoch = self.begin();
                    return Task::perform(b.update(a), move |r| message(event(Loaded(epoch, r))));
                }
            }
            _ => {}
        }
        Task::none()
    }
    fn begin(&mut self) -> u64 {
        self.pending = true;
        self.notice.clear();
        self.epoch = self.epoch.wrapping_add(1);
        self.epoch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::StreamExt;
    use iced_test::runtime::{Action as Output, task::into_stream};
    use serde_json::json;
    use wiremock::{
        Mock, MockServer, Request, ResponseTemplate,
        matchers::{method, path},
    };

    fn field(req: &Request, key: &str) -> String {
        url::form_urlencoded::parse(&req.body)
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default()
    }
    async fn route(
        server: &MockServer,
        endpoint: &str,
        api: &'static str,
        action: &'static str,
        folder: Option<&'static str>,
        data: Value,
    ) {
        Mock::given(method("POST"))
            .and(path(format!("/webapi/{endpoint}")))
            .and(move |r: &Request| {
                field(r, "api") == api
                    && field(r, "method") == action
                    && folder.is_none_or(|id| field(r, "id") == id)
            })
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"success":true,"data":data})),
            )
            .expect(1)
            .mount(server)
            .await;
    }
    async fn drive(state: &mut State, a: Action) {
        let task = state.handle(a);
        if let Some(mut stream) = into_stream(task) {
            while let Some(output) = stream.next().await {
                if let Output::Output(Msg::Media(ev)) = output
                    && let MediaEvent::Synology(next) = *ev
                {
                    let _ = state.handle(*next);
                }
            }
        }
    }
    #[tokio::test]
    async fn discover_sign_in_browse_explicit_player_and_logout() {
        let s = MockServer::start().await;
        route(
            &s,
            "query.cgi",
            "SYNO.API.Info",
            "query",
            None,
            json!({
                AUTH:{"path":"auth.cgi","minVersion":1,"maxVersion":6},
                PLAY:{"path":"controller.cgi","maxVersion":2},
                DEVICES:{"path":"controller.cgi","maxVersion":1},
                LIBRARY:{"path":"entry.cgi","maxVersion":1},
                FOLDER:{"path":"VideoStation/video.cgi","maxVersion":2}
            }),
        )
        .await;
        route(
            &s,
            "auth.cgi",
            AUTH,
            "login",
            None,
            json!({"sid":"demo-session","synotoken":"demo-token"}),
        )
        .await;
        route(&s, "auth.cgi", AUTH, "logout", None, json!({})).await;
        route(
            &s,
            "entry.cgi",
            LIBRARY,
            "list",
            None,
            json!({"libraries":[{"id":14,"title":"Series"}]}),
        )
        .await;
        route(&s,"controller.cgi",DEVICES,"list",None,json!({"devices":[{"id":"dev1","title":"Living room"},{"id":"dev2","title":"Test player"}]})).await;
        route(
            &s,
            "VideoStation/video.cgi",
            FOLDER,
            "list",
            Some(""),
            json!({"objects":[{"id":7,"title":"Shows","type":"folder"}]}),
        )
        .await;
        route(
            &s,
            "VideoStation/video.cgi",
            FOLDER,
            "list",
            Some("7"),
            json!({"objects":[{"id":22,"title":"Episode","type":"file"}]}),
        )
        .await;
        route(&s, "controller.cgi", PLAY, "play", Some("dev2"), json!({})).await;
        let mut state = State {
            expanded: true,
            host: s.uri(),
            account: "sample".into(),
            password: "sample & data".into(),
            otp: "432100".into(),
            ..Default::default()
        };
        drive(&mut state, Action::Connect).await;
        assert!(state.password.is_empty() && state.otp.is_empty());
        let browser = state.browser.as_ref().unwrap();
        assert_eq!(browser.libraries.len(), 2);
        let device = browser.devices[1].clone();
        drive(&mut state, Action::Folder(0)).await;
        assert_eq!(state.browser.as_ref().unwrap().trail.len(), 1);
        drive(&mut state, Action::Play(0)).await;
        assert!(state.notice.is_empty());
        drive(&mut state, Action::Device(device)).await;
        drive(&mut state, Action::Play(0)).await;
        assert!(state.notice.contains("Playback requested"));
        drive(&mut state, Action::Disconnect).await;
        assert!(state.browser.is_none());
        let calls = s.received_requests().await.unwrap();
        assert_eq!(calls.len(), 8);
        assert!(calls.iter().all(|r| r.url.query().is_none()));
        assert_eq!(field(&calls[1], "passwd"), "sample & data");
        assert_eq!(field(&calls[1], "otp_code"), "432100");
        assert_eq!(field(&calls[1], "version"), "3");
        assert_eq!(field(&calls[6], "file_id"), "22");
        assert_eq!(field(&calls[6], "version"), "2");
        for call in &calls[2..] {
            assert_eq!(field(call, "_sid"), "demo-session");
            assert_eq!(field(call, "SynoToken"), "demo-token");
            assert!(field(call, "passwd").is_empty())
        }
    }
    #[tokio::test]
    async fn missing_station_recommends_mount_without_sending_password() {
        let s = MockServer::start().await;
        route(
            &s,
            "query.cgi",
            "SYNO.API.Info",
            "query",
            None,
            json!({AUTH:{"path":"auth.cgi","maxVersion":7}}),
        )
        .await;
        let result =
            Session::connect(s.uri(), "demo".into(), "example".into(), String::new()).await;
        assert_eq!(result.err().unwrap(), UNSUPPORTED);
        let calls = s.received_requests().await.unwrap();
        assert_eq!(calls.len(), 1);
        assert!(field(&calls[0], "passwd").is_empty());
    }
    #[test]
    fn no_credentials_or_untrusted_paths_in_requests() {
        assert!(origin("https://nas.example:5001").is_ok());
        assert!(origin("http://127.0.0.1:5000").is_ok());
        for invalid in [
            "http://nas.example:5000",
            "https://user:pass@nas.example",
            "https://nas.example/other",
            "https://nas.example/?sid=private",
        ] {
            assert!(origin(invalid).is_err());
        }
        for path in [
            "https://elsewhere.example/auth.cgi",
            "//other/login.cgi",
            "../auth.cgi",
            "%2e%2e/auth.cgi",
            "auth.cgi?x=1",
        ] {
            assert!(endpoint(&json!({AUTH:{"path":path,"maxVersion":6}}), AUTH, 2).is_err())
        }
        assert!(endpoint(&json!({PLAY:{"path":"entry.cgi","maxVersion":1}}), PLAY, 2).is_err());
        assert!(
            !format!("{:?}", message(event(Action::Password("secret".into())))).contains("secret")
        );
    }
}
