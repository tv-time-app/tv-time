//! Legacy KTorrent WebInterface XML and tTorrent's Transdroid JSON endpoints.
//! Both are optional features of their respective clients.
use super::*;
use quick_xml::{Reader, escape::unescape, events::Event};
use std::collections::HashMap;

type Fields = HashMap<String, String>;
const INVALID: &str = "Unexpected KTorrent XML. Check your WebInterface version and login.";
fn xml_records(xml: &str, root: &str, record: &str) -> Outcome<Vec<Fields>> {
    let mut reader = Reader::from_str(xml);
    let mut out = vec![];
    let mut row = None;
    let mut opened = false;
    loop {
        match reader.read_event().map_err(|_| INVALID)? {
            Event::Start(e) if !opened && e.name().as_ref() == root.as_bytes() => opened = true,
            Event::Start(e)
                if opened && row.is_none() && e.name().as_ref() == record.as_bytes() =>
            {
                row = Some(Fields::new())
            }
            Event::Start(e) if row.is_some() => {
                let name = std::str::from_utf8(e.name().as_ref())
                    .map_err(|_| INVALID)?
                    .to_owned();
                let raw = reader.read_text(e.name()).map_err(|_| INVALID)?;
                let field = if let Some(cdata) = raw
                    .strip_prefix("<![CDATA[")
                    .and_then(|s| s.strip_suffix("]]>"))
                {
                    cdata.to_owned()
                } else {
                    unescape(&raw).map_err(|_| INVALID)?.trim().to_owned()
                };
                row.as_mut().ok_or(INVALID)?.insert(name, field);
            }
            Event::Empty(e) if !opened && e.name().as_ref() == root.as_bytes() => return Ok(out),
            Event::End(e) if e.name().as_ref() == record.as_bytes() => {
                out.push(row.take().ok_or(INVALID)?)
            }
            Event::End(e) if opened && e.name().as_ref() == root.as_bytes() => return Ok(out),
            Event::Decl(_) | Event::Comment(_) | Event::Text(_) | Event::Empty(_) => {}
            _ => return Err(INVALID.into()),
        }
    }
}
pub(super) fn size(s: &str) -> Outcome<u64> {
    let mut parts = s.split_whitespace();
    let value = parts
        .next()
        .ok_or("Missing file size.")?
        .replace(',', ".")
        .parse::<f64>()
        .map_err(|_| "Invalid file size.")?;
    let unit = match parts.next().unwrap_or("B") {
        "B" => 1.,
        "KB" | "KiB" => 1024.,
        "MB" | "MiB" => 1024. * 1024.,
        "GB" | "GiB" => 1024. * 1024. * 1024.,
        "TB" | "TiB" => 1024. * 1024. * 1024. * 1024.,
        _ => return Err("Unknown file size unit.".into()),
    };
    if !value.is_finite() || value < 0. {
        return Err("Invalid file size.".into());
    }
    Ok((value * unit).round() as u64)
}
fn fraction(v: &str, max: f64) -> Outcome<f64> {
    let value = v
        .trim_end_matches('%')
        .replace(',', ".")
        .parse::<f64>()
        .map_err(|_| "Missing progress.")?;
    if !(0.0..=max).contains(&value) {
        return Err("Invalid progress.".into());
    }
    Ok(value / max)
}
fn ratio(v: &Value) -> Outcome<f64> {
    fraction(
        &v.as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| v.to_string()),
        1.,
    )
}
async fn text(req: RequestBuilder) -> Outcome<String> {
    String::from_utf8(bytes(send(req).await?, 16 * 1024 * 1024).await?).map_err(|_| INVALID.into())
}
impl Remote {
    pub(super) async fn kt_login(&mut self) -> Outcome<()> {
        let r = ok(send(
            self.http
                .get(format!("{}/login/challenge.xml", self.cfg.host)),
        )
        .await?)
        .await?;
        let initial = cookie(&r).unwrap_or_default();
        let xml = String::from_utf8(bytes(r, 4096).await?).map_err(|_| INVALID)?;
        let challenge = xml
            .split_once("<challenge>")
            .and_then(|(_, s)| s.split_once("</challenge>"))
            .map(|(s, _)| s.trim())
            .filter(|s| !s.is_empty() && s.len() < 256)
            .ok_or(INVALID)?;
        let proof = format!(
            "{:x}",
            Sha1::digest(format!("{challenge}{}", self.cfg.password).as_bytes())
        );
        let response = send(
            self.http
                .post(format!("{}/login?page=interface.html", self.cfg.host))
                .header(header::COOKIE, &initial)
                .form(&[
                    ("username", self.cfg.user.as_str()),
                    ("password", ""),
                    ("challenge", &proof),
                    ("Login", "Sign in"),
                ]),
        )
        .await?;
        if !response.status().is_success() && !response.status().is_redirection() {
            return Err("KTorrent login rejected.".into());
        }
        self.cookie = cookie(&response).or_else(|_| {
            if initial.is_empty() {
                Err("No KTorrent session.".to_string())
            } else {
                Ok(initial)
            }
        })?;
        Ok(())
    }
    fn kt_get(&self, path: &str) -> RequestBuilder {
        self.http
            .get(format!("{}/{}", self.cfg.host, path))
            .header(header::COOKIE, &self.cookie)
    }
    pub(super) async fn kt_list(&self) -> Outcome<Vec<Job>> {
        Ok(self
            .kt_rows()
            .await?
            .into_iter()
            .map(|(job, _)| job)
            .collect())
    }
    async fn kt_rows(&self) -> Outcome<Vec<(Job, Option<u64>)>> {
        let data = text(self.kt_get("data/torrents.xml?L10n=no")).await?;
        xml_records(&data, "torrents", "torrent")?
            .into_iter()
            .map(|mut v| {
                let hash = v
                    .remove("info_hash")
                    .ok_or("KTorrent does not expose stable info hashes.")?;
                validate_id(self.cfg.kind, &hash)?;
                let progress = fraction(v.get("percentage").ok_or(INVALID)?, 100.)?;
                let status = v.remove("status");
                let state = status.as_deref();
                let single_size = if v.get("num_files").is_some_and(|s| s == "1") {
                    v.get("total_bytes_to_download").and_then(|n| size(n).ok())
                } else {
                    None
                };
                Ok((
                    Job {
                        id: hash.clone(),
                        hash,
                        name: v.remove("name").ok_or(INVALID)?,
                        progress,
                        paused: v.get("running").is_some_and(|s| s == "0")
                            || state == Some("Stopped"),
                        complete: progress == 1. && !matches!(state, Some("Error" | "Checking")),
                    },
                    single_size,
                ))
            })
            .collect()
    }
    // KTorrent uses transient row indices. Refresh and resolve the stable hash
    // immediately before any command, so a stale screen never supplies an index.
    async fn kt_job(&self, id: &str) -> Outcome<(usize, (Job, Option<u64>))> {
        self.kt_rows()
            .await?
            .into_iter()
            .enumerate()
            .find(|(_, (v, _))| v.hash.eq_ignore_ascii_case(id))
            .ok_or_else(|| "KTorrent selection expired. Refresh and try again.".into())
    }
    pub(super) async fn kt_files(&self, id: &str) -> Outcome<Vec<FileEntry>> {
        let (index, (job, single_size)) = self.kt_job(id).await?;
        let xml = text(
            self.kt_get("data/torrent/files.xml")
                .query(&[("torrent", index)]),
        )
        .await?;
        let rows = xml_records(&xml, "torrent", "file")?;
        // This plugin can omit a file entry for a one-file transfer.
        if rows.is_empty()
            && let Some(size) = single_size
        {
            return Ok(vec![FileEntry {
                name: job.name,
                size,
                progress: job.progress,
            }]);
        }
        rows.into_iter()
            .map(|mut v| {
                Ok(FileEntry {
                    name: v.remove("path").ok_or(INVALID)?,
                    size: size(v.get("size").ok_or(INVALID)?)?,
                    progress: fraction(v.get("percentage").ok_or(INVALID)?, 100.)?,
                })
            })
            .collect()
    }
    async fn kt_action(&self, key: &str, value: &str) -> Outcome<()> {
        let reply = text(self.kt_get("action").query(&[(key, value)])).await?;
        if !reply.contains("<result>") || reply.contains("Failed") {
            return Err("KTorrent rejected the action.".into());
        }
        Ok(())
    }
    pub(super) async fn kt_set(&self, id: &str, action: &str) -> Outcome<()> {
        let (index, _) = self.kt_job(id).await?;
        self.kt_action(action, &index.to_string()).await
    }
    pub(super) async fn kt_add(&self, input: &Input) -> Outcome<()> {
        match input {
            Input::Magnet(m) => self.kt_action("load_torrent", m).await,
            Input::File(raw) => {
                let form = multipart::Form::new().part("load_torrent", torrent_part(raw));
                let r = send(
                    self.http
                        .post(format!(
                            "{}/torrent/load?page=interface.html",
                            self.cfg.host
                        ))
                        .header(header::COOKIE, &self.cookie)
                        .multipart(form),
                )
                .await?;
                if r.status().is_success() || r.status().is_redirection() {
                    Ok(())
                } else {
                    Err("KTorrent rejected the file.".into())
                }
            }
        }
    }
    fn tt_req(&self, path: &str) -> RequestBuilder {
        self.auth(self.http.post(format!("{}/{}", self.cfg.host, path)))
    }
    pub(super) async fn tt_list(&self) -> Outcome<Vec<Job>> {
        let response = data(send(self.tt_req("json/events")).await?).await?;
        array(&response)?
            .iter()
            .map(|v| {
                let hash = string(&v["hash"])?;
                let progress = ratio(&v["progress"])?;
                let state = string(&v["state"])?;
                Ok(Job {
                    id: hash.clone(),
                    hash,
                    name: string(&v["name"])?,
                    progress,
                    paused: state.starts_with("paused"),
                    complete: progress == 1. && state != "error" && !state.starts_with("checking"),
                })
            })
            .collect()
    }
    pub(super) async fn tt_files(&self, id: &str) -> Outcome<Vec<FileEntry>> {
        let response =
            data(send(self.tt_req(&format!("json/propertiesFiles/{id}"))).await?).await?;
        array(&response)?
            .iter()
            .map(|v| {
                Ok(FileEntry {
                    name: string(&v["name"])?,
                    size: if v["size"].is_string() {
                        size(&string(&v["size"])?)?
                    } else {
                        files::number(&v["size"])?
                    },
                    progress: ratio(&v["progress"])?,
                })
            })
            .collect()
    }
    pub(super) async fn tt_set(&self, action: &str, id: &str) -> Outcome<()> {
        let key = if action == "delete" { "hashes" } else { "hash" };
        ok(send(self.tt_req(&format!("command/{action}")).form(&[(key, id)])).await?).await?;
        Ok(())
    }
    pub(super) async fn tt_add(&self, input: &Input) -> Outcome<()> {
        let request = match input {
            Input::Magnet(m) => self.tt_req("command/download").form(&[("urls", m)]),
            Input::File(raw) => self
                .tt_req("command/upload")
                .multipart(multipart::Form::new().part("torrentfile", torrent_part(raw))),
        };
        ok(send(request).await?).await?;
        Ok(())
    }
}
fn torrent_part(raw: &[u8]) -> multipart::Part {
    multipart::Part::bytes(raw.to_vec())
        .file_name("episode.torrent")
        .mime_str("application/x-bittorrent")
        .unwrap()
}
