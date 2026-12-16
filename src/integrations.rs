use super::*;
use crate::{
    migration::Review,
    trakt::{Api, Device, Outcome, Session},
    transfers::{Command, Config, Input, Job, Kind, Remote},
};
use std::{path::PathBuf, sync::Arc};

#[derive(Default)]
pub struct Services {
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
    pub target: Option<(u64, u64)>,
    pub magnet: String,
    pub job_pending: bool,
    pub job_note: String,
    pub job_error: String,
    pub generation: u64,
    pub last_sync: Option<String>,
    pub source: indexer::Source,
    pub term: String,
    pub searching: bool,
    pub results: Vec<indexer::Candidate>,
    pub search_note: String,
    pub search_epoch: u64,
    pub show_source: bool,
    pub automatic: std::collections::HashSet<u64>,
    pub attempted: std::collections::HashMap<(u64, u64), chrono::DateTime<Utc>>,
    pub edit_client: bool,
    pub filters: bool,
    pub auto_note: String,
    pub auto_due: bool,
    pub pending_magnet: Option<String>,
    pub remote: Arc<tokio::sync::Mutex<Option<Remote>>>,
}

#[derive(Clone)]
pub enum Event {
    ClientId(String),
    Indexer,
    EditClient,
    Filters,
    SourceEdit(&'static str, String),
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
async fn choose(torrent: bool) -> Outcome<Option<Vec<u8>>> {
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
impl Services {
    fn api(&self) -> Outcome<Api> {
        Api::new(&self.client_id, self.token.clone())
    }
    fn reset_search(&mut self) {
        self.searching = false;
        self.search_epoch += 1;
        self.results.clear();
        self.search_note.clear();
    }
    pub fn leave_transfers(&mut self) {
        if self.target.take().is_some() {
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
        self.job_note.clear();
        self.job_error.clear();
        self.job_pending = false;
        self.pending_magnet = None;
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
                self.error = Some(e);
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
            Sync | Import if s.busy.is_none() => {
                let sync = matches!(event, Sync);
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
                            let review = migration::preview(&api, library).await;
                            Ok(Some((review, api.session)))
                        } else if let Some(data) = choose(false).await? {
                            Ok(Some((migration::import(&api, library, &data).await, None)))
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
                self.services.clear_auto();
                self.services.leave_transfers();
                self.services.reset_search();
                self.day = None;
                self.cancel();
                self.services.status =
                    "Library saved. A copy of the previous library is in Recovery.".into();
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
                                "Airlume-{}.json",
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
            Indexer => s.show_source = !s.show_source,
            EditClient => s.edit_client = !s.edit_client,
            Filters => s.filters = !s.filters,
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
            Allow(id, true) if s.connected && !s.source.url.is_empty() => {
                s.source.validate()?;
                if self.library.show(id).is_none() {
                    return Err("Select a show in your library.".into());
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
                    if s.automatic.is_empty()
                        || !s.connected
                        || s.target.is_some()
                        || s.show_source && self.page == Page::Transfers
                        || s.preview.is_some()
                        || s.busy.is_some()
                    {
                        return Ok(Task::none());
                    }
                    let now = Utc::now();
                    s.attempted
                        .retain(|_, time| *time > now - chrono::TimeDelta::minutes(15));
                    let Some(target) =
                        indexer::due(&self.library, &s.automatic, now, s.source.delay)
                            .into_iter()
                            .find(|t| !s.attempted.contains_key(t))
                    else {
                        return Ok(Task::none());
                    };
                    auto = Some(target);
                    s.attempted.insert(target, now);
                    indexer::query(&self.library, target.0, target.1)
                        .ok_or("Episode number unavailable.")?
                } else {
                    s.term.clone()
                };
                if auto.is_none() {
                    s.reset_search();
                } else {
                    s.search_epoch += 1;
                }
                s.searching = true;
                let epoch = s.search_epoch;
                let source = s.source.clone();
                return Ok(Task::perform(
                    async move { source.search(&query).await },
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
                        || !indexer::due(&self.library, &s.automatic, Utc::now(), s.source.delay)
                            .contains(&target)
                    {
                        return Ok(Task::none());
                    }
                    let Some(query) = indexer::query(&self.library, target.0, target.1) else {
                        return Ok(Task::none());
                    };
                    if let Some(hit) = hits
                        .iter()
                        .find(|h| indexer::exact_episode(&h.title, &query))
                    {
                        s.auto_note = format!("Automatic match · {}", hit.title);
                        let key = s.link_key(&Input::Magnet(hit.magnet.clone()).hash()?);
                        if self.library.transfers.contains_key(&key) {
                            return Ok(Task::none());
                        }
                        let cmd = Command::Add(Input::Magnet(hit.magnet.clone()));
                        return Ok(s.run(cmd, Some((key, target))));
                    }
                    s.auto_note = "No eligible automatic match. Retrying in 15 minutes.".into();
                } else {
                    s.search_note = match hits.len() {
                        0 => "No matching magnets. Check the filters and whether the feed includes magnet links.".into(),
                        1 => "1 matching magnet".into(),
                        n => format!("{n} matching magnets"),
                    };
                    s.results = hits;
                }
            }
            Client(kind) => {
                s.edit();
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
            Magnet(v) => s.magnet = v,
            SaveClient => {
                transfers::endpoint(&s.config.host)?;
                if !s.source.url.trim().is_empty() {
                    s.source.validate()?;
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
                (s.config, s.source) = settings;
                s.edit_client = false;
                s.show_source = !s.source.url.is_empty() && s.target.is_some();
                return Ok(self.service(Run(Command::List)));
            }
            ForgetClient => {
                s.edit();
                s.config = Config::default();
                s.source = Default::default();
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
                s.show_source = !s.source.url.is_empty();
                s.term = indexer::query(&self.library, show, episode).unwrap_or_default();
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
            Poll if s.connected && !s.job_pending && !s.searching => {
                return Ok(self.service(Run(Command::List)));
            }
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
                return Ok(s.run(cmd, link));
            }
            Finished(epoch, result, link) if epoch == s.generation => {
                s.job_pending = false;
                let pending_magnet = s.pending_magnet.take();
                let auto_due = std::mem::take(&mut s.auto_due);
                let jobs = match result {
                    Ok(j) => j,
                    Err(e) => {
                        s.connected = false;
                        s.job_error = e;
                        return Ok(Task::none());
                    }
                };
                s.connected = true;
                s.jobs = jobs;
                if pending_magnet.as_ref() == Some(&s.magnet) {
                    s.magnet.clear();
                }
                let mut links = self.library.transfers.clone();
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
                if !complete.is_empty() || links != self.library.transfers {
                    self.commit(|library| {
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
                    });
                }
                if auto_due {
                    return Ok(self.service(Auto));
                }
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
            episodes: vec![airlume_core::Episode {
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
        let mut task = app.service(event);
        while let Some(mut stream) = into_stream(task) {
            let Some(Action::Output(message)) = stream.next().await else {
                break;
            };
            task = app.update(message);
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
}
