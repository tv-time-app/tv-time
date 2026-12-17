mod finder;
pub use finder::{Finder, OrderBy, Scope};
#[cfg(test)]
mod live;

use super::*;
use crate::{
    migration::Review,
    trakt::{Api, Device, Outcome, Session},
    transfers::{Command, Config, Input, Job, Kind, Remote},
};
use std::{path::PathBuf, sync::Arc};

#[derive(Default)]
pub struct Services {
    pub finder: Option<Finder>,
    pub client_id: String,
    pub token: Option<Session>,
    pub code: Option<String>,
    pub verification: String,
    pub busy: Option<&'static str>,
    pub status: String,
    pub preview: Option<Arc<Review>>,
    pub revision: u64,
    pub staged_at: u64,
    pub auth_generation: u64,
    pub config: Config,
    pub connected: bool,
    pub jobs: Vec<Job>,
    pub files: Option<(String, Vec<transfers::FileEntry>)>,
    pub removing: Option<String>,
    pub file_epoch: u64,
    pub target: Option<(u64, u64)>,
    pub magnet: String,
    pub job_pending: bool,
    pub job_note: String,
    pub job_error: String,
    pub generation: u64,
    pub last_sync: Option<String>,
    pub source: indexer::Source,
    pub xem: rules::Xem,
    pub term: String,
    pub searching: bool,
    pub results: Vec<indexer::Candidate>,
    pub search_note: String,
    pub share_hash: Option<usize>,
    pub(crate) failed_search: bool,
    pub search_epoch: u64,
    pub show_source: bool,
    pub automatic: std::collections::HashSet<u64>,
    pub attempted: std::collections::HashMap<(u64, u64), chrono::DateTime<Utc>>,
    pub edit_client: bool,
    pub filters: bool,
    pub auto_note: String,
    pub auto_due: bool,
    pub pending_magnet: Option<String>,
    pub pending_removal: Option<(String, String)>,
    pub remote: Arc<tokio::sync::Mutex<Option<Remote>>>,
}

#[derive(Clone)]
pub enum Selection {
    OpenDefault,
    OpenMagnet,
    Save,
    Add,
    Automatic((u64, u64), String),
}

#[derive(Clone)]
pub enum Event {
    Find(u64, Scope),
    FindFile,
    Quality(&'static str),
    SortHits(OrderBy),
    FindWith(Option<sources::Engine>),
    ChooseListing(u64, usize),
    ListingAction(u64, usize, Selection),
    CloseFinder,
    AdvancedFinder,
    ClientId(String),
    Indexer,
    Engine(sources::Engine),
    OpenSearch(u64),
    SaveMagnet(u64),
    ConfirmHash(u64, usize, bool),
    SelectResult(u64, usize, Selection),
    Resolved(u64, Selection, Outcome<Input>),
    DestinationChosen(u64, Outcome<Option<TorrentDestination>>),
    TorrentSaved(u64, Outcome<Option<PathBuf>>),
    EditClient,
    Filters,
    Rule(rules::Edit),
    Xem(rules::XemEvent),
    Destination(u64, bool, String),
    SourceEdit(&'static str, String),
    SaveFeed,
    LoadFeed,
    ForgetFeed,
    Search,
    Auto,
    Allow(u64, bool),
    Matches(u64, Option<(u64, u64)>, Outcome<Vec<indexer::Candidate>>),
    Device,
    Code(u64, Outcome<Device>),
    Authorized(u64, Outcome<Session>),
    Activate,
    RecoverLogin,
    Disconnect,
    Cancel,
    Import,
    Export,
    Exported(Outcome<Option<PathBuf>>),
    OpenRecovery,
    Prepared(u64, Outcome<Review>, Option<Session>),
    Sync,
    SyncRemovals,
    Ready(u64, Outcome<Review>),
    Apply(bool),
    Discard,
    Published(Outcome<()>),
    Client(Kind),
    Host(String),
    User(String),
    Password(String),
    Magnet(String),
    File,
    Chosen(u64, Option<(u64, u64)>, Outcome<Option<Input>>),
    SaveClient,
    RestoreClient,
    ForgetClient,
    Link(u64, u64),
    Unlink,
    Visible(u64, bool),
    Poll,
    Files(String),
    Listed(u64, String, Outcome<Vec<transfers::FileEntry>>),
    AskRemove(Option<String>),
    ConfirmRemove(String),
    Run(Command),
    Finished(u64, Outcome<Vec<Job>>, Option<(String, (u64, u64))>),
}

pub fn msg(e: Event) -> Msg {
    Msg::Service(Box::new(e))
}
impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Integration event")
    }
}

#[test]
fn downloader_handoff_validates_files_and_preserves_magnet_hash() {
    let bytes =
        b"d4:infod6:lengthi1e4:name4:test12:piece lengthi1e6:pieces20:01234567890123456789ee"
            .to_vec();
    let hash = Input::File(bytes.clone()).hash().unwrap();
    let uri = handoff(Input::File(bytes.clone()), true).unwrap();
    assert_eq!(uri.to_str().unwrap(), format!("magnet:?xt=urn:btih:{hash}"));
    assert_eq!(
        handoff(Input::Magnet(uri.clone().into_string().unwrap()), false).unwrap(),
        uri
    );
    let dest = PathBuf::from(handoff(Input::File(bytes.clone()), false).unwrap());
    assert_eq!(std::fs::read(&dest).unwrap(), bytes);
    assert_eq!(dest.extension().unwrap(), "torrent");
    std::fs::remove_file(dest).unwrap();
    assert!(handoff(Input::Magnet("https://example.org".into()), false).is_err());
}

fn handoff(input: Input, magnet_only: bool) -> Outcome<std::ffi::OsString> {
    use std::io::Write;
    let hash = input.hash()?;
    match input {
        Input::Magnet(uri) => Ok(uri.trim().into()),
        Input::File(_) if magnet_only && hash.len() == 64 => {
            Ok(format!("magnet:?xt=urn:btmh:1220{hash}").into())
        }
        Input::File(_) if magnet_only => Ok(format!("magnet:?xt=urn:btih:{hash}").into()),
        Input::File(bytes) => {
            let mut tmp = tempfile::Builder::new()
                .prefix("tv-time-")
                .suffix(".torrent")
                .tempfile()
                .map_err(|_| "Could not prepare the torrent file.")?;
            tmp.write_all(&bytes)
                .map_err(|_| "Could not write the torrent file.")?;
            let (_, path) = tmp
                .keep()
                .map_err(|_| "Could not hand off the torrent file.")?;
            Ok(path.into_os_string())
        }
    }
}

fn read_file(path: &std::path::Path, limit: u64) -> Outcome<Vec<u8>> {
    use std::io::Read;
    let mut bytes = vec![];
    let f = std::fs::File::open(path).map_err(|_| "Could not open that file.")?;
    f.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read that file.")?;
    if bytes.len() as u64 > limit {
        return Err("The selected file is too large.".into());
    }
    Ok(bytes)
}
pub(crate) async fn choose(torrent: bool) -> Outcome<Option<Vec<u8>>> {
    let dialog = rfd::AsyncFileDialog::new();
    let dialog = if torrent {
        dialog.add_filter("Torrent", &["torrent"])
    } else {
        dialog.add_filter("Backup", &["json", "backup", "dtv", "txt"])
    };
    let Some(file) = dialog.pick_file().await else {
        return Ok(None);
    };
    read_file(file.path(), if torrent { 16_000_000 } else { 128_000_000 }).map(Some)
}
fn save_torrent(path: &std::path::Path, bytes: &[u8]) -> Outcome<()> {
    use std::io::Write;
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("torrent"))
    {
        return Err("Choose a file ending in .torrent.".into());
    }
    let parent = path.parent().ok_or("Choose a destination folder.")?;
    let mut tmp =
        tempfile::NamedTempFile::new_in(parent).map_err(|_| "Cannot write to this folder.")?;
    tmp.write_all(bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|_| "Failed to write torrent file.")?;
    tmp.persist_noclobber(path)
        .map_err(|_| "Could not save the torrent. Choose a new file name.")?;
    Ok(())
}

#[derive(Clone)]
pub struct TorrentDestination {
    path: PathBuf,
    bytes: Vec<u8>,
}

async fn choose_torrent(input: Input) -> Outcome<Option<TorrentDestination>> {
    let hash = input.hash()?;
    let Input::File(bytes) = input else {
        return Err("This result only provides a magnet link.".into());
    };
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_file_name(format!("{}.torrent", &hash[..12]))
        .add_filter("Torrent", &["torrent"])
        .save_file()
        .await
    else {
        return Ok(None);
    };
    Ok(Some(TorrentDestination {
        path: file.path().to_owned(),
        bytes,
    }))
}
impl Services {
    fn api(&self) -> Outcome<Api> {
        Api::new(&self.client_id, self.token.clone())
    }
    fn reset_search(&mut self) {
        if let Some(f) = self.finder.as_mut() {
            f.selected = None;
            f.adding = None;
        }
        self.xem = Default::default();
        self.searching = false;
        self.search_epoch += 1;
        self.results.clear();
        self.search_note.clear();
        self.share_hash = None;
        self.failed_search = false;
    }
    pub fn leave_transfers(&mut self) {
        self.share_hash = None;
        if self.target.take().is_some() || self.searching {
            self.term.clear();
            self.magnet.clear();
            self.reset_search();
        }
    }
    pub fn forget_show(&mut self, id: u64) {
        self.automatic.remove(&id);
        self.attempted.retain(|(sid, _), _| *sid != id);
        self.auto_note.clear();
        if self.target.is_some_and(|(sid, _)| sid == id) {
            self.leave_transfers();
        }
    }
    fn clear_auto(&mut self) {
        self.automatic.clear();
        self.auto_due = false;
        self.attempted.clear();
        self.auto_note.clear();
    }
    fn edit(&mut self) {
        self.connected = false;
        self.remote = Default::default();
        self.clear_auto();
        self.reset_search();
        self.generation += 1;
        self.jobs.clear();
        self.files = None;
        self.file_epoch += 1;
        self.removing = None;
        self.job_note.clear();
        self.job_error.clear();
        self.job_pending = false;
        self.pending_magnet = None;
        self.pending_removal = None;
    }
    pub fn browser_search(&self) -> Option<url::Url> {
        if self.all_sources()
            || self.source.route(self.active_engine()).is_some()
            || !self.failed_search
            || (!self.show_source && self.finder.is_none())
            || self.searching
            || self.term.trim().is_empty()
        {
            return None;
        }
        // Rebuild from a known provider and the current user's search. Never
        // open URLs embedded in a response, an error or a Torznab config.
        self.active_engine().browser_url(&self.search_term()).ok()
    }

    fn save_magnet(&mut self, magnet: String) -> Task<Msg> {
        self.share_hash = None;
        self.failed_search = false;
        let Some(hash) = sources::magnet_hash(magnet.trim()) else {
            self.search_note = "Paste a single magnet with a valid v1 info hash.".into();
            return Task::none();
        };
        if hash.len() != 40 {
            self.search_note = "Choose a direct torrent file for this v2 magnet.".into();
            return Task::none();
        }
        self.searching = true;
        self.search_epoch += 1;
        let epoch = self.search_epoch;
        self.search_note = "Checking torrent metadata…".into();
        Task::perform(
            async move {
                // Keep the user-supplied URI, including any private tracker keys,
                // out of the task and the provider entirely.
                let public_id = format!("magnet:?xt=urn:btih:{hash}");
                let input = sources::magnet_file(&public_id).await?;
                if !matches!(&input, Input::File(_)) || input.hash()? != hash {
                    return Err("The retrieved file does not match this magnet.".into());
                }
                Ok(input)
            },
            move |result| msg(Event::Resolved(epoch, Selection::Save, result)),
        )
    }
    fn resolve_hit(&mut self, hit: indexer::Candidate, selection: Selection) -> Task<Msg> {
        self.share_hash = None;
        self.failed_search = false;
        self.searching = true;
        self.search_epoch += 1;
        let epoch = self.search_epoch;
        let mut source = self.source.clone();
        source.engine = if self.all_sources() {
            hit.engine()
        } else {
            self.active_engine()
        };
        let file = matches!(selection, Selection::Save);
        if !matches!(selection, Selection::Automatic(..)) {
            self.search_note = "Checking transfer…".into()
        }
        Task::perform(
            async move { source.resolve(&hit, file).await },
            move |result| msg(Event::Resolved(epoch, selection.clone(), result)),
        )
    }
    fn add_command(&self, input: Input, show: Option<u64>) -> Outcome<Command> {
        if let Some(rule) = show.and_then(|id| self.source.rules.get(&id)) {
            let location = &rule.destination;
            if !location.folder.is_empty() || !location.category.is_empty() {
                location.validate(self.config.kind)?;
                return Ok(Command::AddWith(input, location.clone()));
            }
        }
        Ok(Command::Add(input))
    }
    fn run(&mut self, cmd: Command, link: Option<(String, (u64, u64))>) -> Task<Msg> {
        self.job_pending = true;
        self.job_error.clear();
        let remote = self.remote.clone();
        let cfg = self.config.clone();
        let generation = self.generation;
        Task::perform(
            async move {
                let mut session = remote.lock().await;
                let mut client = match session.take() {
                    Some(client) => client,
                    None => Remote::connect(cfg).await?,
                };
                let jobs = client.execute(&cmd).await?;
                *session = Some(client);
                Ok(jobs)
            },
            move |result| msg(Event::Finished(generation, result, link.clone())),
        )
    }
    pub fn target_name(&self, library: &Library) -> Option<String> {
        let (show, id) = self.target?;
        let s = library.show(show)?;
        let e = s.episodes.iter().find(|e| e.id == id)?;
        Some(format!("{}  ·  {}", s.name, e.code()))
    }
    pub fn link_key(&self, hash: &str) -> String {
        format!(
            "{}|{}|{}",
            self.config.kind,
            self.config.host.trim().trim_end_matches('/'),
            hash
        )
    }
}
impl App {
    pub fn service(&mut self, event: Event) -> Task<Msg> {
        match self.try_service(event) {
            Ok(t) => t,
            Err(e) => {
                if self.services.finder.is_some() {
                    self.services.search_note = e;
                } else {
                    self.error = Some(e);
                }
                Task::none()
            }
        }
    }
    fn try_service(&mut self, event: Event) -> Outcome<Task<Msg>> {
        use Event::*;
        let s = &mut self.services;
        match event {
            ClientId(id) if s.busy.is_none() && s.token.is_none() => s.client_id = id.trim().into(),
            Device if s.busy.is_none() => {
                let api = s.api()?;
                api.validate()?;
                s.auth_generation += 1;
                let epoch = s.auth_generation;
                s.busy = Some("Requesting a sign-in code…");
                s.status.clear();
                return Ok(Task::perform(async move { api.device().await }, move |r| {
                    msg(Code(epoch, r))
                }));
            }
            Code(epoch, result) if epoch == s.auth_generation => {
                s.busy = None;
                let d = result?;
                s.code = Some(d.user_code.clone());
                s.verification = d.verification_url.clone();
                let _ = open::that_detached(&s.verification);
                let api = s.api()?;
                s.busy = Some("Waiting for authorization…");
                return Ok(Task::perform(async move { api.poll(d).await }, move |r| {
                    msg(Authorized(epoch, r))
                }));
            }
            Authorized(epoch, result) if epoch == s.auth_generation => {
                s.busy = None;
                s.code = None;
                let token = result?;
                s.status = if trakt::persist(&token).is_ok() {
                    "Connected. Session saved in your system credential store.".into()
                } else {
                    "Connected for this session only. Credential store unavailable.".into()
                };
                s.token = Some(token)
            }
            Activate => {
                open::that_detached(&s.verification)
                    .map_err(|_| "Visit auth.trakt.tv/activate to sign in.")?;
            }
            RecoverLogin if s.busy.is_none() => {
                let token = trakt::saved()?;
                s.client_id = token.client_id.clone();
                s.token = Some(token);
                s.status = "Saved session loaded.".into()
            }
            Disconnect if s.busy.is_none() => {
                s.auth_generation += 1;
                s.code = None;
                s.token = None;
                s.preview = None;
                s.last_sync = None;
                s.status =
                    "Disconnected on this device. Revoke access in Trakt to end remote sessions."
                        .into();
                trakt::vault("trakt")?.delete_credential().map_err(
                    |_| "Session closed. Could not confirm removal from the credential store.",
                )?;
            }
            Cancel => {
                s.auth_generation += 1;
                s.busy = None;
                s.code = None;
                s.preview = None;
                s.status.clear();
            }
            Sync | SyncRemovals | Import if s.busy.is_none() => {
                let sync = matches!(event, Sync | SyncRemovals);
                let include_removals = matches!(event, SyncRemovals);
                let dir = self.store.as_ref().ok_or("No library open.")?.dir.clone();
                let mut api = s.api()?;
                s.preview = None;
                s.staged_at = s.revision;
                s.auth_generation += 1;
                let epoch = s.auth_generation;
                s.busy = Some(if sync {
                    "Comparing history and collection…"
                } else {
                    "Reading backup and matching shows…"
                });
                s.status.clear();
                self.error = None;
                let library = self.library.clone();
                return Ok(Task::perform(
                    async move {
                        if sync {
                            if let Some(renewed) = api.refresh().await? {
                                trakt::persist(&renewed)?;
                                api.session = Some(renewed)
                            }
                            // Keep a renewed token in memory even if a later API call fails.
                            let review =
                                reconcile::preview(&api, library, &dir, include_removals).await;
                            Ok(Some((review, api.session)))
                        } else if let Some(data) = choose(false).await? {
                            Ok(Some((
                                reconcile::import(&api, library, &data, &dir).await,
                                None,
                            )))
                        } else {
                            Ok(None)
                        }
                    },
                    move |result: Outcome<Option<(Outcome<Review>, Option<Session>)>>| match result
                    {
                        Ok(Some((review, token))) => msg(Prepared(epoch, review, token)),
                        Ok(None) => msg(Ready(epoch, Err(String::new()))),
                        Err(e) => msg(Ready(epoch, Err(e))),
                    },
                ));
            }
            Prepared(epoch, review, token) if epoch == s.auth_generation => {
                if let Some(t) = token {
                    s.token = Some(t);
                }
                return Ok(self.service(Ready(epoch, review)));
            }
            Ready(epoch, r) if epoch == s.auth_generation => {
                s.busy = None;
                if r.as_ref().is_err_and(String::is_empty) {
                    return Ok(Task::none());
                }
                let review = r?;
                if s.staged_at != s.revision {
                    return Err("Your library changed. Prepare a fresh preview.".into());
                }
                s.preview = Some(Arc::new(review));
            }
            Discard => s.preview = None,
            Apply(push) if s.busy.is_none() => {
                let review = s.preview.take().ok_or("Review is no longer available.")?;
                if s.staged_at != s.revision {
                    return Err("The library changed. Review again before applying.".into());
                }
                let api = s.api()?;
                let store = self.store.as_ref().ok_or("No local library.")?;
                store
                    .recovery(&self.library)
                    .map_err(|_| "Could not save the recovery copy. Nothing changed.")?;
                if !self.commit(|l| *l = review.library.clone()) {
                    return Ok(Task::none());
                }
                self.selection = None;
                self.backdrop_epoch += 1;
                self.backdrop_attempt = None;
                self.backdrop = None;
                self.services.clear_auto();
                self.services.leave_transfers();
                self.services.reset_search();
                self.day = None;
                self.cancel();
                self.services.status =
                    "Library saved. A copy of the previous library is in Recovery.".into();
                review.checkpoint()?;
                if push && review.upload.len() > 0 {
                    self.services.busy = Some("Saving new episodes to Trakt…");
                    return Ok(Task::perform(
                        async move { review.upload.publish(&api).await },
                        |r| msg(Published(r)),
                    ));
                }
            }
            Published(result) => {
                s.busy = None;
                result.map_err(|e| {
                    format!("Local changes saved. Some remote changes may be pending. {e}")
                })?;
                s.last_sync = Some(Local::now().format("%b %-d at %H:%M").to_string());
                s.status = "Library and Trakt updated.".into()
            }
            Export if s.busy.is_none() => {
                let lib = self.library.clone();
                let live = self
                    .store
                    .as_ref()
                    .ok_or("Library unavailable.")?
                    .dir
                    .clone();
                s.busy = Some("Exporting…");
                return Ok(Task::perform(
                    async move {
                        let Some(file) = rfd::AsyncFileDialog::new()
                            .set_file_name(format!(
                                "TV Time-{}.json",
                                Local::now().format("%Y-%m-%d")
                            ))
                            .add_filter("JSON", &["json"])
                            .save_file()
                            .await
                        else {
                            return Ok(None);
                        };
                        let path = file.path();
                        if path.parent().and_then(|p| p.canonicalize().ok())
                            == live.canonicalize().ok()
                        {
                            return Err("Export outside the active library directory.".into());
                        }
                        Store::export(path, &lib).map_err(|_| "Could not write backup.")?;
                        Ok(Some(path.to_owned()))
                    },
                    |r| msg(Exported(r)),
                ));
            }
            Exported(r) => {
                s.busy = None;
                if let Some(path) = r? {
                    s.status = format!("Backup saved to {}", path.display())
                }
            }
            OpenRecovery => {
                let path = self
                    .store
                    .as_ref()
                    .ok_or("No library.")?
                    .dir
                    .join("Recovery");
                std::fs::create_dir_all(&path).map_err(|_| "Could not create Recovery.")?;
                open::that_detached(path).map_err(|_| "Cannot open Recovery.")?;
            }
            Visible(id, visible) => {
                self.commit(|l| {
                    if visible {
                        l.hidden.remove(&id);
                    } else {
                        l.hidden.insert(id);
                    }
                });
            }
            FindFile => {
                s.title_finder(String::new());
                return Ok(operation::focus("finder-input"));
            }
            Find(id, scope) => {
                s.begin_finder(&self.library, id, scope)?;
                self.confirm_watch = false;
                self.confirming = false;
                self.browse.menu = false;
                return Ok(Task::batch([
                    self.run_finder_search(),
                    operation::focus("finder-input"),
                ]));
            }
            Quality(tag) if s.finder.is_some() => {
                s.reset_search();
                if let Some(f) = &mut s.finder {
                    f.quality = tag;
                }
                return Ok(self.run_finder_search());
            }
            SortHits(order) => {
                if let Some(f) = &mut s.finder {
                    f.descending = if order == f.order {
                        !f.descending
                    } else {
                        order != OrderBy::Name
                    };
                    f.order = order;
                }
            }
            FindWith(engine) if s.finder.is_some() => {
                s.reset_search();
                if let Some(f) = &mut s.finder {
                    f.engine = engine;
                }
                return Ok(self.run_finder_search());
            }
            ListingAction(epoch, index, kind)
                if s.finder.is_some()
                    && epoch == s.search_epoch
                    && !s.searching
                    && !s.job_pending
                    && index < s.results.len()
                    && !matches!(kind, Selection::Automatic(..)) =>
            {
                let _ = self.service(ChooseListing(epoch, index));
                return Ok(self.service(SelectResult(epoch, index, kind)));
            }
            ChooseListing(epoch, index)
                if s.search_epoch == epoch && index < s.results.len() && !s.searching =>
            {
                if let Some(f) = &mut s.finder {
                    f.selected = Some(index);
                    s.share_hash = None;
                }
            }
            CloseFinder => s.close_finder(),
            AdvancedFinder if s.finder.is_some() => {
                let engine = s.active_engine();
                let target = s.target;
                let query = s.term.clone();
                s.close_finder();
                let task = if let Some((show, episode)) = target {
                    self.service(Link(show, episode))
                } else {
                    self.update(Msg::Go(Page::Transfers))
                };
                if engine.supports_feed() && self.services.source.engine != engine {
                    self.services.clear_auto();
                    self.services.source.engine = engine;
                }
                self.services.show_source = true;
                self.services.filters = true;
                self.services.term = query;
                return Ok(task);
            }
            Indexer => {
                s.show_source = !s.show_source;
                s.reset_search();
            }
            OpenSearch(epoch)
                if s.search_epoch == epoch
                    && (self.page == Page::Transfers || s.finder.is_some()) =>
            {
                if let Some(url) = s.browser_search() {
                    open::that_detached(url.as_str()).map_err(|_| "Could not open the browser.")?;
                }
            }
            SaveMagnet(epoch)
                if s.search_epoch == epoch
                    && !s.show_source
                    && !s.searching
                    && self.page == Page::Transfers =>
            {
                return Ok(s.save_magnet(s.magnet.clone()));
            }
            ConfirmHash(epoch, index, allow)
                if s.search_epoch == epoch
                    && s.share_hash == Some(index)
                    && (s.show_source || s.finder.is_some())
                    && !s.searching
                    && (self.page == Page::Transfers || s.finder.is_some()) =>
            {
                s.share_hash = None;
                if allow
                    && let Some(hit) = s.results.get(index).filter(|hit| hit.private_magnet_only())
                {
                    return Ok(s.save_magnet(hit.magnet.clone()));
                }
            }
            Engine(engine) if engine != s.source.engine => {
                s.reset_search();
                s.clear_auto();
                s.source.engine = engine;
            }
            EditClient => s.edit_client = !s.edit_client,
            Filters => s.filters = !s.filters,
            Xem(event) => return Ok(self.xem_event(event)),
            Destination(show, category, value) if s.target.is_some_and(|(id, _)| id == show) => {
                s.clear_auto();
                s.reset_search();
                let dest = &mut s.source.rules.entry(show).or_default().destination;
                if category {
                    dest.category = value
                } else {
                    dest.folder = value
                }
            }
            Rule(edit) => {
                s.reset_search();
                s.clear_auto();
                s.source.edit(edit)?;
                if let Some((show, id)) = s.target {
                    s.term = s.source.query(&self.library, show, id).unwrap_or_default();
                }
            }
            SaveFeed | LoadFeed | ForgetFeed if s.source.engine.supports_feed() => {
                let engine = s.source.engine;
                let entry = trakt::vault(&format!("torznab-{engine:?}"))?;
                if matches!(event, SaveFeed) {
                    let feed = s.source.route(engine).ok_or("Enter a feed URL.")?;
                    transfers::endpoint(&feed.url)?;
                    let json = serde_json::to_string(feed).map_err(|_| "Cannot encode feed.")?;
                    entry
                        .set_password(&json)
                        .map_err(|_| "Could not save this feed securely.")?;
                    s.search_note = "Feed saved on this device.".into();
                } else {
                    let feed = if matches!(event, LoadFeed) {
                        let raw = entry
                            .get_password()
                            .map_err(|_| "No saved feed found for this source.")?;
                        let feed: rules::Feed =
                            serde_json::from_str(&raw).map_err(|_| "Saved feed is unreadable.")?;
                        transfers::endpoint(&feed.url)?;
                        Some(feed)
                    } else {
                        entry
                            .delete_credential()
                            .map_err(|_| "Could not remove the saved feed.")?;
                        None
                    };
                    s.reset_search();
                    s.clear_auto();
                    if let Some(feed) = feed {
                        s.source.routes.insert(engine, feed);
                        s.search_note =
                            "Feed loaded. Searches for this source use only this feed.".into();
                    } else {
                        s.source.routes.remove(&engine);
                        s.search_note = "Feed removed. Direct search restored.".into();
                    }
                }
            }
            SourceEdit(field, value) => {
                s.reset_search();
                if field != "term" {
                    s.clear_auto();
                }
                let numeric = || {
                    if value.is_empty() {
                        Some(0)
                    } else {
                        value.parse::<u64>().ok()
                    }
                };
                match field {
                    "url" => {
                        s.source.url = value;
                        s.source.key.clear();
                    }
                    "key" => s.source.key = value,
                    "route_url" if s.source.engine.supports_feed() => {
                        if value.is_empty() {
                            s.source.routes.remove(&s.source.engine);
                        } else {
                            let feed = s.source.routes.entry(s.source.engine).or_default();
                            feed.url = value;
                            feed.key.clear();
                        }
                    }
                    "route_key" if s.source.engine.supports_feed() => {
                        if let Some(feed) = s.source.routes.get_mut(&s.source.engine) {
                            feed.key = value;
                        }
                    }
                    "term" => s.term = value,
                    "include" => s.source.require = value,
                    "exclude" => s.source.exclude = value,
                    "seeds" => s.source.min_seeds = numeric().unwrap_or(s.source.min_seeds),
                    "min" => s.source.min_mb = numeric().unwrap_or(s.source.min_mb),
                    "max" => s.source.max_mb = numeric().unwrap_or(s.source.max_mb),
                    "delay" => s.source.delay = numeric().unwrap_or(s.source.delay).min(1440),
                    _ => {}
                }
            }
            Allow(id, true) if s.connected && s.source.configured() => {
                s.source.for_target(Some((id, 0)))?.validate()?;
                if self.library.show(id).is_none() {
                    return Err("Select a show in your library.".into());
                }
                if let Some(rule) = s.source.rules.get(&id) {
                    rule.destination.validate(s.config.kind)?;
                }
                s.automatic.insert(id);
            }
            Allow(id, false) => {
                s.forget_show(id);
                s.reset_search();
            }
            // A minute tick can coincide with the ten-second client poll.
            // Defer it until the poll returns instead of losing every tick.
            Auto if s.job_pending && s.connected && !s.automatic.is_empty() => {
                s.auto_due = true;
            }
            Auto | Search if !s.searching && !s.job_pending => {
                let mut auto = None;
                let query = if matches!(event, Auto) {
                    if s.finder.is_some()
                        || s.automatic.is_empty()
                        || !s.connected
                        || s.target.is_some()
                        || (s.show_source || !s.magnet.trim().is_empty())
                            && self.page == Page::Transfers
                        || s.preview.is_some()
                        || s.busy.is_some()
                    {
                        return Ok(Task::none());
                    }
                    let now = Utc::now();
                    s.attempted
                        .retain(|_, time| *time > now - chrono::TimeDelta::minutes(15));
                    let Some(target) = s
                        .source
                        .due(&self.library, &s.automatic, now, |id| {
                            self.metadata.runtime(id)
                        })
                        .into_iter()
                        .find(|t| !s.attempted.contains_key(t))
                    else {
                        return Ok(Task::none());
                    };
                    auto = Some(target);
                    s.attempted.insert(target, now);
                    s.source
                        .query(&self.library, target.0, target.1)
                        .ok_or("Episode number unavailable.")?
                } else {
                    s.search_term()
                };
                if auto.is_none() {
                    s.reset_search();
                } else {
                    s.search_epoch += 1;
                }
                let mut source =
                    s.source
                        .for_target(auto.or(s.target).or_else(|| {
                            s.finder.as_ref().and_then(|f| f.show.map(|id| (id, 0)))
                        }))?;
                source.engine = s.active_engine();
                let all = s.all_sources();
                s.searching = true;
                let epoch = s.search_epoch;
                return Ok(Task::perform(
                    async move {
                        if all {
                            source.search_all(&query).await
                        } else {
                            source.search(&query).await
                        }
                    },
                    move |r| msg(Matches(epoch, auto, r)),
                ));
            }
            Matches(epoch, auto, result) if epoch == s.search_epoch => {
                s.searching = false;
                let hits = match result {
                    Ok(h) => h,
                    Err(e) => {
                        if auto.is_some() {
                            s.auto_note = e;
                        } else {
                            s.failed_search = true;
                            s.search_note = e;
                        }
                        return Ok(Task::none());
                    }
                };
                if let Some(target) = auto {
                    if !s.connected
                        || s.job_pending
                        || s.target.is_some()
                        || s.preview.is_some()
                        || s.busy.is_some()
                        || !s
                            .source
                            .due(&self.library, &s.automatic, Utc::now(), |id| {
                                self.metadata.runtime(id)
                            })
                            .contains(&target)
                    {
                        return Ok(Task::none());
                    }
                    let Some(query) = s.source.query(&self.library, target.0, target.1) else {
                        return Ok(Task::none());
                    };
                    if let Some(hit) = hits
                        .iter()
                        .find(|h| indexer::exact_episode(&h.title, &query))
                    {
                        return Ok(s.resolve_hit(hit.clone(), Selection::Automatic(target, query)));
                    }
                    s.auto_note = "No eligible automatic match. Retrying in 15 minutes.".into();
                } else {
                    s.failed_search = hits.is_empty();
                    s.search_note = match hits.len() {
                        0 => "No matches. Check your search and filters.".into(),
                        1 => "1 match".into(),
                        n => format!("{n} matches"),
                    };
                    s.results = hits;
                }
            }
            SelectResult(epoch, index, selection)
                if epoch == s.search_epoch
                    && !s.searching
                    && !s.job_pending
                    && s.finder.as_ref().is_none_or(|f| f.selected == Some(index))
                    && (matches!(
                        selection,
                        Selection::Save | Selection::OpenDefault | Selection::OpenMagnet
                    ) || s.connected && matches!(selection, Selection::Add)) =>
            {
                let hit = s.results.get(index).ok_or("Refresh your search.")?.clone();
                if matches!(selection, Selection::Save) && hit.private_magnet_only() {
                    s.share_hash = Some(index);
                    return Ok(Task::none());
                }
                return Ok(s.resolve_hit(hit, selection));
            }
            Resolved(epoch, selection, result) if epoch == s.search_epoch && s.searching => {
                s.searching = false;
                let input = match result {
                    Ok(input) => input,
                    Err(reason) => {
                        if matches!(selection, Selection::Automatic(..)) {
                            s.auto_note = reason
                        } else {
                            s.failed_search = s.show_source || s.finder.is_some();
                            s.search_note = reason
                        }
                        return Ok(Task::none());
                    }
                };
                match selection {
                    Selection::OpenDefault | Selection::OpenMagnet => {
                        let target = handoff(input, matches!(selection, Selection::OpenMagnet))?;
                        open::that_detached(target)
                            .map_err(|_| "Choose a default torrent client or save the file.")?;
                        s.search_note = "Sent to your default downloader.".into();
                        return Ok(Task::none());
                    }
                    Selection::Save => {
                        s.searching = true;
                        s.search_note = "Choose a destination…".into();
                        return Ok(Task::perform(choose_torrent(input), move |v| {
                            msg(DestinationChosen(epoch, v))
                        }));
                    }
                    Selection::Add => {
                        s.search_note.clear();
                        if !s.connected || s.job_pending {
                            return Err("Client unavailable. Try adding this result again.".into());
                        }
                        return Ok(self.service(Run(Command::Add(input))));
                    }
                    Selection::Automatic(target, query) => {
                        // Re-check eligibility after the file or detail request, since
                        // the client, library or user preferences may have changed.
                        if !s.connected
                            || s.job_pending
                            || s.target.is_some()
                            || s.preview.is_some()
                            || s.busy.is_some()
                            || s.source.query(&self.library, target.0, target.1).as_ref()
                                != Some(&query)
                            || !s
                                .source
                                .due(&self.library, &s.automatic, Utc::now(), |id| {
                                    self.metadata.runtime(id)
                                })
                                .contains(&target)
                        {
                            return Ok(Task::none());
                        }
                        if !indexer::automatic_input(&input, &query) {
                            s.auto_note = "The file name needs manual review.".into();
                            return Ok(Task::none());
                        }
                        let hash = input.hash()?;
                        let key = s.link_key(&hash);
                        if self.library.transfers.contains_key(&key)
                            || s.jobs.iter().any(|j| j.hash.eq_ignore_ascii_case(&hash))
                        {
                            return Ok(Task::none());
                        }
                        let cmd = s.add_command(input, Some(target.0))?;
                        s.auto_note = format!("Automatic match · {query}");
                        return Ok(s.run(cmd, Some((key, target))));
                    }
                }
            }
            // Ignore a late save dialog when its source was changed or closed.
            DestinationChosen(epoch, result) if epoch == s.search_epoch && s.searching => {
                let dest = match result {
                    Ok(Some(v)) => v,
                    Ok(None) => return Ok(self.service(TorrentSaved(epoch, Ok(None)))),
                    Err(reason) => return Ok(self.service(TorrentSaved(epoch, Err(reason)))),
                };
                s.search_note = "Saving torrent file…".into();
                return Ok(Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            save_torrent(&dest.path, &dest.bytes)?;
                            Ok(Some(dest.path))
                        })
                        .await
                        .map_err(|_| "Could not save the torrent file.")?
                    },
                    move |result| msg(TorrentSaved(epoch, result)),
                ));
            }
            TorrentSaved(epoch, result) if epoch == s.search_epoch => {
                s.searching = false;
                s.search_note = match result {
                    Ok(Some(path)) => format!("Saved {}", path.display()),
                    Ok(None) => "Save cancelled.".into(),
                    Err(reason) => reason,
                };
            }
            Client(kind) => {
                s.edit();
                for rule in s.source.rules.values_mut() {
                    rule.destination = Default::default();
                }
                s.config = Config {
                    kind,
                    host: format!("http://127.0.0.1:{}", kind.port()),
                    ..Config::default()
                };
            }
            Host(v) => {
                s.edit();
                s.config.host = v;
                s.config.password.clear();
            }
            User(v) => {
                s.edit();
                s.config.user = v;
            }
            Password(v) => {
                s.edit();
                s.config.password = v;
            }
            Magnet(v) if s.magnet != v => {
                s.reset_search();
                s.magnet = v;
            }
            SaveClient => {
                transfers::endpoint(&s.config.host)?;
                if s.source.configured() {
                    s.source.validate()?;
                }
                for rule in s.source.rules.values() {
                    rule.destination.validate(s.config.kind)?;
                }
                let encoded = serde_json::to_string(&(&s.config, &s.source))
                    .map_err(|_| "Cannot encode configuration.")?;
                trakt::vault("client")?
                    .set_password(&encoded)
                    .map_err(|_| "Unable to save connection in system credential store.")?;
                s.job_note = "Connection saved securely on this device.".into()
            }
            RestoreClient => {
                let raw = trakt::vault("client")?
                    .get_password()
                    .map_err(|_| "No saved connection found.")?;
                let settings = serde_json::from_str(&raw)
                    .or_else(|_| {
                        serde_json::from_str::<Config>(&raw)
                            .map(|cfg| (cfg, indexer::Source::default()))
                    })
                    .map_err(|_| "Saved connection is unreadable.")?;
                s.edit();
                let routes = std::mem::take(&mut s.source.routes);
                (s.config, s.source) = settings;
                s.source.routes = routes;
                s.edit_client = false;
                s.show_source = s.source.configured() && s.target.is_some();
                return Ok(self.service(Run(Command::List)));
            }
            ForgetClient => {
                s.edit();
                s.config = Config::default();
                s.source = indexer::Source {
                    routes: std::mem::take(&mut s.source.routes),
                    ..Default::default()
                };
                s.edit_client = false;
                s.term.clear();
                s.magnet.clear();
                s.target = None;
                trakt::vault("client")?
                    .delete_credential()
                    .map_err(|_| "Local fields cleared. No saved connection could be removed.")?;
            }
            Link(show, episode) => {
                s.reset_search();
                s.target = Some((show, episode));
                s.show_source = s.source.configured();
                s.term = s
                    .source
                    .query(&self.library, show, episode)
                    .unwrap_or_default();
                s.magnet.clear();
                return Ok(self.update(Msg::Go(Page::Transfers)));
            }
            Unlink => s.leave_transfers(),
            File if !s.job_pending => {
                let generation = s.generation;
                let target = s.target;
                s.job_pending = true;
                return Ok(Task::perform(
                    async { Ok(choose(true).await?.map(Input::File)) },
                    move |r| msg(Chosen(generation, target, r)),
                ));
            }
            Chosen(epoch, target, result) if epoch == s.generation => {
                s.job_pending = false;
                if target != s.target {
                    return Err("Episode changed. Choose the file again.".into());
                }
                if let Some(input) = result? {
                    return Ok(self.service(Run(Command::Add(input))));
                }
            }
            Files(id) if s.connected && !s.job_pending => {
                s.file_epoch += 1;
                s.removing = None;
                if s.files.as_ref().is_some_and(|(key, _)| *key == id) {
                    s.files = None;
                    return Ok(Task::none());
                }
                if !s.jobs.iter().any(|job| job.id == id) {
                    return Err("Transfer is no longer available.".into());
                }
                s.files = Some((id.clone(), vec![]));
                let epoch = s.file_epoch;
                let remote = s.remote.clone();
                let name = id.clone();
                return Ok(Task::perform(
                    async move {
                        let mut guard = remote.lock().await;
                        guard
                            .as_mut()
                            .ok_or("Reconnect to list files.")?
                            .files(&name)
                            .await
                    },
                    move |r| msg(Listed(epoch, id.clone(), r)),
                ));
            }
            Listed(epoch, id, files) if s.file_epoch == epoch => {
                s.files = None;
                s.files = Some((id, files?));
            }
            AskRemove(id) => s.removing = id,
            ConfirmRemove(id)
                if !s.job_pending && s.connected && s.removing.as_deref() == Some(&id) =>
            {
                s.removing = None;
                let job = s
                    .jobs
                    .iter()
                    .find(|j| j.id == id)
                    .ok_or("Transfer is no longer available.")?;
                s.pending_removal = Some((id.clone(), s.link_key(&job.hash)));
                return Ok(s.run(Command::Remove(id), None));
            }
            Poll if s.connected && !s.job_pending && !s.searching => {
                return Ok(self.service(Run(Command::List)));
            }
            Run(Command::Remove(_)) => return Err("Confirm queue removal first.".into()),
            Run(cmd) if !s.job_pending => {
                let link = if let Command::Add(input) = &cmd {
                    let hash = input.hash()?;
                    let key = s.link_key(&hash);
                    if let Some(target) = s.target
                        && self
                            .library
                            .transfers
                            .get(&key)
                            .is_some_and(|existing| *existing != target)
                    {
                        return Err("This transfer is already linked to another episode.".into());
                    }
                    s.target.map(|t| (key, t))
                } else {
                    None
                };
                if let Command::Add(Input::Magnet(value)) = &cmd
                    && value == s.magnet.trim()
                {
                    s.pending_magnet = Some(s.magnet.clone());
                }
                let cmd = match cmd {
                    Command::Add(input) => {
                        let cmd = s.add_command(
                            input,
                            s.target
                                .map(|t| t.0)
                                .or_else(|| s.finder.as_ref().and_then(|f| f.show)),
                        )?;
                        if let Some(f) = &mut s.finder {
                            f.adding = Some(s.search_epoch);
                            s.search_note = "Adding to client…".into();
                        }
                        cmd
                    }
                    other => other,
                };
                return Ok(s.run(cmd, link));
            }
            Finished(epoch, result, link) if epoch == s.generation => {
                s.job_pending = false;
                let pending_magnet = s.pending_magnet.take();
                let pending_removal = s.pending_removal.take();
                let auto_due = std::mem::take(&mut s.auto_due);
                if let Some(f) = &mut s.finder
                    && f.adding.take() == Some(s.search_epoch)
                {
                    s.search_note = match &result {
                        Ok(_) => "Added to client.".into(),
                        Err(e) => e.clone(),
                    };
                }
                let jobs = match result {
                    Ok(j) => j,
                    Err(e) => {
                        s.connected = false;
                        s.job_error = e;
                        return Ok(Task::none());
                    }
                };
                s.connected = true;
                if s.files
                    .as_ref()
                    .is_some_and(|(key, _)| !jobs.iter().any(|j| j.id == *key))
                {
                    s.files = None;
                    s.file_epoch += 1;
                }
                if s.removing
                    .as_ref()
                    .is_some_and(|key| !jobs.iter().any(|j| j.id == *key))
                {
                    s.removing = None;
                }
                s.jobs = jobs;
                if pending_magnet.as_ref() == Some(&s.magnet) {
                    s.magnet.clear();
                }
                let mut links = self.library.transfers.clone();
                if let Some((id, key)) = pending_removal {
                    if s.jobs.iter().any(|j| j.id == id) {
                        s.pending_removal = Some((id, key));
                    } else if let Some((sid, _)) = links.remove(&key)
                        && s.automatic.remove(&sid)
                    {
                        s.auto_note =
                            "Automatic downloads paused for this show after removing a transfer."
                                .into();
                    }
                }
                if let Some((hash, target)) = link
                    && self
                        .library
                        .show(target.0)
                        .is_some_and(|show| show.episodes.iter().any(|ep| ep.id == target.1))
                {
                    links.insert(hash, target);
                    if s.target == Some(target) {
                        s.target = None;
                        s.term.clear();
                        s.reset_search();
                    }
                }
                let complete: Vec<_> = s
                    .jobs
                    .iter()
                    .filter(|j| j.complete)
                    .filter_map(|j| {
                        let key = s.link_key(&j.hash);
                        links.remove(&key)
                    })
                    .collect();
                s.job_note = format!("Updated {}", Local::now().format("%H:%M:%S"));
                let count = complete.len();
                let mut notice = Task::none();
                if (!complete.is_empty() || links != self.library.transfers)
                    && self.commit(|library| {
                        library.transfers = links;
                        for (sid, eid) in complete {
                            if let Some(ep) = library
                                .shows
                                .iter_mut()
                                .find(|show| show.id == sid)
                                .and_then(|show| show.episodes.iter_mut().find(|ep| ep.id == eid))
                            {
                                ep.marks.downloaded = true
                            }
                        }
                    })
                {
                    notice = self.transfer_notice(count);
                }
                return Ok(if auto_due {
                    Task::batch([notice, self.service(Auto)])
                } else {
                    notice
                });
            }
            _ => {}
        }
        Ok(Task::none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::StreamExt;
    use iced_test::runtime::{Action, task::into_stream};
    use serde_json::json;
    use wiremock::{
        Mock, MockServer, Request, ResponseTemplate,
        matchers::{method, path, query_param},
    };

    fn fixture() -> (tempfile::TempDir, App) {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().into()));
        app.library.merge(Show {
            id: 2,
            name: "Bay".into(),
            episodes: vec![tv_time_core::Episode {
                id: 33,
                title: "Winter".into(),
                season: 1,
                number: Some(2),
                airs: Some(Utc::now() - chrono::TimeDelta::hours(3)),
                special: false,
                marks: Default::default(),
            }],
        });
        (dir, app)
    }

    // Drive the same Iced tasks that run in the desktop event loop.
    async fn drive(app: &mut App, event: Event) {
        let mut tasks = vec![app.service(event)];
        while let Some(task) = tasks.pop() {
            if let Some(mut stream) = into_stream(task) {
                while let Some(action) = stream.next().await {
                    if let Action::Output(message) = action {
                        tasks.push(app.update(message));
                    }
                }
            }
        }
        assert!(app.error.is_none());
        assert!(app.services.job_error.is_empty());
    }

    #[tokio::test]
    async fn automatic_match_add_and_completion_through_the_desktop_event_loop() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (dir, mut app) = fixture();
        let server = MockServer::start().await;
        let state = Arc::new(AtomicUsize::new(0));
        let hash = "3".repeat(40);
        let magnet = format!("magnet:?xt=urn:btih:{hash}");
        let body = format!(
            r#"<rss><channel>
            <item><title>Bay S01E02</title><link>{magnet}</link></item>
        </channel></rss>"#
        );
        Mock::given(method("GET"))
            .and(path("/feed"))
            .and(query_param("q", "Bay S01E02"))
            .respond_with(ResponseTemplate::new(200).set_body_string(body))
            .expect(1)
            .mount(&server)
            .await;
        let added = state.clone();
        Mock::given(method("POST"))
            .and(path("/api/v2/torrents/add"))
            .respond_with(move |r: &Request| {
                assert!(String::from_utf8_lossy(&r.body).contains(&magnet));
                added.store(1, Ordering::SeqCst);
                ResponseTemplate::new(200).set_body_string("Ok.")
            })
            .expect(1)
            .mount(&server)
            .await;
        let jobs = state.clone();
        Mock::given(method("GET"))
            .and(path("/api/v2/torrents/info"))
            .respond_with(move |_: &Request| {
                let status = jobs.load(Ordering::SeqCst);
                let response = if status == 0 {
                    json!([])
                } else {
                    json!([{"hash":hash,"name":"Bay", "progress":status as f64 / 2.}])
                };
                ResponseTemplate::new(200).set_body_json(response)
            })
            .mount(&server)
            .await;

        drive(&mut app, Event::Client(Kind::Qbit)).await;
        drive(&mut app, Event::Host(server.uri())).await;
        drive(
            &mut app,
            Event::SourceEdit("url", format!("{}/feed", server.uri())),
        )
        .await;
        drive(&mut app, Event::Run(Command::List)).await;
        drive(&mut app, Event::Auto).await;
        assert!(app.library.transfers.is_empty());
        drive(&mut app, Event::Allow(2, true)).await;
        drive(&mut app, Event::Auto).await;
        assert_eq!(app.library.transfers.values().next(), Some(&(2, 33)));
        assert!(!app.library.shows[0].episodes[0].marks.downloaded);
        state.store(2, Ordering::SeqCst);
        drive(&mut app, Event::Poll).await;
        drive(&mut app, Event::Auto).await;
        assert!(app.library.transfers.is_empty());
        drop(app);
        let (_, library) = Store::at(dir.path().into()).unwrap();
        assert!(library.shows[0].episodes[0].marks.downloaded);
        assert!(library.shows[0].episodes[0].marks.watched_at.is_none());
    }

    #[test]
    fn private_routes_never_fall_back_to_a_browser_or_reuse_an_old_key() {
        let (_dir, mut app) = fixture();
        let engine = sources::Engine::Uindex;
        let _ = app.service(Event::Engine(engine));
        let _ = app.service(Event::SourceEdit(
            "route_url",
            "https://one.invalid/api".into(),
        ));
        let _ = app.service(Event::SourceEdit("route_key", "secret".into()));
        let stored = serde_json::to_vec(&app.services.source).unwrap();
        let source: indexer::Source = serde_json::from_slice(&stored).unwrap();
        assert!(
            source.routes.is_empty(),
            "client config must not duplicate feed credentials"
        );
        assert_eq!(app.services.source.route(engine).unwrap().key, "secret");
        assert!(source.route(sources::Engine::Idope).is_none());
        let _ = app.service(Event::SourceEdit(
            "route_url",
            "https://two.invalid/api".into(),
        ));
        let s = &mut app.services;
        assert!(s.source.route(engine).unwrap().key.is_empty());
        s.term = "private query".into();
        s.failed_search = true;
        s.show_source = true;
        assert!(s.browser_search().is_none());
        let _ = app.service(Event::SourceEdit("route_url", String::new()));
        assert!(app.services.source.routes.is_empty());
    }

    #[test]
    fn polling_cannot_starve_the_automatic_queue() {
        let (_dir, mut app) = fixture();
        app.services.connected = true;
        app.services.source.url = "https://example.org/feed".into();
        let _ = app.service(Event::Allow(2, true));
        let _ = app.service(Event::Poll);
        let _ = app.service(Event::Auto);
        assert!(app.services.auto_due);
        assert!(!app.services.searching);
        let _ = app.service(Event::Finished(app.services.generation, Ok(vec![]), None));
        assert!(!app.services.auto_due);
        assert!(app.services.searching);
    }

    #[test]
    fn changing_settings_or_episode_discards_stale_actions() {
        let (_dir, mut app) = fixture();
        app.services.connected = true;
        app.services.source.url = "https://example.org/feed".into();
        let _ = app.service(Event::Allow(2, true));
        let _ = app.service(Event::Auto);
        let epoch = app.services.search_epoch;
        assert!(app.services.searching);
        let _ = app.service(Event::SourceEdit("exclude", "sample".into()));
        let _ = app.service(Event::Matches(
            epoch,
            Some((2, 33)),
            Ok(vec![indexer::Candidate::default()]),
        ));
        assert!(!app.services.job_pending && !app.services.searching);
        assert!(app.services.automatic.is_empty());
        let _ = app.service(Event::Link(2, 33));
        assert_eq!(app.services.term, "Bay S01E02");
        let _ = app.service(Event::File);
        let _ = app.service(Event::Unlink);
        let _ = app.service(Event::Chosen(
            app.services.generation,
            Some((2, 33)),
            Ok(Some(Input::File(vec![]))),
        ));
        assert!(!app.services.job_pending);
        assert!(
            app.error
                .as_ref()
                .is_some_and(|e| e.contains("Episode changed"))
        );
        let epoch = app.services.generation;
        let _ = app.service(Event::Host("https://example.org".into()));
        let _ = app.service(Event::Finished(
            epoch,
            Ok(vec![]),
            Some(("hash".into(), (2, 33))),
        ));
        assert!(!app.services.connected);
        assert!(app.library.transfers.is_empty());
    }
    #[test]
    fn removal_waits_for_client_before_unlinking_and_pauses_automation() {
        let (_dir, mut app) = fixture();
        let hash = "f".repeat(40);
        let key = app.services.link_key(&hash);
        app.library.transfers.insert(key.clone(), (2, 33));
        app.services.automatic.insert(2);
        app.services.connected = true;
        let jobs = vec![Job {
            id: "1".into(),
            hash,
            name: "A test".into(),
            progress: 0.1,
            complete: false,
            paused: true,
        }];
        app.services.jobs = jobs.clone();
        let _ = app.service(Event::ConfirmRemove("1".into()));
        assert!(!app.services.job_pending);
        let _ = app.service(Event::AskRemove(Some("1".into())));
        let _ = app.service(Event::ConfirmRemove("1".into()));
        assert!(app.services.job_pending);
        let _ = app.service(Event::Finished(0, Ok(jobs), None));
        assert!(app.library.transfers.contains_key(&key));
        let _ = app.service(Event::Finished(0, Ok(vec![]), None));
        assert!(!app.library.transfers.contains_key(&key));
        assert!(app.services.automatic.is_empty());
        assert!(!app.library.show(2).unwrap().episodes[0].marks.downloaded);
    }

    #[test]
    fn changing_source_deactivates_automation_and_cancels_pending_selection() {
        let (_dir, mut app) = fixture();
        app.services.connected = true;
        app.services.source.url = "https://example.org/index".into();
        app.services.source.key = "test-key".into();
        let _ = app.service(Event::Allow(2, true));
        let _ = app.service(Event::Link(2, 33));
        let epoch = app.services.search_epoch;
        app.services.results.push(indexer::Candidate::default());
        let _ = app.service(Event::SelectResult(epoch, 0, Selection::Add));
        assert!(app.services.searching);
        let pending = app.services.search_epoch;
        let _ = app.service(Event::Engine(sources::Engine::Nyaa));
        assert!(
            app.services.results.is_empty()
                && !app.services.searching
                && app.services.automatic.is_empty()
        );
        let _ = app.service(Event::Resolved(
            pending,
            Selection::Add,
            Ok(Input::Magnet(format!("magnet:?xt=urn:btih:{:040x}", 1))),
        ));
        assert!(!app.services.job_pending);
        let _ = app.service(Event::Engine(sources::Engine::Torznab));
        assert_eq!(app.services.source.key, "test-key");
        assert_eq!(app.services.term, "Bay S01E02");
    }

    #[tokio::test]
    async fn torznab_file_is_saved_or_submitted_only_after_selection() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let (dir, mut app) = fixture();
        let server = MockServer::start().await;
        let name = "Bay.S01E02";
        let bytes=format!("d4:infod6:lengthi1e4:name{}:{name}12:piece lengthi16384e6:pieces20:01234567890123456789ee",name.len()).into_bytes();
        let input = Input::File(bytes.clone());
        assert!(indexer::automatic_input(&input, "Bay S01E02"));
        assert!(!indexer::automatic_input(&input, "Bay S01E03"));
        let hash = input.hash().unwrap();
        let body = r#"<rss><channel><item><title>Bay S01E02</title><enclosure type="application/x-bittorrent" url="/bay.torrent" /></item></channel></rss>"#;
        Mock::given(path("/api"))
            .and(query_param("q", "Bay S01E02"))
            .and(query_param("apikey", "test"))
            .respond_with(ResponseTemplate::new(200).set_body_string(body))
            .expect(1)
            .mount(&server)
            .await;
        let fixture_bytes = bytes.clone();
        Mock::given(path("/bay.torrent"))
            .respond_with(move |r: &Request| {
                assert!(r.url.query().is_none());
                assert!(r.headers.get("authorization").is_none());
                ResponseTemplate::new(200).set_body_bytes(fixture_bytes.clone())
            })
            .expect(2)
            .mount(&server)
            .await;
        let added = Arc::new(AtomicBool::new(false));
        let flag = added.clone();
        let uploaded = bytes.clone();
        Mock::given(method("POST"))
            .and(path("/api/v2/torrents/add"))
            .respond_with(move |r: &Request| {
                assert!(r.body.windows(uploaded.len()).any(|v| v == uploaded));
                flag.store(true, Ordering::SeqCst);
                ResponseTemplate::new(200).set_body_string("Ok.")
            })
            .expect(1)
            .mount(&server)
            .await;
        let flag = added.clone();
        Mock::given(path("/api/v2/torrents/info"))
            .respond_with(move |_: &Request| {
                ResponseTemplate::new(200).set_body_json(if flag.load(Ordering::SeqCst) {
                    json!([{"hash":hash,"name":"Bay","progress":1.}])
                } else {
                    json!([])
                })
            })
            .mount(&server)
            .await;
        drive(&mut app, Event::Client(Kind::Qbit)).await;
        drive(&mut app, Event::Host(server.uri())).await;
        drive(&mut app, Event::Run(Command::List)).await;
        drive(
            &mut app,
            Event::SourceEdit("url", format!("{}/api", server.uri())),
        )
        .await;
        drive(&mut app, Event::SourceEdit("key", "test".into())).await;
        app.services
            .begin_finder(&app.library, 2, Scope::Episode(33))
            .unwrap();
        drive(&mut app, Event::FindWith(Some(sources::Engine::Torznab))).await;
        assert!(app.services.finder.is_some());
        assert_eq!(app.services.results.len(), 1);
        assert!(
            !server
                .received_requests()
                .await
                .unwrap()
                .iter()
                .any(|r| r.url.path() == "/bay.torrent")
        );
        let Input::File(downloaded) = app
            .services
            .source
            .resolve(&app.services.results[0], true)
            .await
            .unwrap()
        else {
            panic!("Expected torrent")
        };
        let file = dir.path().join("Bay.torrent");
        save_torrent(&file, &downloaded).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        assert!(save_torrent(&file, &downloaded).is_err());
        assert!(save_torrent(&file.with_extension("txt"), &downloaded).is_err());
        assert!(!added.load(Ordering::SeqCst));
        let epoch = app.services.search_epoch;
        drive(&mut app, Event::SelectResult(epoch, 0, Selection::Add)).await;
        assert!(!added.load(Ordering::SeqCst));
        drive(&mut app, Event::ChooseListing(epoch, 0)).await;
        drive(&mut app, Event::SelectResult(epoch, 0, Selection::Add)).await;
        assert!(added.load(Ordering::SeqCst));
        assert!(app.library.shows[0].episodes[0].marks.downloaded);
    }

    #[test]
    fn independent_file_save_is_available_in_small_dark_and_light_windows() {
        use iced_test::Simulator;
        let (_dir, mut app) = fixture();
        let _ = app.update(Msg::Go(Page::Transfers));
        let _ = app.service(Event::Indexer);
        let _ = app.service(Event::Engine(sources::Engine::Nyaa));
        app.services.results.push(indexer::Candidate {
            origin: Some(sources::Engine::Nyaa),
            title: "Bay S01E02  ·  fixture".into(),
            torrent: "https://example.org/mock.torrent".into(),
            seeds: 12,
            bytes: 120_000_000,
            ..Default::default()
        });
        app.services.term = "Bay S01E02".into();
        app.window = iced::Size::new(820., 590.);
        for theme in [appearance::Appearance::Dark, appearance::Appearance::Light] {
            app.display.appearance = theme;
            let mut sim = Simulator::with_size(
                iced::Settings {
                    default_font: view::BODY,
                    fonts: vec![
                        view::GEIST.into(),
                        view::GEIST_BOLD.into(),
                        view::GEIST_SEMIBOLD.into(),
                    ],
                    ..Default::default()
                },
                app.window,
                app.view(),
            );
            if let Some(folder) = std::env::var_os("TV_TIME_SCREENSHOTS") {
                let folder = std::path::PathBuf::from(folder);
                std::fs::create_dir_all(&folder).unwrap();
                assert!(
                    sim.snapshot(&view::theme(&app))
                        .unwrap()
                        .matches_image(folder.join(format!("sources-{theme}")))
                        .unwrap()
                );
            }
            sim.click("Save .torrent").unwrap();
            assert!(sim.into_messages().any(|m|matches!(m,Msg::Service(e) if matches!(*e,Event::SelectResult(_,0,Selection::Save)))));
            assert!(!app.services.connected && !app.services.job_pending);
        }
    }

    #[test]
    fn browser_fallback_uses_only_the_current_public_search() {
        let (_dir, mut app) = fixture();
        app.page = Page::Transfers;
        app.services.source.url = "https://private.invalid/api".into();
        app.services.source.key = "private-key".into();
        let _ = app.service(Event::Indexer);
        let _ = app.service(Event::SourceEdit("term", "Bay & Harbor".into()));
        for engine in [
            sources::Engine::Torznab,
            sources::Engine::KATws,
            sources::Engine::Nyaa,
        ] {
            let _ = app.service(Event::Engine(engine));
            assert!(app.services.browser_search().is_none());
            let epoch = app.services.search_epoch;
            let _ = app.service(Event::Matches(
                epoch,
                None,
                Err("Failed https://untrusted.invalid".into()),
            ));
            let preview = app.services.browser_search();
            if engine == sources::Engine::Nyaa {
                let url = preview.unwrap();
                assert_eq!(url.scheme(), "https");
                assert_eq!(url.host_str(), Some("nyaa.si"));
                assert!(
                    url.query_pairs()
                        .any(|(k, v)| k == "q" && v == "Bay & Harbor")
                );
                assert!(!url.as_str().contains("private"));
                let _ = app.service(Event::SourceEdit("term", "Something else".into()));
                assert!(app.services.browser_search().is_none());
                // A late search callback cannot reactivate a stale fallback.
                let _ = app.service(Event::Matches(epoch, None, Err("Timed out".into())));
                assert!(app.services.browser_search().is_none());
            } else {
                assert!(preview.is_none());
            }
        }
    }

    #[test]
    fn private_feed_magnets_require_explicit_permission_per_result() {
        let (_dir, mut app) = fixture();
        app.page = Page::Transfers;
        let _ = app.service(Event::Indexer);
        app.services.results.push(indexer::Candidate {
            magnet: format!(
                "magnet:?xt=urn:btih:{:040x}&tr=https://tracker.invalid/private",
                3
            ),
            ..Default::default()
        });
        let epoch = app.services.search_epoch;
        let _ = app.service(Event::SelectResult(epoch, 0, Selection::Save));
        assert_eq!(app.services.share_hash, Some(0));
        assert!(!app.services.searching);
        let _ = app.service(Event::ConfirmHash(epoch, 0, false));
        let _ = app.service(Event::ConfirmHash(epoch, 0, true));
        assert!(!app.services.searching);
        let _ = app.service(Event::SelectResult(epoch, 0, Selection::Save));
        let _ = app.service(Event::ConfirmHash(epoch, 1, true));
        assert!(!app.services.searching);
        // Never poll the live cache in an offline test.
        drop(app.service(Event::ConfirmHash(epoch, 0, true)));
        assert!(app.services.searching && app.services.share_hash.is_none());
        let pending = app.services.search_epoch;
        let _ = app.service(Event::Engine(sources::Engine::Nyaa));
        let _ = app.service(Event::Resolved(
            pending,
            Selection::Save,
            Err("Late".into()),
        ));
        assert!(app.services.search_note.is_empty() && !app.services.searching);
        assert!(app.library.transfers.is_empty());
    }

    #[test]
    fn pasted_magnets_are_opt_in_and_a_new_input_invalidates_the_lookup() {
        let (_dir, mut app) = fixture();
        app.page = Page::Transfers;
        let link = format!(
            "magnet:?xt=urn:btih:{:040x}&dn=Bay&tr=https://private.invalid/key",
            5
        );
        for invalid in [
            "https://not-a-magnet.invalid".to_owned(),
            format!("{link}&xt=urn:btih:{:040x}", 6),
        ] {
            let _ = app.service(Event::Magnet(invalid));
            let _ = app.service(Event::SaveMagnet(app.services.search_epoch));
            assert!(!app.services.searching && app.services.search_note.contains("single magnet"));
        }
        let _ = app.service(Event::Magnet(link.clone()));
        assert!(
            !app.services.searching
                && app.services.search_note.is_empty()
                && !app.services.connected
        );
        let epoch = app.services.search_epoch;
        drop(app.service(Event::SaveMagnet(epoch)));
        let pending = app.services.search_epoch;
        assert!(app.services.searching);
        let _ = app.service(Event::Magnet(String::new()));
        let _ = app.service(Event::Resolved(
            pending,
            Selection::Save,
            Err("Old lookup".into()),
        ));
        assert!(!app.services.searching && app.services.search_note.is_empty());
        let _ = app.service(Event::Magnet(link));
        drop(app.service(Event::SaveMagnet(app.services.search_epoch)));
        let _ = app.service(Event::Resolved(
            app.services.search_epoch,
            Selection::Save,
            Err("No cached file".into()),
        ));
        assert_eq!(app.services.search_note, "No cached file");
        assert!(!app.services.searching && !app.services.job_pending);
    }

    #[tokio::test]
    async fn save_dialog_cancellation_and_a_late_choice_do_not_write_files() {
        let (dir, mut app) = fixture();
        app.page = Page::Transfers;
        let bytes =
            b"d4:infod6:lengthi1e4:name1:x12:piece lengthi16384e6:pieces20:01234567890123456789ee"
                .to_vec();
        let hash = Input::File(bytes.clone()).hash().unwrap();
        let dest = dir.path().join("test.torrent");
        let choice = |epoch| {
            Event::DestinationChosen(
                epoch,
                Ok(Some(TorrentDestination {
                    path: dest.clone(),
                    bytes: bytes.clone(),
                })),
            )
        };
        let _ = app.service(Event::Magnet(format!("magnet:?xt=urn:btih:{hash}")));
        let epoch = app.services.search_epoch;
        drop(app.service(Event::SaveMagnet(epoch)));
        let cancelled = app.services.search_epoch;
        drive(&mut app, Event::DestinationChosen(cancelled, Ok(None))).await;
        assert!(!app.services.searching && !dest.exists());
        drop(app.service(Event::SaveMagnet(cancelled)));
        let stale = app.services.search_epoch;
        let _ = app.service(Event::Magnet(format!(
            "magnet:?xt=urn:btih:{hash}&dn=Other"
        )));
        drive(&mut app, choice(stale)).await;
        assert!(!dest.exists());
        drop(app.service(Event::SaveMagnet(app.services.search_epoch)));
        let fresh = app.services.search_epoch;
        drive(&mut app, choice(fresh)).await;
        assert_eq!(std::fs::read(dest).unwrap(), bytes);
        assert!(!app.services.searching && app.library.transfers.is_empty());
    }
}
