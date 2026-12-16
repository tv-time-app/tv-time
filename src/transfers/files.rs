//! On-demand details only. Client paths are labels, never instructions to open a local file.
use super::*;

#[derive(Debug, Clone, PartialEq)]
pub struct FileEntry {
    pub name: String,
    pub size: u64,
    pub progress: f64,
}

pub(super) fn number(v: &Value) -> Outcome<u64> {
    v.as_u64()
        .or_else(|| v.as_str()?.parse().ok())
        .ok_or_else(|| "Missing transfer size.".into())
}

impl FileEntry {
    pub(super) fn from_bytes(name: &Value, size: &Value, done: &Value) -> Outcome<Self> {
        let size = number(size)?;
        let progress = if size == 0 {
            1.
        } else {
            number(done)?.min(size) as f64 / size as f64
        };
        Ok(Self {
            name: string(name)?,
            size,
            progress,
        })
    }
}

impl Remote {
    pub async fn files(&mut self, id: &str) -> Outcome<Vec<FileEntry>> {
        validate_id(self.cfg.kind, id)?;
        match self.cfg.kind {
            Kind::Ktorrent => self.kt_files(id).await,
            Kind::Tixati => self.tx_files(id).await,
            Kind::Ttorrent => self.tt_files(id).await,
            Kind::Rtorrent => self.rt_files(id).await,
            Kind::Utorrent => self.ut_files(id).await,
            Kind::Transmission | Kind::Bigly => {
                let response = self
                    .transmission(
                        "torrent-get",
                        json!({"ids":[id],"fields":["hashString","files"]}),
                    )
                    .await?;
                let job = array(&response["torrents"])?
                    .iter()
                    .find(|v| {
                        v["hashString"]
                            .as_str()
                            .is_some_and(|h| h.eq_ignore_ascii_case(id))
                    })
                    .ok_or("Transfer no longer exists.")?;
                array(&job["files"])?
                    .iter()
                    .map(|v| FileEntry::from_bytes(&v["name"], &v["length"], &v["bytesCompleted"]))
                    .collect()
            }
            Kind::Qbit => {
                let resp =
                    data(send(self.qreq("torrents/files", false).query(&[("hash", id)])).await?)
                        .await?;
                array(&resp)?
                    .iter()
                    .map(|v| {
                        Ok(FileEntry {
                            name: string(&v["name"])?,
                            size: number(&v["size"])?,
                            progress: v["progress"].as_f64().unwrap_or(0.).clamp(0., 1.),
                        })
                    })
                    .collect()
            }
            Kind::Aria => {
                let files = self.rpc("aria2.getFiles", vec![json!(id)]).await?;
                array(&files)?
                    .iter()
                    .map(|v| FileEntry::from_bytes(&v["path"], &v["length"], &v["completedLength"]))
                    .collect()
            }
            Kind::Deluge => {
                let status = self
                    .rpc(
                        "core.get_torrent_status",
                        vec![json!(id), json!(["files", "file_progress"])],
                    )
                    .await?;
                array(&status["files"])?
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let index = v["index"]
                            .as_u64()
                            .and_then(|n| usize::try_from(n).ok())
                            .unwrap_or(i);
                        Ok(FileEntry {
                            name: string(&v["path"])?,
                            size: number(&v["size"])?,
                            progress: status["file_progress"][index]
                                .as_f64()
                                .unwrap_or(0.)
                                .clamp(0., 1.),
                        })
                    })
                    .collect()
            }
        }
    }
}
