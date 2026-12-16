//! The schedule belongs to this installation. Restoring someone else's backup
//! cannot turn on background activity or change a user's backup preferences.
use super::*;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::PathBuf};
use tempfile::NamedTempFile;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Frequency {
    #[default]
    Off,
    Daily,
    Weekly,
    Monthly,
}
impl std::fmt::Display for Frequency {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl Frequency {
    pub const ALL: [Self; 4] = [Self::Off, Self::Daily, Self::Weekly, Self::Monthly];
    fn filename(self, date: NaiveDate) -> Option<String> {
        let pattern = match self {
            Self::Off => return None,
            Self::Daily => "%Y-%m-%d",
            Self::Weekly => "%G-W%V",
            Self::Monthly => "%Y-%m",
        };
        Some(format!("Airlume-{}.json", date.format(pattern)))
    }
}
#[derive(Default)]
pub struct Backups {
    pub every: Frequency,
    pub status: String,
    pending: bool,
    checked: Option<NaiveDate>,
}
impl Backups {
    pub fn load(store: Option<&Store>) -> Self {
        let every = store
            .and_then(|s| fs::read(s.dir.join("backup-frequency.json")).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            every,
            ..Default::default()
        }
    }
    pub fn set(&mut self, store: &Store, every: Frequency) -> std::io::Result<()> {
        let mut temp = NamedTempFile::new_in(&store.dir)?;
        temp.write_all(&serde_json::to_vec(&every)?)?;
        temp.persist(store.dir.join("backup-frequency.json"))?;
        self.every = every;
        self.checked = None;
        self.status.clear();
        Ok(())
    }
    pub fn finish(&mut self, result: Result<(), String>) {
        self.pending = false;
        if let Err(reason) = result {
            self.status = reason;
            self.checked = None;
        }
    }
}
impl App {
    pub fn scheduled_copy(&mut self) -> Task<Msg> {
        let Some(store) = &self.store else {
            return Task::none();
        };
        if self.backups.pending
            || self.backups.checked == Some(self.today)
            || self.library.shows.is_empty()
        {
            return Task::none();
        }
        let Some(name) = self.backups.every.filename(self.today) else {
            return Task::none();
        };
        let dir = store.dir.join("Recovery").join("Scheduled");
        self.backups.checked = Some(self.today);
        if dir.join(&name).is_file() {
            return Task::none();
        }
        self.backups.pending = true;
        self.backups.status.clear();
        let lib = self.library.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || copy_once(dir, name, &lib))
                    .await
                    .map_err(|_| "Backup interrupted.".to_owned())?
                    .map_err(|e| format!("Automatic backup failed. {e}"))
            },
            Msg::BackupDone,
        )
    }
}
fn copy_once(dir: PathBuf, name: String, lib: &Library) -> std::io::Result<()> {
    fs::create_dir_all(&dir)?;
    let dest = dir.join(name);
    if dest.exists() {
        return Ok(());
    }
    let tmp = tempfile::tempdir_in(&dir)?;
    let file = tmp.path().join("copy.json");
    Store::export(&file, lib)?;
    fs::hard_link(file, dest)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn schedule_uses_local_calendar_periods_and_preserves_first_copy() {
        let date = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        assert_eq!(
            Frequency::Weekly.filename(date).unwrap(),
            "Airlume-2026-W53.json"
        );
        assert_eq!(
            Frequency::Monthly.filename(date).unwrap(),
            "Airlume-2027-01.json"
        );
        assert!(Frequency::Off.filename(date).is_none());
        let root = tempfile::tempdir().unwrap();
        let (store, mut lib) = Store::at(root.path().into()).unwrap();
        let mut backups = Backups::load(Some(&store));
        assert_eq!(backups.every, Frequency::Off);
        backups.set(&store, Frequency::Daily).unwrap();
        assert_eq!(Backups::load(Some(&store)).every, Frequency::Daily);
        let file = backups.every.filename(date).unwrap();
        let dir = store.dir.join("Scheduled");
        lib.transfers.insert("temporary".into(), (1, 2));
        copy_once(dir.clone(), file.clone(), &lib).unwrap();
        lib.paired = false;
        copy_once(dir.clone(), file.clone(), &lib).unwrap();
        let restored = migration::native(&fs::read(dir.join(file)).unwrap()).unwrap();
        assert!(restored.library.paired && restored.library.transfers.is_empty());
    }
}
