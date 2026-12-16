//! Playback is an explicit user action. File associations and player preferences
//! belong to this installation, outside the portable library and its backups.
mod local;
mod panel;
const SEARCHING: &str = "Searching OpenSubtitles…";
mod subtitles;
mod synology;

use super::{App, Msg, Page};
use chrono::NaiveDate;
use iced::Task;
use local::Kind;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

type Result<T> = std::result::Result<T, String>;

#[derive(Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Player {
    #[default]
    System,
    Vlc,
    #[cfg(target_os = "macos")]
    Iina,
}

impl Player {
    const ALL: &[Self] = &[
        Self::System,
        Self::Vlc,
        #[cfg(target_os = "macos")]
        Self::Iina,
    ];
}
impl std::fmt::Display for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::System => "Default player",
            Self::Vlc => "VLC",
            #[cfg(target_os = "macos")]
            Self::Iina => "IINA",
        })
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Language {
    #[default]
    English,
    Arabic,
    Chinese,
    Dutch,
    French,
    German,
    Hindi,
    Indonesian,
    Italian,
    Japanese,
    Korean,
    Persian,
    Polish,
    Portuguese,
    Russian,
    Spanish,
    Swedish,
    Turkish,
    Ukrainian,
}
impl Language {
    const ALL: &[Self] = &[
        Self::English,
        Self::Arabic,
        Self::Chinese,
        Self::Dutch,
        Self::French,
        Self::German,
        Self::Hindi,
        Self::Indonesian,
        Self::Italian,
        Self::Japanese,
        Self::Korean,
        Self::Persian,
        Self::Polish,
        Self::Portuguese,
        Self::Russian,
        Self::Spanish,
        Self::Swedish,
        Self::Turkish,
        Self::Ukrainian,
    ];
    fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Arabic => "ar",
            Self::Chinese => "zh-cn",
            Self::Dutch => "nl",
            Self::French => "fr",
            Self::German => "de",
            Self::Hindi => "hi",
            Self::Indonesian => "id",
            Self::Italian => "it",
            Self::Japanese => "ja",
            Self::Korean => "ko",
            Self::Persian => "fa",
            Self::Polish => "pl",
            Self::Portuguese => "pt",
            Self::Russian => "ru",
            Self::Spanish => "es",
            Self::Swedish => "sv",
            Self::Turkish => "tr",
            Self::Ukrainian => "uk",
        }
    }
}
impl std::fmt::Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct Files {
    video: Option<PathBuf>,
    subtitle: Option<PathBuf>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Preferences {
    player: Player,
    language: Language,
    links: BTreeMap<String, Files>,
}
impl Preferences {
    fn load(dir: &Path) -> Result<Self> {
        match fs::read(dir.join("media.json")) {
            Ok(data) => serde_json::from_slice(&data).map_err(|_| {
                "Cannot read media preferences. The existing file is unchanged.".into()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err("Cannot access media preferences.".into()),
        }
    }
    fn save(&self, dir: &Path) -> Result<()> {
        let mut tmp = NamedTempFile::new_in(dir).map_err(|_| "Cannot create preferences file.")?;
        let data = serde_json::to_vec(self).map_err(|_| "This file path cannot be saved.")?;
        tmp.write_all(&data)
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|_| "Cannot write preferences file.")?;
        tmp.persist(dir.join("media.json"))
            .map_err(|_| "Cannot save media preferences.")?;
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Origin {
    page: Page,
    day: Option<NaiveDate>,
    selection: Option<u64>,
    backlog: bool,
}

#[derive(Default)]
pub struct Media {
    synology: synology::State,
    prefs: Option<Preferences>,
    origin: Option<Origin>,
    episode: Option<(u64, u64)>,
    query: String,
    key: String,
    matches: Vec<subtitles::Match>,
    expanded: bool,
    epoch: u64,
    busy: Option<&'static str>,
    status: String,
}
impl Media {
    fn stop(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.busy = None;
        self.status.clear();
        self.matches.clear();
    }
    fn edit(
        &mut self,
        dir: &Path,
        key: &str,
        change: impl FnOnce(&mut Preferences, &mut Files),
    ) -> Result<()> {
        let mut next = self.prefs.clone().ok_or("Missing preferences.")?;
        let mut files = next.links.remove(key).unwrap_or_default();
        change(&mut next, &mut files);
        if files.video.is_some() || files.subtitle.is_some() {
            next.links.insert(key.into(), files);
        }
        next.save(dir)?;
        self.prefs = Some(next);
        Ok(())
    }
}

#[derive(Clone)]
pub enum Event {
    Synology(Box<synology::Action>),
    Open(u64, u64),
    Mounted,
    Back,
    Player(Player),
    Language(Language),
    Choose(Kind),
    Picked(u64, Kind, Result<Option<PathBuf>>),
    Unlink(Kind),
    Play,
    Started(u64, Result<()>),
    Folder,
    Online,
    Query(String),
    Key(String),
    Search,
    Results(u64, Result<Vec<subtitles::Match>>),
    Download(u64),
    Downloaded(u64, u64, Result<std::sync::Arc<Vec<u8>>>),
}
impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Media event")
    }
}
fn message(event: Event) -> Msg {
    Msg::Media(Box::new(event))
}

impl App {
    pub fn forget_media(&mut self, id: u64) {
        let Some(store) = &self.store else { return };
        if self.media.prefs.is_none() && !store.dir.join("media.json").exists() {
            return;
        }
        let Ok(mut prefs) = Preferences::load(&store.dir) else {
            return;
        };
        let prefix = format!("{id}-");
        let before = prefs.links.len();
        prefs.links.retain(|k, _| !k.starts_with(&prefix));
        if before != prefs.links.len()
            && let Err(e) = prefs.save(&store.dir)
        {
            self.error = Some(e);
            return;
        }
        self.media.prefs = Some(prefs);
    }
    pub fn media_event(&mut self, event: Event) -> Task<Msg> {
        match self.try_media_event(event) {
            Ok(task) => task,
            Err(reason) => {
                self.media.busy = None;
                if self.page == Page::Media {
                    self.media.status = reason
                } else {
                    self.error = Some(reason)
                }
                Task::none()
            }
        }
    }
    fn try_media_event(&mut self, event: Event) -> Result<Task<Msg>> {
        use Event::*;
        let dir = self
            .store
            .as_ref()
            .ok_or("Library unavailable.")?
            .dir
            .clone();
        if let Open(show_id, ep_id) = event {
            let Some(show) = self.library.show(show_id) else {
                return Ok(Task::none());
            };
            if !show.episodes.iter().any(|ep| ep.id == ep_id) {
                return Ok(Task::none());
            }
            let query = show.name.clone();
            if self.media.prefs.is_none() {
                self.media.prefs = Some(Preferences::load(&dir)?);
            }
            if self.media.key.is_empty() {
                self.media.key = std::env::var("TV_TIME_OPENSUBTITLES_API_KEY")
                    .or_else(|_| std::env::var("AIRLUME_OPENSUBTITLES_API_KEY"))
                    .unwrap_or_default();
            }
            self.cancel();
            self.media.stop();
            self.media.origin = Some(Origin {
                page: self.page,
                selection: self.selection.take(),
                day: self.day.take(),
                backlog: self.backlog,
            });
            self.media.episode = Some((show_id, ep_id));
            self.media.query = query;
            self.media.expanded = false;
            self.backlog = false;
            self.page = Page::Media;
            return Ok(self.media.synology.close());
        }
        if let Synology(action) = event {
            if self.page != Page::Media {
                let close = self.media.synology.close();
                return Ok(Task::batch([close, self.media.synology.handle(*action)]));
            }
            return Ok(self.media.synology.handle(*action));
        }
        if self.page != Page::Media {
            return Ok(Task::none());
        }
        let state = &mut self.media;
        if let Back = event {
            let close = state.synology.close();
            state.stop();
            state.episode = None;
            if let Some(origin) = state.origin.take() {
                self.page = origin.page;
                self.selection = origin.selection.filter(|s| self.library.show(*s).is_some());
                self.day = origin.day;
                self.backlog = origin.backlog;
                // The inspector may have been awaiting metadata while media hid
                // its selection. Resume through the cached detail path.
                if let Some(id) = self.selection {
                    return Ok(Task::batch([
                        close,
                        self.metadata_event(crate::metadata::Event::Details(id)),
                    ]));
                }
            } else {
                self.page = Page::Schedule
            }
            return Ok(close);
        }
        let Some((show, id)) = state.episode else {
            return Ok(Task::none());
        };
        let ep = self
            .library
            .show(show)
            .and_then(|s| s.episodes.iter().find(|e| e.id == id))
            .ok_or("Episode unavailable.")?;
        let Some(prefs) = &state.prefs else {
            return Ok(Task::none());
        };
        let index = format!("{show}-{id}");
        let files = prefs.links.get(&index).cloned().unwrap_or_default();
        let (lang, player) = (prefs.language, prefs.player);
        let epoch = state.epoch;
        match event {
            Picked(token, kind, result) if token == epoch => {
                state.busy = None;
                if let Some(path) = result? {
                    let path = kind.validate(&path)?;
                    state.edit(&dir, &index, |_, f| match kind {
                        Kind::Video => {
                            let auto = local::sidecar(&path, lang);
                            if f.video.is_some() || f.subtitle.is_none() {
                                f.subtitle = auto
                            }
                            f.video = Some(path);
                        }
                        Kind::Subtitle => f.subtitle = Some(path),
                    })?;
                }
            }
            Started(token, result) if token == epoch => {
                state.busy = None;
                result?;
                state.status = "Sent to player. Mark the episode watched when you finish.".into();
            }
            Results(token, result) if token == epoch => {
                state.busy = None;
                state.matches = result?;
                if state.matches.is_empty() {
                    state.status = "No matches. Try another title or language.".into()
                }
            }
            Downloaded(token, file_id, result) if token == epoch => {
                state.busy = None;
                let bytes = result?;
                let path = local::store_subtitle(&dir, &index, lang, file_id, &bytes)?;
                state.edit(&dir, &index, |_, f| f.subtitle = Some(path))?;
                state.stop();
                state.expanded = false;
                state.status = "Saved and linked subtitles.".into();
            }
            _ if state.busy.is_some() => {}
            Mounted => {
                let close = state.synology.close();
                return Ok(Task::batch([
                    close,
                    self.try_media_event(Choose(Kind::Video))?,
                ]));
            }
            Choose(kind) => {
                state.stop();
                state.busy = Some("Choosing a file…");
                let epoch = state.epoch;
                return Ok(Task::perform(kind.pick(), move |r| {
                    message(Picked(epoch, kind, r))
                }));
            }
            Unlink(kind) => {
                state.stop();
                state.edit(&dir, &index, |_, f| match kind {
                    Kind::Subtitle => f.subtitle = None,
                    Kind::Video => f.video = None,
                })?;
            }
            Play => {
                state.stop();
                state.busy = Some("Opening player…");
                let epoch = state.epoch;
                return Ok(Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || local::play(player, files))
                            .await
                            .map_err(|_| "Could not open player.")?
                    },
                    move |r| message(Started(epoch, r)),
                ));
            }
            Folder => {
                let file = Kind::Subtitle
                    .validate(files.subtitle.as_deref().ok_or("Choose subtitles first.")?)?;
                open::that_detached(file.parent().ok_or("Missing folder.")?)
                    .map_err(|_| "Cannot open folder.")?;
            }
            Player(p) => {
                state.edit(&dir, &index, |prefs, _| prefs.player = p)?;
                state.status.clear();
            }
            Language(l) => {
                state.stop();
                state.edit(&dir, &index, |prefs, f| {
                    prefs.language = l;
                    if let Some(video) = &f.video
                        && (f.subtitle.is_none() || f.subtitle == local::sidecar(video, lang))
                    {
                        f.subtitle = local::sidecar(video, l);
                    }
                })?;
            }
            Online => {
                state.stop();
                state.expanded = !state.expanded
            }
            Key(key) => {
                state.stop();
                state.key = key
            }
            Query(query) => {
                state.stop();
                state.query = query
            }
            Search if !state.query.trim().is_empty() => {
                state.stop();
                let api = subtitles::Catalog::new(&state.key)?;
                let (season, number, query, epoch) =
                    (ep.season, ep.number, state.query.clone(), state.epoch);
                state.busy = Some(SEARCHING);
                return Ok(Task::perform(
                    async move { api.search(query, season, number, lang.code()).await },
                    move |r| message(Results(epoch, r)),
                ));
            }
            Download(file_id) if state.matches.iter().any(|m| m.id == file_id) => {
                let api = subtitles::Catalog::new(&state.key)?;
                state.epoch = state.epoch.wrapping_add(1);
                let epoch = state.epoch;
                state.busy = Some("Downloading subtitles…");
                return Ok(Task::perform(
                    async move { api.download(file_id).await.map(std::sync::Arc::new) },
                    move |r| message(Downloaded(epoch, file_id, r)),
                ));
            }
            _ => {}
        }
        Ok(Task::none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use iced_test::Simulator;
    use tv_time_core::{Episode, Show};

    fn fixture() -> (tempfile::TempDir, App) {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().into()));
        app.library.merge(Show {
            id: 12,
            name: "Northbound".into(),
            episodes: (1..=2)
                .map(|n| Episode {
                    id: n,
                    season: 1,
                    number: Some(n as u32),
                    title: format!("Chapter {n}"),
                    airs: None,
                    special: false,
                    marks: Default::default(),
                })
                .collect(),
        });
        app.page = Page::Library;
        app.selection = Some(12);
        let _ = app.media_event(Event::Open(12, 1));
        app.media.key.clear();
        (dir, app)
    }

    #[test]
    fn local_link_is_device_only_and_unlink_does_not_delete_files() {
        let (dir, mut app) = fixture();
        let video = dir.path().join("Synthetic.MP4");
        let srt = video.with_extension("ar.srt");
        fs::write(&video, b"").unwrap();
        fs::write(&srt, b"").unwrap();
        let _ = app.media_event(Event::Key("test-key-only".into()));
        let _ = app.media_event(Event::Language(Language::Arabic));
        let _ = app.media_event(Event::Player(Player::Vlc));
        let _ = app.media_event(Event::Picked(
            app.media.epoch,
            Kind::Video,
            Ok(Some(video.clone())),
        ));
        let prefs = Preferences::load(dir.path()).unwrap();
        assert_eq!(
            prefs.links["12-1"].subtitle.as_ref(),
            Some(&srt.canonicalize().unwrap())
        );
        assert!(prefs.player == Player::Vlc);
        assert!(prefs.language == Language::Arabic);
        assert!(
            !fs::read_to_string(dir.path().join("media.json"))
                .unwrap()
                .contains("test-key-only")
        );
        let backup = dir.path().join("export.json");
        Store::export(&backup, &app.library).unwrap();
        assert!(
            !fs::read_to_string(backup)
                .unwrap()
                .contains("Synthetic.MP4")
        );
        let _ = app.media_event(Event::Unlink(Kind::Subtitle));
        assert!(
            app.media.prefs.as_ref().unwrap().links["12-1"]
                .subtitle
                .is_none()
        );
        app.forget_media(12);
        assert!(Preferences::load(dir.path()).unwrap().links.is_empty());
        assert!(video.exists() && srt.exists());
    }

    #[test]
    fn navigation_discards_stale_downloads_and_preserves_marks() {
        let (dir, mut app) = fixture();
        let token = app.media.epoch;
        let _ = app.media_event(Event::Back);
        assert!(app.page == Page::Library && app.selection == Some(12));
        let _ = app.media_event(Event::Open(12, 2));
        let result = Ok(std::sync::Arc::new(
            b"1\n00:00:01,000 --> 00:00:02,000\nTest".to_vec(),
        ));
        let _ = app.media_event(Event::Downloaded(token, 42, result.clone()));
        assert!(!dir.path().join("Subtitles").exists());
        let _ = app.media_event(Event::Downloaded(app.media.epoch, 42, result));
        let prefs = Preferences::load(dir.path()).unwrap();
        assert!(prefs.links["12-2"].subtitle.as_ref().unwrap().is_file());
        assert!(!prefs.links.contains_key("12-1"));
        assert!(
            app.library.show(12).unwrap().episodes[1]
                .marks
                .watched_at
                .is_none()
        );
    }

    #[test]
    fn synology_fallback_opens_the_normal_file_picker_and_clears_credentials() {
        let (dir, mut app) = fixture();
        let click = |app: &mut App, label: &str| {
            let mut sim =
                Simulator::with_size(Default::default(), iced::Size::new(726., 725.), app.view());
            if label == "Back" {
                sim.click(iced::widget::Id::new("back")).unwrap();
            } else {
                sim.click(label).unwrap();
            }
            let messages = sim.into_messages().collect::<Vec<_>>();
            assert_eq!(messages.len(), 1);
            for msg in messages {
                let _ = app.update(msg);
            }
        };
        assert!(!app.media.synology.expanded);
        click(&mut app, "Synology");
        assert!(app.media.synology.expanded);
        let _ = app.media_event(synology::event(synology::Action::Password(
            "test-only".into(),
        )));
        click(&mut app, "Use mounted folder…");
        assert!(app.media.synology.password.is_empty() && !app.media.synology.expanded);
        assert_eq!(app.media.busy, Some("Choosing a file…"));
        let path = dir.path().join("Mounted.mkv");
        fs::write(&path, []).unwrap();
        let _ = app.media_event(Event::Picked(
            app.media.epoch,
            Kind::Video,
            Ok(Some(path.clone())),
        ));
        let file = dir.path().join("media.json");
        assert!(!fs::read_to_string(file).unwrap().contains("test-only"));
        let prefs = Preferences::load(dir.path()).unwrap();
        assert_eq!(
            prefs.links["12-1"].video,
            Some(path.canonicalize().unwrap())
        );
    }
    #[test]
    fn compact_media_panel_search_and_back() {
        let (_dir, mut app) = fixture();
        let click = |app: &mut App, label: &str| {
            let mut sim =
                Simulator::with_size(Default::default(), iced::Size::new(725., 510.), app.view());
            if label == "Back" {
                sim.click(iced::widget::Id::new("back")).unwrap();
            } else {
                sim.click(label).unwrap();
            }
            for msg in sim.into_messages() {
                if let Msg::Media(event) = msg {
                    let _ = app.media_event(*event);
                }
            }
        };
        click(&mut app, "Find online");
        assert!(app.media.expanded);
        click(&mut app, "Back");
        assert!(app.page == Page::Library);
    }
    #[tokio::test]
    #[ignore = "Launches the system player for an explicitly selected silent local QA video."]
    async fn live_silent_video_handoff() {
        use iced::futures::StreamExt;
        use iced_test::runtime::{Action, task::into_stream};
        let (_dir, mut app) = fixture();
        let path = PathBuf::from(std::env::var_os("AIRLUME_TEST_VIDEO").unwrap());
        let key = app.media.epoch;
        let _ = app.media_event(Event::Picked(key, Kind::Video, Ok(Some(path))));
        let task = app.media_event(Event::Play);
        let mut stream = into_stream(task).unwrap();
        let Some(Action::Output(m)) = stream.next().await else {
            panic!("Missing player response")
        };
        let _ = app.update(m);
        assert!(app.media.status.starts_with("Sent to player"));
        assert!(
            app.library.show(12).unwrap().episodes[0]
                .marks
                .watched_at
                .is_none()
        );
    }
}
