//! Tixati's optional default Web Interface has no structured RPC endpoint.
//! Treat the HTML as a versioned protocol. Never use a display name, table
//! position, or the Web UI's transient transfer key as an episode identity.
use super::*;
use scraper::{ElementRef, Html, Selector};
use std::collections::HashSet;
use tokio::task::JoinSet;

const SKIN: &str =
    "Unrecognized Tixati page. Check your credentials and use the default Web Interface templates.";
const IDENTITY: &str =
    "Tixati event log did not identify one unique v1 info hash. No transfer selected.";
fn selector(value: &'static str) -> Selector {
    Selector::parse(value).expect("static selector")
}
fn label(cell: ElementRef<'_>) -> String {
    cell.text().collect::<String>().trim().to_owned()
}

fn table<T>(
    html: &str,
    css: &'static str,
    min: usize,
    mut parse: impl FnMut(&[ElementRef<'_>]) -> Outcome<T>,
) -> Outcome<Vec<T>> {
    let dom = Html::parse_document(html);
    let sel = selector(css);
    let mut matches = dom.select(&sel);
    let table = matches.next().ok_or(SKIN)?;
    if matches.next().is_some() {
        return Err(SKIN.into());
    }
    let mut entries = Vec::new();
    for row in table.select(&selector("tbody > tr")) {
        let cells: Vec<_> = row
            .child_elements()
            .filter(|v| v.value().name() == "td")
            .collect();
        if cells.is_empty() && row.select(&selector("th")).next().is_some() {
            continue;
        }
        if cells.len() < min {
            return Err(SKIN.into());
        }
        entries.push(parse(&cells)?);
    }
    if entries.is_empty() && table.select(&selector("th")).next().is_none() {
        return Err(SKIN.into());
    }
    Ok(entries)
}

fn percent(value: &str) -> Outcome<f64> {
    let amount = value
        .trim_end_matches('%')
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .map_err(|_| SKIN)?;
    if !(0.0..=100.).contains(&amount) {
        return Err(SKIN.into());
    }
    Ok(amount / 100.)
}
fn listing(page: &str) -> Outcome<Vec<(String, Job)>> {
    let mut ids = HashSet::new();
    table(page, "table.xferslist", 9, |cells| {
        let link = selector("a[href]");
        let mut links = cells[1].select(&link);
        let guid = links
            .next()
            .and_then(|e| e.value().attr("href"))
            .and_then(|p| p.strip_prefix("/transfers/"))
            .and_then(|p| p.strip_suffix("/details"))
            .ok_or(SKIN)?;
        if links.next().is_some()
            || guid.is_empty()
            || guid.len() > 128
            || !guid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || !ids.insert(guid.to_owned())
        {
            return Err(SKIN.into());
        }
        let name = label(cells[1]);
        let status = label(cells[4]).to_ascii_lowercase();
        if name.is_empty() || status.is_empty() {
            return Err(SKIN.into());
        }
        let progress = percent(&label(cells[3]))?;
        let paused = ["offline", "stopped", "paused"]
            .iter()
            .any(|s| status.contains(s));
        let complete = progress == 1.
            && !["error", "checking", "missing", "metadata"]
                .iter()
                .any(|s| status.contains(s));
        Ok((
            guid.to_owned(),
            Job {
                id: String::new(),
                hash: String::new(),
                name,
                progress,
                paused,
                complete,
            },
        ))
    })
}
fn event_hash(page: &str) -> Outcome<String> {
    let dom = Html::parse_document(page);
    if dom
        .select(&selector("input[type=password]"))
        .next()
        .is_some()
    {
        return Err(SKIN.into());
    }
    // Only explicitly labelled identities count. A tracker token, a peer ID,
    // or a filename may also happen to be forty hexadecimal characters.
    let mut visible = String::new();
    for node in dom.root_element().descendants() {
        if let Some(text) = node.value().as_text() {
            if node.ancestors().filter_map(ElementRef::wrap).any(|el| {
                matches!(
                    el.value().name(),
                    "script" | "style" | "head" | "template" | "noscript"
                ) || el.attr("hidden").is_some()
            }) {
                continue;
            }
            visible.push_str(text);
            visible.push(' ');
        }
    }
    visible.make_ascii_lowercase();
    let mut hashes = HashSet::new();
    for marker in [
        "urn:btih:",
        "info hash",
        "info-hash",
        "info_hash",
        "infohash",
    ] {
        for (offset, _) in visible.match_indices(marker) {
            if offset > 0 && visible.as_bytes()[offset - 1].is_ascii_alphanumeric() {
                continue;
            }
            let suffix = visible[offset + marker.len()..]
                .trim_start_matches([' ', ':', '=', '-', '\n', '\r', '\t']);
            let hash = suffix
                .split(|c: char| !c.is_ascii_alphanumeric())
                .next()
                .unwrap_or_default();
            if hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                hashes.insert(hash.to_owned());
            }
        }
    }
    if hashes.len() != 1 {
        return Err(IDENTITY.into());
    }
    hashes.into_iter().next().ok_or_else(|| IDENTITY.into())
}
fn file_list(page: &str) -> Outcome<Vec<FileEntry>> {
    table(page, "table.listtable", 5, |cells| {
        let name = label(cells[1]);
        let size = label(cells[3]).replace([',', '\u{a0}', ' '], "");
        let i = size
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(size.len());
        let unit = match size[i..].to_ascii_lowercase().as_str() {
            "" | "b" | "bytes" => "B",
            "k" | "kb" | "kib" => "KiB",
            "m" | "mb" | "mib" => "MiB",
            "g" | "gb" | "gib" => "GiB",
            "t" | "tb" | "tib" => "TiB",
            _ => return Err(SKIN.into()),
        };
        if name.is_empty() {
            return Err(SKIN.into());
        }
        Ok(FileEntry {
            name,
            size: legacy::size(&format!("{} {unit}", &size[..i]))?,
            progress: percent(&label(cells[4]))?,
        })
    })
}
async fn page(req: RequestBuilder) -> Outcome<String> {
    String::from_utf8(bytes(send(req).await?, 4 * 1024 * 1024).await?).map_err(|_| SKIN.into())
}
impl Remote {
    fn tx_get(&self, path: &str) -> RequestBuilder {
        self.auth(self.http.get(format!("{}/transfers{path}", self.cfg.host)))
    }
    async fn tx_jobs(&self) -> Outcome<Vec<(String, Job)>> {
        tokio::time::timeout(Duration::from_secs(30), self.tx_snapshot())
            .await
            .map_err(|_| "Tixati took too long to resolve the queue. Refresh to try again.")?
    }
    async fn tx_snapshot(&self) -> Outcome<Vec<(String, Job)>> {
        let mut rows = listing(&page(self.tx_get("")).await?)?;
        let mut seen = HashSet::new();
        // Resolve event logs in bounded batches. A reused GUID must never
        // inherit a previously seen hash, even after a client restart.
        for batch in rows.chunks_mut(4) {
            let mut tasks = JoinSet::new();
            for (index, (key, _)) in batch.iter().enumerate() {
                let req = self.tx_get(&format!("/{key}/eventlog"));
                tasks.spawn(
                    async move { (index, page(req).await.and_then(|html| event_hash(&html))) },
                );
            }
            while let Some(result) = tasks.join_next().await {
                let (index, hash) = result.map_err(|_| "Tixati lookup interrupted.")?;
                let hash = hash?;
                if !seen.insert(hash.clone()) {
                    return Err(IDENTITY.into());
                }
                let job = &mut batch[index].1;
                job.id = hash.clone();
                job.hash = hash;
            }
        }
        Ok(rows)
    }
    pub(super) async fn tx_list(&self) -> Outcome<Vec<Job>> {
        Ok(self.tx_jobs().await?.into_iter().map(|(_, v)| v).collect())
    }
    async fn tx_key(&self, id: &str) -> Outcome<String> {
        self.tx_jobs()
            .await?
            .into_iter()
            .find(|(_, v)| v.hash.eq_ignore_ascii_case(id))
            .map(|(k, _)| k)
            .ok_or_else(|| "Tixati selection expired. Refresh before trying again.".into())
    }
    async fn tx_post(&self, path: &str, form: multipart::Form) -> Outcome<()> {
        let req = self
            .auth(self.http.post(format!("{}/transfers{path}", self.cfg.host)))
            .multipart(form);
        let res = send(req).await?;
        if matches!(res.status().as_u16(), 302 | 303)
            && res
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|s| s == "/transfers" || s.starts_with("/transfers/"))
        {
            return Ok(());
        }
        let html = String::from_utf8(bytes(res, 4 * 1024 * 1024).await?).map_err(|_| SKIN)?;
        if !html.is_empty()
            && Html::parse_document(&html)
                .select(&selector(
                    "table.xferslist, form[action*='/options/action']",
                ))
                .next()
                .is_none()
        {
            return Err(SKIN.into());
        }
        Ok(())
    }
    pub(super) async fn tx_files(&self, id: &str) -> Outcome<Vec<FileEntry>> {
        let key = self.tx_key(id).await?;
        file_list(&page(self.tx_get(&format!("/{key}/files"))).await?)
    }
    pub(super) async fn tx_set(&self, id: &str, resume: Option<bool>) -> Outcome<()> {
        let key = self.tx_key(id).await?;
        let form = multipart::Form::new();
        let form = match resume {
            Some(true) => form.text("start", "Start"),
            Some(false) => form.text("stop", "Stop"),
            None => form
                .text("removeconf", "Remove Transfers")
                .text("remove", "Remove"),
        };
        self.tx_post(&format!("/{key}/options/action"), form).await
    }
    pub(super) async fn tx_add(&self, input: &Input) -> Outcome<()> {
        let form = multipart::Form::new();
        let form = match input {
            Input::Magnet(m) => form.text("addlinktext", m.clone()).text("addlink", "Add"),
            Input::File(b) => form
                .part(
                    "metafile",
                    multipart::Part::bytes(b.clone())
                        .file_name("episode.torrent")
                        .mime_str("application/x-bittorrent")
                        .unwrap(),
                )
                .text("addmetafile", "Add"),
        };
        self.tx_post("/action", form).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    };
    use wiremock::{
        Mock, MockServer, Request, ResponseTemplate,
        matchers::{basic_auth, method, path},
    };

    const HASH: &str = "f0987654321234567890abcdef1234567890abcd";
    fn transfers(id: &str, status: &str) -> String {
        let row = if id.is_empty() {
            String::new()
        } else {
            format!(
                "<tr><td></td><td><div class='listcell'><a href='/transfers/{id}/details'>A &amp; B</a></div></td><td>4 KB</td><td>75.5 %</td><td>{status}</td><td></td><td></td><td></td><td></td></tr>"
            )
        };
        format!(
            "<html><body><table class='xferslist'><thead><tr><th>Name</th></tr></thead><tbody>{row}</tbody></table></body></html>"
        )
    }
    fn reply(body: impl Into<String>) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_string(body)
    }
    async fn client(server: &MockServer) -> Remote {
        Remote::connect(Config {
            kind: Kind::Tixati,
            host: server.uri(),
            user: "local".into(),
            password: "fixture".into(),
        })
        .await
        .unwrap()
    }
    #[test]
    fn reject_malformed_or_ambiguous_pages() {
        assert!(listing("<html>Login required</html>").is_err());
        assert!(listing(&transfers("../unsafe", "Offline")).is_err());
        assert!(listing(&transfers("A", "")).is_err());
        assert!(listing(&transfers("A", "Online").replace("75.5", "102")).is_err());
        assert!(listing(&transfers("A", "Online").replace("75.5", "NaN")).is_err());
        assert!(event_hash("<div>No hash</div>").is_err());
        assert!(
            event_hash(&format!(
                "<script>Info hash: {HASH}</script><p>Logged out</p>"
            ))
            .is_err()
        );
        assert_eq!(
            event_hash(&format!("<b>Info hash:</b> <span>{HASH}</span>")).unwrap(),
            HASH
        );
        assert!(event_hash(&format!("<div>Peer ID: {HASH}</div>")).is_err());
        assert!(event_hash(&format!("<div>Info hash: {HASH}9</div>")).is_err());
        assert!(event_hash(&format!("Info hash: {HASH}\nInfoHash: {}", "f".repeat(40))).is_err());
        assert_eq!(
            event_hash(&format!(
                "<pre>magnet:?xt=urn:btih:{}&amp;dn=x</pre>",
                HASH.to_uppercase()
            ))
            .unwrap(),
            HASH
        );
        assert!(file_list("<table class='listtable'><tr><td>partial</td></tr></table>").is_err());
    }
    #[tokio::test]
    async fn stale_or_unverified_hash_never_receives_an_action() {
        for html in [
            String::from("Log truncated"),
            format!("InfoHash: {}", "d".repeat(40)),
        ] {
            let server = MockServer::start().await;
            Mock::given(path("/transfers"))
                .respond_with(reply(transfers("Temp-42", "Online")))
                .mount(&server)
                .await;
            Mock::given(path("/transfers/Temp-42/eventlog"))
                .respond_with(reply(html))
                .mount(&server)
                .await;
            Mock::given(method("POST"))
                .respond_with(ResponseTemplate::new(400))
                .expect(0)
                .mount(&server)
                .await;
            let mut remote = client(&server).await;
            assert!(remote.execute(&Command::Remove(HASH.into())).await.is_err());
            assert!(remote.files(HASH).await.is_err());
        }
    }
    #[tokio::test]
    async fn default_templates_support_linked_jobs_and_non_destructive_controls() {
        let server = MockServer::start().await;
        let state = Arc::new(AtomicU8::new(0));
        let queue = state.clone();
        let auth = || Mock::given(basic_auth("local", "fixture"));
        auth()
            .and(path("/transfers"))
            .respond_with(move |_: &Request| match queue.load(Ordering::SeqCst) {
                1 => reply(transfers("abc-8", "Online")),
                2 => reply(transfers("abc-8", "Offline")),
                _ => reply(transfers("", "")),
            })
            .mount(&server)
            .await;
        auth()
            .and(path("/transfers/abc-8/eventlog"))
            .respond_with(reply(format!("<div>Info hash: {HASH}</div>")))
            .mount(&server)
            .await;
        auth().and(path("/transfers/abc-8/files")).respond_with(reply("<table class='listtable'><tr><td></td><td>A &amp; B.txt</td><td>Normal</td><td>4 KiB</td><td>75%</td></tr></table>")).expect(1).mount(&server).await;
        let added = state.clone();
        auth()
            .and(method("POST"))
            .and(path("/transfers/action"))
            .respond_with(move |r: &Request| {
                let body = String::from_utf8_lossy(&r.body);
                assert!(body.contains("name=\"addlinktext\"") && body.contains(HASH));
                assert!(body.contains("name=\"addlink\""));
                added.store(1, Ordering::SeqCst);
                ResponseTemplate::new(303).insert_header("location", "/transfers")
            })
            .expect(1)
            .mount(&server)
            .await;
        auth()
            .and(method("POST"))
            .and(path("/transfers/abc-8/options/action"))
            .respond_with(move |r: &Request| {
                let body = String::from_utf8_lossy(&r.body);
                let value = if body.contains("name=\"stop\"") {
                    2
                } else if body.contains("name=\"start\"") {
                    1
                } else {
                    assert!(
                        body.contains("name=\"removeconf\"")
                            && body.contains("name=\"remove\"")
                            && !body.contains("delete")
                    );
                    0
                };
                state.store(value, Ordering::SeqCst);
                ResponseTemplate::new(204)
            })
            .expect(3)
            .mount(&server)
            .await;
        let mut remote = client(&server).await;
        let cmd = Command::Add(Input::Magnet(format!("magnet:?xt=urn:btih:{HASH}")));
        let jobs = remote.execute(&cmd).await.unwrap();
        assert_eq!(jobs[0].name, "A & B");
        assert_eq!(jobs[0].id, HASH);
        assert_eq!(jobs[0].progress, 0.755);
        assert_eq!(remote.execute(&cmd).await.unwrap().len(), 1);
        assert_eq!(
            remote.files(HASH).await.unwrap()[0],
            FileEntry {
                name: "A & B.txt".into(),
                size: 4096,
                progress: 0.75
            }
        );
        assert!(
            remote
                .execute(&Command::Set(HASH.into(), false))
                .await
                .unwrap()[0]
                .paused
        );
        assert!(
            !remote
                .execute(&Command::Set(HASH.into(), true))
                .await
                .unwrap()[0]
                .paused
        );
        assert!(
            remote
                .execute(&Command::Remove(HASH.into()))
                .await
                .unwrap()
                .is_empty()
        );
    }
    #[tokio::test]
    async fn successful_http_status_does_not_prove_the_action_succeeded() {
        let server = MockServer::start().await;
        Mock::given(path("/transfers"))
            .respond_with(reply(transfers("unchanged", "Online")))
            .expect(2)
            .mount(&server)
            .await;
        Mock::given(path("/transfers/unchanged/eventlog"))
            .respond_with(reply(format!("<div>Info hash: {HASH}</div>")))
            .expect(2)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/transfers/unchanged/options/action"))
            .respond_with(reply(transfers("unchanged", "Online")))
            .expect(1)
            .mount(&server)
            .await;
        let mut remote = client(&server).await;
        let error = remote
            .execute(&Command::Set(HASH.into(), false))
            .await
            .unwrap_err();
        assert!(error.contains("not confirmed"));
    }
    #[tokio::test]
    async fn uploads_files_and_rejects_unknown_login_redirection() {
        let server = MockServer::start().await;
        Mock::given(path("/transfers/action"))
            .and(method("POST"))
            .respond_with(|r: &Request| {
                let body = String::from_utf8_lossy(&r.body);
                assert!(
                    body.contains("name=\"metafile\"") && body.contains("name=\"addmetafile\"")
                );
                ResponseTemplate::new(302).insert_header("location", "/login")
            })
            .expect(1)
            .mount(&server)
            .await;
        let remote = client(&server).await;
        assert!(
            remote
                .tx_add(&Input::File(b"fixture".to_vec()))
                .await
                .is_err()
        );
    }
}
