//! User-selected clients. Only jobs explicitly linked in TV Time can update an episode.
mod destination;
mod files;
mod legacy;
#[cfg(test)]
mod protocol_tests;
mod rtorrent;
mod tixati;
mod utorrent;
use crate::trakt::Outcome;
use base64::{Engine, engine::general_purpose::STANDARD};
pub use destination::Destination;
pub use files::FileEntry;
use reqwest::{Client, RequestBuilder, Response, header, multipart};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::time::Duration;
use url::Url;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Transmission,
    Qbit,
    Aria,
    Deluge,
    Rtorrent,
    Utorrent,
    Bigly,
    Ktorrent,
    Ttorrent,
    Tixati,
}
impl Kind {
    pub const ALL: [Self; 10] = [
        Self::Transmission,
        Self::Qbit,
        Self::Aria,
        Self::Deluge,
        Self::Rtorrent,
        Self::Utorrent,
        Self::Bigly,
        Self::Ktorrent,
        Self::Ttorrent,
        Self::Tixati,
    ];
    pub fn port(self) -> u16 {
        match self {
            Self::Transmission | Self::Bigly => 9091,
            Self::Qbit | Self::Rtorrent | Self::Utorrent | Self::Ktorrent => 8080,
            Self::Ttorrent => 1080,
            Self::Tixati => 8888,
            Self::Aria => 6800,
            Self::Deluge => 8112,
        }
    }
}
impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Transmission => "Transmission",
            Self::Qbit => "qBittorrent",
            Self::Aria => "aria2",
            Self::Deluge => "Deluge",
            Self::Rtorrent => "rTorrent",
            Self::Utorrent => "µTorrent / BitTorrent",
            Self::Bigly => "BiglyBT / Vuze",
            Self::Ttorrent => "tTorrent",
            Self::Tixati => "Tixati",
            Self::Ktorrent => "KTorrent",
        })
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Config {
    pub kind: Kind,
    pub host: String,
    pub user: String,
    pub password: String,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            kind: Kind::Transmission,
            host: "http://127.0.0.1:9091".into(),
            user: String::new(),
            password: String::new(),
        }
    }
}
impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.kind.fmt(f)
    }
}
pub fn endpoint(s: &str) -> Outcome<String> {
    let url = Url::parse(s.trim()).map_err(|_| "Enter a complete server URL.")?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || local && url.scheme() == "http")
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Use HTTPS or a local HTTP address. Enter credentials separately.".into());
    }
    Ok(url.as_str().trim_end_matches('/').into())
}
#[derive(Clone, Debug)]
pub struct Job {
    pub id: String,
    pub hash: String,
    pub name: String,
    pub progress: f64,
    pub paused: bool,
    pub complete: bool,
}
#[derive(Clone, Debug)]
pub enum Input {
    Magnet(String),
    File(Vec<u8>),
}
impl Input {
    pub fn hash(&self) -> Outcome<String> {
        match self {
            Self::Magnet(m) => {
                // A few clients split line-delimited magnet lists. A linked task must
                // always represent exactly one transfer.
                if m.chars().any(char::is_control) {
                    return Err("Paste one magnet link at a time.".into());
                }
                let u = Url::parse(m.trim()).map_err(|_| "Invalid magnet link.")?;
                if u.scheme() != "magnet" {
                    return Err("Choose a torrent file or paste a magnet link.".into());
                }
                for (_, v) in u.query_pairs().filter(|(k, _)| k == "xt") {
                    let lower = v.to_lowercase();
                    if let Some(hash) = lower.strip_prefix("urn:btih:") {
                        if hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                            return Ok(hash.into());
                        }
                        if hash.len() == 32
                            && let Ok(raw) =
                                data_encoding::BASE32.decode(hash.to_uppercase().as_bytes())
                        {
                            return Ok(data_encoding::HEXLOWER.encode(&raw));
                        }
                    }
                }
                Err("A BitTorrent v1 info hash is required.".into())
            }
            Self::File(bytes) => {
                file_hash(bytes).ok_or_else(|| "Invalid or unsupported torrent file.".into())
            }
        }
    }
}
fn file_hash(bytes: &[u8]) -> Option<String> {
    let mut decoder = bendy::decoding::Decoder::new(bytes).with_max_depth(64);
    let mut dict = decoder.next_object().ok()??.try_into_dictionary().ok()?;
    let mut hash = None;
    while let Some((key, val)) = dict.next_pair().ok()? {
        if key == b"info" {
            let info = val.try_into_dictionary().ok()?.into_raw().ok()?;
            if !has_v1_pieces(info)? {
                return None;
            }
            hash = Some(format!("{:x}", Sha1::digest(info)));
        }
    }
    drop(dict);
    if decoder.next_object().ok()?.is_some() {
        return None;
    }
    hash
}
/// The key must be in the info dictionary. A substring match can also
/// succeed on a filename or a comment in a v2-only torrent.
fn has_v1_pieces(info: &[u8]) -> Option<bool> {
    let mut decoder = bendy::decoding::Decoder::new(info).with_max_depth(64);
    let mut fields = decoder.next_object().ok()??.try_into_dictionary().ok()?;
    while let Some((name, value)) = fields.next_pair().ok()? {
        if name == b"pieces" {
            let digests = value.try_into_bytes().ok()?;
            return Some(!digests.is_empty() && digests.len().is_multiple_of(20));
        }
    }
    Some(false)
}
#[derive(Clone, Debug)]
pub enum Command {
    List,
    Add(Input),
    AddWith(Input, Destination),
    Set(String, bool),
    /// Remove only from the client queue. Never request local data deletion.
    Remove(String),
}
pub struct Remote {
    cfg: Config,
    http: Client,
    cookie: String,
    session: String,
}
async fn send(r: RequestBuilder) -> Outcome<Response> {
    r.send()
        .await
        .map_err(|_| "Client unavailable. Check the Web UI address and port.".into())
}
async fn ok(r: Response) -> Outcome<Response> {
    if !r.status().is_success() {
        return Err(format!(
            "Client returned HTTP {}. Check authorization.",
            r.status()
        ));
    }
    Ok(r)
}
async fn bytes(r: Response, limit: usize) -> Outcome<Vec<u8>> {
    let mut r = ok(r).await?;
    let mut buf = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|_| "Incomplete client response.")? {
        if chunk.len() > limit - buf.len() {
            return Err("Client response too large.".into());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}
async fn data(r: Response) -> Outcome<Value> {
    serde_json::from_slice(&bytes(r, 32 * 1024 * 1024).await?)
        .map_err(|_| "Unexpected client response.".into())
}
fn validate_id(kind: Kind, id: &str) -> Outcome<()> {
    // Reject bulk-action values such as qBittorrent's "all" and delimited lists.
    let valid_len = if kind == Kind::Aria {
        id.len() == 16
    } else {
        matches!(id.len(), 40 | 64)
    };
    if valid_len && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err("Choose a single transfer.".into())
    }
}

fn cookie(r: &Response) -> Outcome<String> {
    let s = r
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok()?.split(';').next())
        .collect::<Vec<_>>()
        .join("; ");
    if s.is_empty() {
        Err("Login failed. Check client credentials.".into())
    } else {
        Ok(s)
    }
}

impl Remote {
    pub async fn connect(mut cfg: Config) -> Outcome<Self> {
        cfg.host = endpoint(&cfg.host)?;
        let http = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;
        let mut remote = Self {
            cfg,
            http,
            cookie: String::new(),
            session: String::new(),
        };
        let c = &remote.cfg;
        if c.kind == Kind::Qbit && !c.user.is_empty() {
            let r = ok(send(
                remote
                    .qreq("auth/login", true)
                    .form(&[("username", &c.user), ("password", &c.password)]),
            )
            .await?)
            .await?;
            remote.cookie = cookie(&r)?;
        } else if c.kind == Kind::Ktorrent {
            remote.kt_login().await?;
        } else if c.kind == Kind::Utorrent {
            remote.ut_login().await?;
        } else if c.kind == Kind::Deluge {
            let r = ok(send(
                remote
                    .http
                    .post(format!("{}/json", c.host))
                    .json(&json!({"id":1,"method":"auth.login","params":[c.password]})),
            )
            .await?)
            .await?;
            remote.cookie = cookie(&r)?;
            if !flag(&data(r).await?["result"]) {
                return Err("Deluge rejected the password.".into());
            }
        }
        Ok(remote)
    }
    fn auth(&self, r: RequestBuilder) -> RequestBuilder {
        if self.cfg.user.is_empty() {
            r
        } else {
            r.basic_auth(&self.cfg.user, Some(&self.cfg.password))
        }
    }
    fn qreq(&self, path: &str, post: bool) -> RequestBuilder {
        let c = &self.cfg;
        let url = format!("{}/api/v2/{path}", c.host);
        let mut r = if post {
            self.http.post(url)
        } else {
            self.http.get(url)
        }
        .header(header::REFERER, format!("{}/", c.host));
        if !self.cookie.is_empty() {
            r = r.header(header::COOKIE, &self.cookie)
        } else if c.user.is_empty() && !c.password.is_empty() {
            r = r.bearer_auth(&c.password)
        }
        r
    }
    async fn transmission(&mut self, method: &str, args: Value) -> Outcome<Value> {
        for _ in 0..2 {
            let path = if self.cfg.host.ends_with("/rpc") {
                self.cfg.host.clone()
            } else {
                format!("{}/transmission/rpc", self.cfg.host)
            };
            let req = self
                .http
                .post(path)
                .header("X-Transmission-Session-Id", &self.session)
                .json(&json!({"method":method,"arguments":args}));
            let res = send(self.auth(req)).await?;
            if res.status() == 409 {
                self.session = res
                    .headers()
                    .get("X-Transmission-Session-Id")
                    .and_then(|s| s.to_str().ok())
                    .ok_or("Missing Transmission session.")?
                    .into();
                continue;
            }
            let value = data(res).await?;
            if value["result"] != "success" {
                return Err("Transmission rejected the request.".into());
            }
            return Ok(value["arguments"].clone());
        }
        Err("Transmission session negotiation failed.".into())
    }
    async fn rpc(&self, method: &str, mut params: Vec<Value>) -> Outcome<Value> {
        let aria = self.cfg.kind == Kind::Aria;
        if aria && !self.cfg.password.is_empty() {
            params.insert(0, json!(format!("token:{}", self.cfg.password)));
        }
        let path = if aria { "jsonrpc" } else { "json" };
        let mut body = json!({"method":method,"params":params,"id":1});
        if aria {
            body["jsonrpc"] = json!("2.0")
        }
        let mut req = self
            .http
            .post(format!("{}/{path}", self.cfg.host))
            .json(&body);
        if !self.cookie.is_empty() {
            req = req.header(header::COOKIE, &self.cookie)
        }
        let v = data(send(req).await?).await?;
        if !v["error"].is_null() || v.get("result").is_none() {
            return Err(format!("{} rejected the request.", self.cfg.kind));
        }
        Ok(v["result"].clone())
    }
    pub async fn list(&mut self) -> Outcome<Vec<Job>> {
        let mut jobs = vec![];
        match self.cfg.kind {
            Kind::Ktorrent => jobs = self.kt_list().await?,
            Kind::Tixati => jobs = self.tx_list().await?,
            Kind::Ttorrent => jobs = self.tt_list().await?,
            Kind::Rtorrent => jobs = self.rt_list().await?,
            Kind::Utorrent => jobs = self.ut_list().await?,
            Kind::Transmission | Kind::Bigly => {
                let response=self.transmission("torrent-get",json!({"fields":["hashString","name","percentDone","status","metadataPercentComplete"]})).await?;
                for v in array(&response["torrents"])? {
                    let hash = string(&v["hashString"])?;
                    let progress = v["percentDone"].as_f64().unwrap_or_default();
                    jobs.push(Job {
                        id: hash.clone(),
                        hash,
                        name: string(&v["name"])?,
                        progress,
                        paused: v["status"] == 0,
                        complete: progress >= 1.0
                            && v["metadataPercentComplete"].as_f64().unwrap_or(1.) >= 1.,
                    });
                }
            }
            Kind::Qbit => {
                for v in array(&data(send(self.qreq("torrents/info", false)).await?).await?)? {
                    let hash = string(&v["hash"])?;
                    let progress = v["progress"].as_f64().unwrap_or_default();
                    let state = v["state"].as_str().unwrap_or_default();
                    jobs.push(Job {
                        id: hash.clone(),
                        hash,
                        name: string(&v["name"])?,
                        progress,
                        paused: state.starts_with("paused") || state.starts_with("stopped"),
                        complete: progress >= 1.0 && !matches!(state, "error" | "missingFiles"),
                    });
                }
            }
            Kind::Aria => {
                for (method, args) in [
                    ("aria2.tellActive", vec![]),
                    ("aria2.tellWaiting", vec![json!(0), json!(1000)]),
                    ("aria2.tellStopped", vec![json!(0), json!(1000)]),
                ] {
                    for v in array(&self.rpc(method, args).await?)? {
                        let Some(hash) = v["infoHash"].as_str() else {
                            continue;
                        };
                        let bytes = |key: &str| {
                            v[key]
                                .as_str()
                                .and_then(|s| s.parse::<f64>().ok())
                                .unwrap_or(0.)
                        };
                        let total = bytes("totalLength");
                        let progress = bytes("completedLength") / total.max(1.);
                        let name = v["bittorrent"]["info"]["name"]
                            .as_str()
                            .unwrap_or("Resolving metadata")
                            .into();
                        jobs.push(Job {
                            id: string(&v["gid"])?,
                            hash: hash.to_lowercase(),
                            name,
                            progress,
                            paused: v["status"] == "paused",
                            complete: total > 0.
                                && progress >= 1.
                                && (v["status"] == "complete" || v["seeder"] == "true"),
                        })
                    }
                }
            }
            Kind::Deluge => {
                let v = self
                    .rpc(
                        "core.get_torrents_status",
                        vec![
                            json!({}),
                            json!(["name", "progress", "paused", "is_finished"]),
                        ],
                    )
                    .await?;
                for (hash, v) in v
                    .as_object()
                    .ok_or("Deluge Web UI needs a connected daemon.")?
                {
                    jobs.push(Job {
                        id: hash.clone(),
                        hash: hash.clone(),
                        name: string(&v["name"])?,
                        progress: v["progress"].as_f64().unwrap_or(0.) / 100.,
                        paused: flag(&v["paused"]),
                        complete: flag(&v["is_finished"]),
                    });
                }
            }
        }
        for job in &mut jobs {
            job.hash.make_ascii_lowercase();
        }
        Ok(jobs)
    }
    pub async fn execute(&mut self, cmd: &Command) -> Outcome<Vec<Job>> {
        match cmd {
            Command::List => {}
            Command::Add(input) | Command::AddWith(input, _) => {
                let defaults = Destination::default();
                let destination = if let Command::AddWith(_, options) = cmd {
                    options
                } else {
                    &defaults
                };
                destination.validate(self.cfg.kind)?;
                let folder =
                    (!destination.folder.is_empty()).then_some(destination.folder.as_str());
                let hash = input.hash()?;
                let current = self.list().await?;
                if current.iter().any(|v| v.hash == hash) {
                    return Ok(current);
                }
                match self.cfg.kind {
                    Kind::Ktorrent => self.kt_add(input).await?,
                    Kind::Tixati => self.tx_add(input).await?,
                    Kind::Ttorrent => self.tt_add(input).await?,
                    Kind::Rtorrent => self.rt_add(input).await?,
                    Kind::Utorrent => self.ut_add(input).await?,
                    Kind::Transmission | Kind::Bigly => {
                        let mut payload = match input {
                            Input::Magnet(m) => json!({"filename":m}),
                            Input::File(b) => json!({"metainfo":STANDARD.encode(b)}),
                        };
                        if let Some(dir) = folder {
                            payload["download-dir"] = json!(dir);
                        }
                        self.transmission("torrent-add", payload).await?;
                    }
                    Kind::Qbit => {
                        let mut form = multipart::Form::new();
                        if let Some(dir) = folder {
                            // Automatic management can override the requested save path.
                            form = form
                                .text("savepath", dir.to_owned())
                                .text("autoTMM", "false");
                        }
                        if !destination.category.is_empty() {
                            form = form.text("category", destination.category.clone());
                        }
                        let form = match input {
                            Input::Magnet(m) => form.text("urls", m.clone()),
                            Input::File(b) => form.part(
                                "torrents",
                                multipart::Part::bytes(b.clone())
                                    .file_name("episode.torrent")
                                    .mime_str("application/x-bittorrent")
                                    .unwrap(),
                            ),
                        };
                        let r = ok(send(self.qreq("torrents/add", true).multipart(form)).await?)
                            .await?;
                        if r.text().await.unwrap_or_default().trim() == "Fails." {
                            return Err("qBittorrent could not add the torrent.".into());
                        }
                    }
                    Kind::Aria => {
                        let (method, mut args) = match input {
                            Input::Magnet(m) => ("aria2.addUri", vec![json!([m])]),
                            Input::File(b) => ("aria2.addTorrent", vec![json!(STANDARD.encode(b))]),
                        };
                        if let Some(dir) = folder {
                            // addTorrent places the optional web seeds before options.
                            if matches!(input, Input::File(_)) {
                                args.push(json!([]));
                            }
                            args.push(json!({"dir":dir}));
                        }
                        self.rpc(method, args).await?;
                    }
                    Kind::Deluge => {
                        let options = folder
                            .map(|dir| json!({"download_location":dir}))
                            .unwrap_or_else(|| json!({}));
                        match input {
                            Input::Magnet(m) => {
                                self.rpc("core.add_torrent_magnet", vec![json!(m), options])
                                    .await?
                            }
                            Input::File(b) => {
                                self.rpc(
                                    "core.add_torrent_file",
                                    vec![
                                        json!("episode.torrent"),
                                        json!(STANDARD.encode(b)),
                                        options,
                                    ],
                                )
                                .await?
                            }
                        };
                    }
                }
                for delay in [150, 400, 900, 1500] {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    let jobs = self.list().await?;
                    if jobs.iter().any(|v| v.hash == hash) {
                        return Ok(jobs);
                    }
                }
                return Err(
                    "Client has not confirmed this hash yet. Refresh before retrying.".into(),
                );
            }
            Command::Remove(id) => {
                validate_id(self.cfg.kind, id)?;
                self.remove(id).await?;
            }
            Command::Set(id, resume) => {
                validate_id(self.cfg.kind, id)?;
                match self.cfg.kind {
                    Kind::Ktorrent => {
                        self.kt_set(id, if *resume { "start" } else { "stop" })
                            .await?
                    }
                    Kind::Tixati => self.tx_set(id, Some(*resume)).await?,
                    Kind::Ttorrent => {
                        self.tt_set(if *resume { "resume" } else { "pause" }, id)
                            .await?
                    }
                    Kind::Rtorrent => {
                        self.rt_action(id, if *resume { "d.start" } else { "d.stop" })
                            .await?
                    }
                    Kind::Utorrent => {
                        self.ut_action(id, if *resume { "start" } else { "pause" })
                            .await?;
                    }
                    Kind::Transmission | Kind::Bigly => {
                        self.transmission(
                            if *resume {
                                "torrent-start"
                            } else {
                                "torrent-stop"
                            },
                            json!({"ids":[id]}),
                        )
                        .await?;
                    }
                    Kind::Qbit => {
                        let endpoints = if *resume {
                            ["start", "resume"]
                        } else {
                            ["stop", "pause"]
                        };
                        for (i, route) in endpoints.into_iter().enumerate() {
                            let r = send(
                                self.qreq(&format!("torrents/{route}"), true)
                                    .form(&[("hashes", id)]),
                            )
                            .await?;
                            if i == 0 && r.status() == 404 {
                                continue;
                            }
                            ok(r).await?;
                            break;
                        }
                    }
                    Kind::Aria => {
                        self.rpc(
                            if *resume {
                                "aria2.unpause"
                            } else {
                                "aria2.pause"
                            },
                            vec![json!(id)],
                        )
                        .await?;
                    }
                    Kind::Deluge => {
                        self.rpc(
                            if *resume {
                                "core.resume_torrent"
                            } else {
                                "core.pause_torrent"
                            },
                            vec![json!([id])],
                        )
                        .await?;
                    }
                }
            }
        }
        let jobs = self.list().await?;
        if self.cfg.kind == Kind::Tixati {
            // A legacy HTML endpoint may return 200 for a failed form. Check
            // the observed queue state instead of reporting a false success.
            let confirmed = match cmd {
                Command::Set(id, resume) => jobs
                    .iter()
                    .any(|j| j.id.eq_ignore_ascii_case(id) && j.paused != *resume),
                Command::Remove(id) => !jobs.iter().any(|j| j.id.eq_ignore_ascii_case(id)),
                _ => true,
            };
            if !confirmed {
                return Err("Tixati has not confirmed the change. Refresh before retrying.".into());
            }
        }
        Ok(jobs)
    }
    async fn remove(&mut self, id: &str) -> Outcome<()> {
        match self.cfg.kind {
            Kind::Transmission | Kind::Bigly => {
                self.transmission(
                    "torrent-remove",
                    json!({"ids":[id],"delete-local-data":false}),
                )
                .await?;
            }
            Kind::Qbit => {
                ok(send(
                    self.qreq("torrents/delete", true)
                        .form(&[("hashes", id), ("deleteFiles", "false")]),
                )
                .await?)
                .await?;
            }
            Kind::Deluge => {
                if self
                    .rpc("core.remove_torrent", vec![json!(id), json!(false)])
                    .await?
                    == false
                {
                    return Err("Deluge could not remove this transfer.".into());
                }
            }
            Kind::Aria => {
                let status = self
                    .rpc("aria2.tellStatus", vec![json!(id), json!(["status"])])
                    .await?;
                if !matches!(
                    status["status"].as_str(),
                    Some("complete" | "removed" | "error")
                ) {
                    self.rpc("aria2.remove", vec![json!(id)]).await?;
                }
                self.rpc("aria2.removeDownloadResult", vec![json!(id)])
                    .await?;
            }
            Kind::Ktorrent => self.kt_set(id, "remove").await?,
            Kind::Tixati => self.tx_set(id, None).await?,
            Kind::Ttorrent => self.tt_set("delete", id).await?,
            Kind::Rtorrent => self.rt_action(id, "d.erase").await?,
            Kind::Utorrent => {
                self.ut_action(id, "remove").await?;
            }
        }
        Ok(())
    }
}
fn flag(v: &Value) -> bool {
    v == true
}
fn string(v: &Value) -> Outcome<String> {
    v.as_str()
        .map(str::to_owned)
        .ok_or_else(|| "Missing client field.".into())
}
fn array(v: &Value) -> Outcome<&Vec<Value>> {
    v.as_array()
        .ok_or_else(|| "Unexpected transfer list.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_endpoints_and_hashes() {
        assert!(endpoint("http://user:pass@example.org").is_err());
        assert!(endpoint("http://192.168.1.2").is_err());
        assert!(endpoint("https://client.example.org/proxy").is_ok());
        let hex = "0123456789012345678901234567890123456789";
        assert_eq!(
            Input::Magnet(format!("magnet:?xt=urn:btih:{hex}"))
                .hash()
                .unwrap(),
            hex
        );
        assert!(Input::Magnet("https://example.org/".into()).hash().is_err());
        assert!(Input::File(vec![0; 50]).hash().is_err());
    }
    #[tokio::test]
    #[ignore = "Only run against a disposable client with the private test fixture."]
    async fn disposable_client() {
        let kind = match std::env::var("QA_KIND").unwrap().as_str() {
            "qbit" => Kind::Qbit,
            "aria" => Kind::Aria,
            "transmission" => Kind::Transmission,
            "deluge" => Kind::Deluge,
            "rtorrent" => Kind::Rtorrent,
            "utorrent" => Kind::Utorrent,
            "bigly" => Kind::Bigly,
            "ktorrent" => Kind::Ktorrent,
            "ttorrent" => Kind::Ttorrent,
            "tixati" => Kind::Tixati,
            _ => panic!(),
        };
        let cfg = Config {
            kind,
            host: format!(
                "http://127.0.0.1:{}",
                std::env::var("QA_PORT").unwrap().parse::<u16>().unwrap()
            ),
            user: std::env::var("QA_USER").unwrap_or_default(),
            password: std::env::var("QA_PASSWORD").unwrap_or_default(),
        };
        let mut client = Remote::connect(cfg).await.unwrap();
        let input = Input::File(std::fs::read(std::env::var("QA_TORRENT").unwrap()).unwrap());
        let hash = input.hash().unwrap();
        let command = match std::env::var("QA_FOLDER") {
            Ok(folder) => Command::AddWith(
                input,
                Destination {
                    folder,
                    category: std::env::var("QA_CATEGORY").unwrap_or_default(),
                },
            ),
            Err(_) => Command::Add(input),
        };
        let list = client.execute(&command).await.unwrap();
        let target = list.iter().find(|j| j.hash == hash).unwrap();
        let id = target.id.clone();
        assert_eq!(
            client
                .execute(&command)
                .await
                .unwrap()
                .iter()
                .filter(|j| j.hash == hash)
                .count(),
            1
        );
        async fn wait(client: &mut Remote, hash: &str, until: impl Fn(&Job) -> bool) {
            for _ in 0..30 {
                let jobs = client.list().await.unwrap();
                if jobs.iter().any(|j| j.hash == hash && until(j)) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            panic!("Expected transfer state was not reached")
        }
        wait(&mut client, &hash, |j| j.complete).await;
        let files = client.files(&id).await.unwrap();
        assert!(!files.is_empty());
        assert!(
            files
                .iter()
                .all(|f| !f.name.is_empty() && f.size > 0 && f.progress >= 1.)
        );
        client
            .execute(&Command::Set(id.clone(), false))
            .await
            .unwrap();
        wait(&mut client, &hash, |j| j.paused).await;
        client
            .execute(&Command::Set(id.clone(), true))
            .await
            .unwrap();
        wait(&mut client, &hash, |j| !j.paused).await;
        if std::env::var("QA_REMOVE").as_deref() == Ok("1") {
            assert!(
                !client
                    .execute(&Command::Remove(id))
                    .await
                    .unwrap()
                    .iter()
                    .any(|j| j.hash == hash)
            );
        }
    }
}
