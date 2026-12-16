//! rTorrent via an HTTP XML-RPC gateway. No raw SCGI socket is exposed.
use super::*;
use quick_xml::{
    Reader,
    escape::{escape, unescape},
    events::Event,
};

/// Decode the two-dimensional array returned by d.multicall2 or f.multicall.
/// Single-value calls only require success. Never surface a remote fault's
/// payload, since it can echo a magnet with a private tracker URL.
fn rows(xml: &str, table: bool) -> Outcome<Vec<Vec<String>>> {
    const BAD: &str = "Invalid rTorrent XML response.";
    let mut reader = Reader::from_str(xml);
    let mut depth = 0u8;
    let mut rows = vec![];
    let mut row = Vec::new();
    let mut response = false;
    let mut result = false;
    let mut table_seen = false;
    loop {
        match reader.read_event().map_err(|_| BAD)? {
            Event::Start(e) => match e.name().as_ref() {
                b"fault" => {
                    return Err(
                        "rTorrent rejected the request. Check XML-RPC support and permissions."
                            .into(),
                    );
                }
                b"methodResponse" => response = true,
                b"param" => result = true,
                b"array" if depth < 2 => {
                    depth += 1;
                    table_seen = true;
                }
                b"array" => return Err(BAD.into()),
                b"string" | b"int" | b"i4" | b"i8" | b"boolean" if depth == 2 => {
                    let raw = reader.read_text(e.name()).map_err(|_| BAD)?;
                    row.push(unescape(&raw).map_err(|_| BAD)?.into_owned());
                }
                _ => {}
            },
            Event::Empty(e) if e.name().as_ref() == b"string" && depth == 2 => {
                row.push(String::new())
            }
            Event::End(e) if e.name().as_ref() == b"array" => {
                if depth == 2 {
                    rows.push(std::mem::take(&mut row))
                }
                depth = depth.checked_sub(1).ok_or(BAD)?;
            }
            Event::DocType(_) => return Err(BAD.into()),
            Event::End(e)
                if e.name().as_ref() == b"methodResponse"
                    && response
                    && result
                    && depth == 0
                    && (!table || table_seen) =>
            {
                return Ok(rows);
            }
            Event::Eof => return Err(BAD.into()),
            _ => {}
        }
    }
}
impl Remote {
    async fn rt_call(
        &self,
        method: &str,
        values: &[&str],
        binary: Option<&[u8]>,
    ) -> Outcome<Vec<Vec<String>>> {
        let mut xml =
            format!("<?xml version=\"1.0\"?><methodCall><methodName>{method}</methodName><params>");
        for v in values {
            xml.push_str(&format!(
                "<param><value><string>{}</string></value></param>",
                escape(*v)
            ));
        }
        if let Some(raw) = binary {
            xml.push_str("<param><value><base64>");
            STANDARD.encode_string(raw, &mut xml);
            xml.push_str("</base64></value></param>");
        }
        xml.push_str("</params></methodCall>");
        let url = if Url::parse(&self.cfg.host).is_ok_and(|u| u.path() == "/") {
            format!("{}/RPC2", self.cfg.host)
        } else {
            self.cfg.host.clone()
        };
        let req = self.auth(
            self.http
                .post(url)
                .header(header::CONTENT_TYPE, "text/xml")
                .body(xml),
        );
        let buf = bytes(send(req).await?, 32 * 1024 * 1024).await?;
        rows(
            std::str::from_utf8(&buf).map_err(|_| "Invalid XML encoding.")?,
            matches!(method, "d.multicall2" | "f.multicall"),
        )
    }
    pub(super) async fn rt_list(&self) -> Outcome<Vec<Job>> {
        self.rt_call(
            "d.multicall2",
            &[
                "",
                "main",
                "d.hash=",
                "d.name=",
                "d.size_bytes=",
                "d.completed_bytes=",
                "d.state=",
                "d.complete=",
                "d.is_meta=",
            ],
            None,
        )
        .await?
        .into_iter()
        .map(|r| {
            let [hash, name, size, done, state, complete, metadata] = r.as_slice() else {
                return Err("Invalid rTorrent list.".into());
            };
            let complete = complete == "1" && metadata == "0";
            Ok(Job {
                id: hash.clone(),
                hash: hash.clone(),
                name: name.clone(),
                progress: if complete { 1. } else { fraction(size, done)? },
                paused: state == "0",
                complete,
            })
        })
        .collect()
    }
    pub(super) async fn rt_files(&self, id: &str) -> Outcome<Vec<FileEntry>> {
        self.rt_call(
            "f.multicall",
            &[
                id,
                "",
                "f.path=",
                "f.size_bytes=",
                "f.size_chunks=",
                "f.completed_chunks=",
            ],
            None,
        )
        .await?
        .into_iter()
        .map(|r| {
            let [name, size, chunks, done] = r.as_slice() else {
                return Err("Invalid rTorrent file list.".into());
            };
            Ok(FileEntry {
                name: name.clone(),
                size: number(size)?,
                progress: fraction(chunks, done)?,
            })
        })
        .collect()
    }
    pub(super) async fn rt_action(&self, id: &str, method: &str) -> Outcome<()> {
        self.rt_call(method, &[id], None).await?;
        Ok(())
    }
    pub(super) async fn rt_add(&self, input: &Input) -> Outcome<()> {
        match input {
            Input::File(b) => self.rt_call("load.raw_start", &[""], Some(b)).await?,
            Input::Magnet(m) => self.rt_call("load.start", &["", m], None).await?,
        };
        Ok(())
    }
}
fn number(value: &str) -> Outcome<u64> {
    value.parse().map_err(|_| "Invalid rTorrent size.".into())
}
fn fraction(size: &str, done: &str) -> Outcome<f64> {
    let size = number(size)?;
    Ok(number(done)?.min(size) as f64 / size.max(1) as f64)
}
