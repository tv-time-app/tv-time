use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::io::{BufWriter, Write};
use std::{
    fs::{self, File},
    io,
    path::PathBuf,
};
use tempfile::NamedTempFile;
use tv_time_core::Library;

#[derive(Serialize, Deserialize)]
struct Snapshot {
    version: u32,
    library: Library,
}
pub struct Store {
    pub(crate) dir: PathBuf,
    _lock: File,
}

impl Store {
    pub fn open() -> Result<(Self, Library), String> {
        let dir = std::env::var_os("TV_TIME_DATA_DIR")
            .or_else(|| std::env::var_os("AIRLUME_DATA_DIR"))
            .map(PathBuf::from)
            .or_else(|| {
                ProjectDirs::from("tv", "airlume", "desktop").map(|p| p.data_local_dir().to_owned())
            })
            .ok_or("Cannot locate your data folder.")?;
        Self::at(dir)
    }
    pub(crate) fn at(dir: PathBuf) -> Result<(Self, Library), String> {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("library.lock"))
            .map_err(|e| e.to_string())?;
        lock.try_lock().map_err(
            |_| "Cannot lock this library. Close any other TV Time window and try again.",
        )?;
        let path = dir.join("library.json");
        let library = match fs::read(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Library::default(),
            Err(e) => return Err(e.to_string()),
            Ok(data) => match serde_json::from_slice::<Snapshot>(&data) {
                Ok(snapshot) if snapshot.version == 1 => snapshot.library,
                _ => {
                    return Err(format!(
                        "Unsupported or damaged file at {}. Your original file is untouched.",
                        path.display()
                    ));
                }
            },
        };
        Ok((Self { dir, _lock: lock }, library))
    }
    pub fn save(&self, library: &Library) -> io::Result<()> {
        let mut file = NamedTempFile::new_in(&self.dir)?;
        #[derive(Serialize)]
        struct Borrowed<'a> {
            version: u32,
            library: &'a Library,
        }
        let mut out = BufWriter::new(&mut file);
        serde_json::to_writer(
            &mut out,
            &Borrowed {
                version: 1,
                library,
            },
        )?;
        out.flush()?;
        drop(out);
        file.as_file().sync_all()?;
        file.persist(self.dir.join("library.json"))?;
        Ok(())
    }
}

impl Store {
    pub fn recovery(&self, library: &Library) -> io::Result<PathBuf> {
        let path = self.dir.join("Recovery");
        fs::create_dir_all(&path)?;
        let dest = path.join(format!(
            "TV Time-{}.json",
            chrono::Utc::now().format("%Y%m%d-%H%M%S-%f")
        ));
        Self::export(&dest, library)?;
        Ok(dest)
    }
    pub fn export(path: &std::path::Path, library: &Library) -> io::Result<()> {
        let mut snapshot = library.clone();
        snapshot.transfers.clear();
        let bytes = serde_json::to_vec(&Snapshot {
            version: 1,
            library: snapshot,
        })?;
        let mut temp = NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusive_lock_and_reopen() {
        let d = tempfile::tempdir().unwrap();
        let open = || Store::at(d.path().to_owned());
        let (s, mut l) = open().unwrap();
        assert!(open().is_err());
        s.save(&l).unwrap();
        l.paired = false;
        s.save(&l).unwrap();
        drop(s);
        assert!(!open().unwrap().1.paired);
    }
    #[test]
    fn refuses_to_overwrite_unknown_data() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("library.json");
        for input in [
            "broken",
            r#"{"version":9,"library":{"shows":[],"paired":true,"specials":true}}"#,
        ] {
            fs::write(&p, input).unwrap();
            assert!(Store::at(d.path().to_owned()).is_err());
            assert_eq!(fs::read_to_string(&p).unwrap(), input);
        }
    }
}
