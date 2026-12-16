//! µTorrent and BitTorrent Classic WebUI. Requests need a per-session token and cookie.
use super::*;

fn token(page: &str) -> Outcome<String> {
    let token = page.split("<div").skip(1).find_map(|div| {
        let (attrs, body) = div.split_once('>')?;
        if !(attrs.contains("id='token'") || attrs.contains("id=\"token\"")) {
            return None;
        }
        let token = body.split_once('<')?.0.trim();
        (!token.is_empty()
            && token.len() <= 512
            && token.is_ascii()
            && !token.contains(char::is_whitespace))
        .then(|| token.into())
    });
    token.ok_or_else(|| "No WebUI token. Check the server URL and credentials.".into())
}
impl Remote {
    fn ut_root(&self) -> String {
        if self.cfg.host.ends_with("/gui") {
            format!("{}/", self.cfg.host)
        } else {
            format!("{}/gui/", self.cfg.host)
        }
    }
    pub(super) async fn ut_login(&mut self) -> Outcome<()> {
        let r = ok(send(self.auth(self.http.get(format!("{}token.html", self.ut_root())))).await?)
            .await?;
        self.cookie = cookie(&r)?;
        let html = bytes(r, 64 * 1024).await?;
        self.session =
            token(std::str::from_utf8(&html).map_err(|_| "Unexpected WebUI response.")?)?;
        Ok(())
    }
    fn ut_request(&self, post: bool) -> RequestBuilder {
        let req = if post {
            self.http.post(self.ut_root())
        } else {
            self.http.get(self.ut_root())
        };
        self.auth(req)
            .header(header::COOKIE, &self.cookie)
            .query(&[("token", &self.session)])
    }
    async fn ut_call(&self, req: RequestBuilder) -> Outcome<Value> {
        let response = data(send(req).await?).await?;
        if !response.is_object() || !response["error"].is_null() {
            return Err("WebUI declined the request. Check account permissions.".into());
        }
        Ok(response)
    }
    pub(super) async fn ut_list(&self) -> Outcome<Vec<Job>> {
        let response = self
            .ut_call(self.ut_request(false).query(&[("list", "1")]))
            .await?;
        array(&response["torrents"])?
            .iter()
            .map(|v| {
                let hash = string(&v[0])?;
                let status = files::number(&v[1])?;
                let progress = files::number(&v[4])?.min(1000) as f64 / 1000.;
                Ok(Job {
                    id: hash.clone(),
                    hash,
                    name: string(&v[2])?,
                    progress,
                    paused: status & 32 != 0 || status & 1 == 0,
                    complete: progress == 1. && status & (2 | 16) == 0,
                })
            })
            .collect()
    }
    pub(super) async fn ut_action(&self, id: &str, action: &str) -> Outcome<Value> {
        self.ut_call(
            self.ut_request(false)
                .query(&[("action", action), ("hash", id)]),
        )
        .await
    }
    pub(super) async fn ut_add(&self, input: &Input) -> Outcome<()> {
        let req = match input {
            Input::Magnet(m) => self
                .ut_request(false)
                .query(&[("action", "add-url"), ("s", m.as_str())]),
            Input::File(b) => {
                let part = multipart::Part::bytes(b.clone())
                    .file_name("episode.torrent")
                    .mime_str("application/x-bittorrent")
                    .unwrap();
                self.ut_request(true)
                    .query(&[("action", "add-file")])
                    .multipart(multipart::Form::new().part("torrent_file", part))
            }
        };
        self.ut_call(req).await?;
        Ok(())
    }
    pub(super) async fn ut_files(&self, id: &str) -> Outcome<Vec<FileEntry>> {
        let resp = self.ut_action(id, "getfiles").await?;
        if !resp["files"][0]
            .as_str()
            .is_some_and(|h| h.eq_ignore_ascii_case(id))
        {
            return Err("Transfer no longer exists.".into());
        }
        array(&resp["files"][1])?
            .iter()
            .map(|v| FileEntry::from_bytes(&v[0], &v[1], &v[2]))
            .collect()
    }
}
