//! Lifecycle of the embedded engine. The UI keeps lightweight snapshots only.
use crate::{App, Msg, Page, Store, download_choice as choice};
use iced::{Subscription, Task};
use std::{net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};
use tv_time_engine::{Meta, Options, Result, State, queue::Queue};

pub fn msg(event: Event) -> Msg {
    Msg::Download(Box::new(event))
}
#[derive(Debug, Clone)]
pub enum Event {
    Popover,
    ClearDone,
    Stream(i64),
    Serving(u64, Result<crate::stream::Server>),
    StopStream,
    Start(u64, Option<usize>),
    OpenFile(u64),
    Opened(u64, Result<Option<Arc<Selection>>>),
    Ready(u64, bool, Result<Arc<Selection>>),
    Tick,
    Pause(i64),
    Resume(i64),
    Remove(i64),
    Priority(i64),
    Verify(i64),
    Play(i64),
    Reveal(i64),
    Toggle(usize),
    Confirm,
    Cancel,
    Seed(bool),
    Down(String),
    Up(String),
    Apply,
    Folder,
    Options,
    Picked(PathBuf),
}
pub struct Item {
    pub id: i64,
    pub title: String,
    pub done: u64,
    pub total: u64,
    pub speed: u64,
    pub uploaded: u64,
    pub state: State,
    pub playable: bool,
}
#[derive(Clone)]
pub struct Selection {
    pub title: String,
    pub files: Vec<(String, u64, bool)>,
    meta: Meta,
    peers: Vec<SocketAddr>,
    tag: String,
    indices: Vec<usize>,
    alternatives: Vec<choice::Candidate>,
}
impl std::fmt::Debug for Selection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("File selection")
    }
}
pub struct Downloads {
    pub popover: bool,
    pub stream: Option<crate::stream::Server>,
    stream_token: u64,
    buffer: Option<iced::task::Handle>,
    // Outstanding search links are sensitive. Keep them only until the
    // first verified bytes, a user intervention, or the end of this session.
    alternatives: std::collections::HashMap<i64, Vec<choice::Candidate>>,
    pub starting: Option<i64>,
    queue: Option<Queue>,
    pub jobs: Vec<Item>,
    pub error: Option<String>,
    pub busy: bool,
    pub manual: Option<Selection>,
    pub seed: bool,
    pub down: String,
    pub up: String,
    pub folder: PathBuf,
    pub options: bool,
    epoch: u64,
    cancel: Option<iced::task::Handle>,
}
// Only automatic, zero-byte failures of peer discovery or transport qualify.
// Storage and integrity errors must stay visible for review.
fn unreachable_peer(reason: &str) -> bool {
    [
        "No peers available.",
        "Peer connection ",
        "uTP connection ",
        "Peer handshake ",
        "Peer stalled",
        "Peer write ",
        "Could not read peer message",
        "Incomplete peer message",
        "Peer stopped sending this piece",
        "Peer lacks this piece",
    ]
    .iter()
    .any(|prefix| reason.starts_with(prefix))
}
fn complete(state: &State) -> bool {
    matches!(state, State::Completed | State::Seeding)
}
fn playback(job: &tv_time_engine::Job) -> Option<PathBuf> {
    primary(job).map(|i| job.root.join(&job.meta.files[i].path))
}
fn primary(job: &tv_time_engine::Job) -> Option<usize> {
    job.meta
        .files
        .iter()
        .enumerate()
        .filter(|(i, f)| {
            (job.selected.is_empty() || job.selected.contains(i)) && choice::video(&f.path)
        })
        .max_by_key(|(_, f)| f.length)
        .map(|(i, _)| i)
}
impl Downloads {
    fn prepare_task(&mut self, list: Vec<choice::Candidate>, manual: bool) -> Task<Msg> {
        self.manual = None;
        self.busy = true;
        self.options = false;
        self.epoch += 1;
        let ticket = self.epoch;
        let (task, handle) = Task::perform(prepare(list, manual), move |ready| {
            msg(Event::Ready(ticket, manual, ready))
        })
        .abortable();
        self.cancel = Some(handle);

        task
    }

    fn stop_stream(&mut self) {
        self.stream_token = self.stream_token.wrapping_add(1);
        if let Some(task) = self.buffer.take() {
            task.abort();
        }
        self.stream = None;
        self.starting = None;
    }
    pub fn streaming(&self, id: i64) -> bool {
        self.stream.as_ref().is_some_and(|s| s.id == id) || self.starting == Some(id)
    }
    pub fn new(store: Option<&Store>) -> Self {
        let mut error = None;
        let queue = store.and_then(|s| {
            Queue::open(&s.dir.join("downloads.sqlite"))
                .map_err(|e| error = Some(e))
                .ok()
        });
        let opts = queue.as_ref().map(Queue::options).unwrap_or_default();
        let folder = store
            .and_then(|s| std::fs::read(s.dir.join("download-folder.json")).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_else(|| {
                directories::UserDirs::new()
                    .and_then(|u| u.download_dir().map(|p| p.join("TV Time")))
                    .unwrap_or_else(|| store.map(|s| s.dir.join("Downloads")).unwrap_or_default())
            });
        let mut d = Self {
            popover: false,
            stream: None,
            stream_token: 0,
            buffer: None,
            alternatives: Default::default(),
            starting: None,
            queue,
            jobs: vec![],
            error,
            busy: false,
            manual: None,
            seed: opts.seed,
            down: (opts.download_bps / 1024).to_string(),
            up: (opts.upload_bps / 1024).to_string(),
            folder,
            options: false,
            epoch: 0,
            cancel: None,
        };
        d.snapshot();
        d
    }
    pub fn subscription(&self) -> Subscription<Msg> {
        if self.stream.is_some()
            || self.jobs.iter().any(|j| {
                matches!(
                    j.state,
                    State::Checking | State::Downloading | State::Seeding | State::Queued
                )
            })
        {
            iced::time::every(Duration::from_millis(500)).map(|_| msg(Event::Tick))
        } else {
            Subscription::none()
        }
    }
    fn snapshot(&mut self) {
        if let Some(q) = &self.queue {
            self.jobs = q
                .jobs()
                .into_iter()
                .map(|(j, p)| Item {
                    id: j.id,
                    title: j.title.clone(),
                    done: p.done,
                    total: j.total,
                    speed: p.speed,
                    uploaded: p.uploaded,
                    state: j.state.clone(),
                    playable: complete(&j.state) && playback(j).is_some(),
                })
                .collect();
        }
    }
    fn command(&mut self, e: Event) -> Result<()> {
        let q = self
            .queue
            .as_mut()
            .ok_or("Download database unavailable.")?;
        match e {
            Event::ClearDone => {
                for item in &self.jobs {
                    if item.state == State::Completed {
                        q.remove(item.id)?
                    }
                }
            }
            Event::Pause(id) => q.pause(id)?,
            Event::Resume(id) => q.resume(id)?,
            Event::Priority(id) => q.prioritize(id)?,
            Event::Verify(id) => q.reverify(id)?,
            Event::Remove(id) => q.remove(id)?,
            Event::Apply => {
                let rate = |v: &str| {
                    v.trim()
                        .parse::<u64>()
                        .ok()
                        .and_then(|x| x.checked_mul(1024))
                        .ok_or("Enter a valid rate.")
                };
                q.configure(Options {
                    download_bps: rate(&self.down)?,
                    upload_bps: rate(&self.up)?,
                    seed: self.seed,
                })?;
                self.options = false;
            }
            Event::Play(id) | Event::Reveal(id) => {
                let (j, _) = q
                    .jobs()
                    .into_iter()
                    .find(|(j, _)| j.id == id)
                    .ok_or("Download no longer available.")?;
                let path = if matches!(e, Event::Play(_)) && complete(&j.state) {
                    playback(j).ok_or("No playable file.")?
                } else {
                    j.root.clone()
                };
                let real = path
                    .canonicalize()
                    .map_err(|_| "File not found. Verify the download.")?;
                if !real.starts_with(j.root.canonicalize().map_err(|_| "Folder not found.")?)
                    || real.is_file()
                        && !choice::video(std::path::Path::new(
                            real.file_name().unwrap_or_default(),
                        ))
                {
                    return Err("Cannot open this path.".into());
                }
                open::that_detached(real).map_err(|_| "Could not open the system application.")?;
            }
            Event::Confirm => {
                let s = self.manual.take().ok_or("Select a result.")?;
                let selected: Vec<_> = s
                    .files
                    .iter()
                    .zip(&s.indices)
                    .filter_map(|(file, i)| file.2.then_some(*i))
                    .collect();
                if selected.is_empty() {
                    self.manual = Some(s);
                    return Err("Select a file.".into());
                }
                let id = q.add(
                    s.title,
                    self.folder.clone(),
                    s.meta,
                    s.peers,
                    selected,
                    s.tag,
                )?;
                if !s.alternatives.is_empty() {
                    self.alternatives.insert(id, s.alternatives);
                }
            }
            _ => {}
        }
        self.snapshot();
        Ok(())
    }
}
impl Selection {
    fn new(
        title: String,
        meta: Meta,
        peers: Vec<SocketAddr>,
        tag: String,
        selected: Vec<usize>,
    ) -> Result<Self> {
        let mut indices = Vec::new();
        let mut files = Vec::new();
        for (index, file) in meta.files.iter().enumerate() {
            if file.length > 0 && choice::video(&file.path) {
                indices.push(index);
                files.push((
                    file.path.display().to_string(),
                    file.length,
                    selected.binary_search(&index).is_ok(),
                ));
            }
        }
        if indices.is_empty() {
            return Err("This source has no supported video files.".into());
        }
        Ok(Self {
            title,
            files,
            meta,
            peers,
            tag,
            indices,
            alternatives: vec![],
        })
    }

    // Parse locally. Tracker and peer discovery start only after confirmation.
    pub(crate) fn imported(bytes: &[u8], plan: &choice::Plan) -> Result<Self> {
        let meta = tv_time_engine::meta::parse(bytes)?;
        let selected = plan.select(&meta);
        Self::new(meta.name.clone(), meta, vec![], plan.tag()?, selected)
    }
}

async fn prepare(list: Vec<choice::Candidate>, manual: bool) -> Result<Arc<Selection>> {
    let mut error = "No matching video. Choose files manually.".to_string();
    let mut choices = list.into_iter().take(4);
    while let Some(c) = choices.next() {
        let lookup = async { tv_time_engine::resolve(c.source().await?).await };
        let (meta, peers) = match tokio::time::timeout(Duration::from_secs(28), lookup).await {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => {
                error = e;
                continue;
            }
            Err(_) => {
                error = "Metadata timed out. Try another source.".into();
                continue;
            }
        };
        let selected = c.select(&meta);
        if selected.is_empty() && !manual {
            continue;
        }
        match Selection::new(c.title, meta, peers, c.tag, selected) {
            Err(reason) => error = reason,
            Ok(mut selection) => {
                if !manual {
                    selection.alternatives = choices.collect();
                }
                return Ok(Arc::new(selection));
            }
        }
    }
    Err(error)
}
impl App {
    pub fn download_event(&mut self, e: Event) -> Task<Msg> {
        use Event::*;
        if !matches!(e, Tick) {
            self.downloads.error = None;
        }
        if let Pause(id) | Verify(id) | Remove(id) | Resume(id) = &e {
            self.downloads.alternatives.remove(id);
        }
        if let Pause(id) | Verify(id) | Remove(id) = &e
            && (self.downloads.starting == Some(*id)
                || self
                    .downloads
                    .stream
                    .as_ref()
                    .is_some_and(|server| server.id == *id))
        {
            self.downloads.stop_stream()
        }
        match e {
            Popover => {
                self.downloads.popover = !self.downloads.popover;
                self.browse.menu = false;
            }
            StopStream => self.downloads.stop_stream(),
            Stream(id) => {
                let d = &mut self.downloads;
                let Some(q) = d.queue.as_ref() else {
                    return Task::none();
                };
                let Some((j, _)) = q
                    .jobs()
                    .into_iter()
                    .find(|(j, _)| j.id == id && matches!(j.state, State::Downloading))
                else {
                    return Task::none();
                };
                let Some(index) = primary(j) else {
                    d.error = Some("No playable file.".into());
                    return Task::none();
                };
                let job = j.clone();
                d.stop_stream();
                let token = d.stream_token;
                d.starting = Some(id);
                let (task, handle) = Task::perform(crate::stream::buffered(job, index), move |r| {
                    msg(Serving(token, r))
                })
                .abortable();
                d.buffer = Some(handle);
                return task;
            }
            Serving(token, result) => {
                let d = &mut self.downloads;
                if token == d.stream_token && d.starting.take().is_some() {
                    d.buffer = None;
                    match result.and_then(crate::stream::Server::launch) {
                        Ok(server) => d.stream = Some(server),
                        Err(e) => d.error = Some(e),
                    }
                }
            }
            OpenFile(epoch) => {
                let s = &self.services;
                if s.search_epoch != epoch
                    || s.finder.is_none()
                    || s.searching
                    || s.job_pending
                    || self.downloads.busy
                {
                    return Task::none();
                }
                let plan = match choice::Plan::from_search(self, &s.source) {
                    Ok(plan) => plan,
                    Err(reason) => {
                        self.services.search_note = reason;
                        return Task::none();
                    }
                };
                return Task::perform(
                    async move {
                        let Some(raw) = crate::integrations::choose(true).await? else {
                            return Ok(None);
                        };
                        tokio::task::spawn_blocking(move || {
                            Selection::imported(&raw, &plan).map(|v| Some(Arc::new(v)))
                        })
                        .await
                        .map_err(|_| "Could not read the torrent file.")?
                    },
                    move |result| msg(Opened(epoch, result)),
                );
            }
            Opened(epoch, result) => {
                if self.services.search_epoch != epoch
                    || self.services.finder.is_none()
                    || self.downloads.busy
                    || self.services.job_pending
                {
                    return Task::none();
                }
                match result {
                    Ok(Some(selection)) => {
                        self.downloads.manual = Some(Arc::unwrap_or_clone(selection));
                        self.downloads.options = false;
                        let close = self.service(crate::integrations::Event::CloseFinder);
                        return Task::batch([close, self.update(Msg::Go(Page::Downloads))]);
                    }
                    Err(e) => self.services.search_note = e,
                    Ok(None) => {}
                }
            }
            Start(epoch, manual) => {
                if self.services.search_epoch != epoch
                    || self.downloads.busy
                    || self.services.job_pending
                {
                    return Task::none();
                }
                let list = match choice::candidates(self, manual) {
                    Ok(l) => l,
                    Err(e) => {
                        self.services.search_note = e;
                        return Task::none();
                    }
                };
                let close = self.service(crate::integrations::Event::CloseFinder);
                let navigate = self.update(Msg::Go(Page::Downloads));
                let d = &mut self.downloads;
                let task = d.prepare_task(list, manual.is_some());
                return Task::batch([close, navigate, task]);
            }
            Ready(ticket, manual, result)
                if ticket == self.downloads.epoch && self.downloads.busy =>
            {
                self.downloads.busy = false;
                self.downloads.cancel = None;
                match result {
                    Ok(selection) => {
                        self.downloads.manual = Some(Arc::unwrap_or_clone(selection));
                        if !manual {
                            return self.download_event(Confirm);
                        }
                    }
                    Err(e) => self.downloads.error = Some(e),
                }
            }
            Ready(..) => {}
            Cancel => {
                if let Some(handle) = self.downloads.cancel.take() {
                    handle.abort()
                }
                self.downloads.busy = false;
                self.downloads.manual = None;
                self.downloads.epoch += 1;
            }
            Options => {
                self.downloads.options = !self.downloads.options;
                return iced::widget::operation::snap_to(
                    "native-downloads",
                    iced::widget::scrollable::RelativeOffset::START,
                );
            }
            Down(s) => self.downloads.down = s,
            Up(s) => self.downloads.up = s,
            Seed(b) => self.downloads.seed = b,
            Toggle(i) => {
                if let Some(f) = self
                    .downloads
                    .manual
                    .as_mut()
                    .and_then(|s| s.files.get_mut(i))
                {
                    f.2 = !f.2
                }
            }
            Folder => {
                return Task::perform(
                    async { rfd::AsyncFileDialog::new().pick_folder().await },
                    |v| {
                        v.map(|f| msg(Picked(f.path().to_owned())))
                            .unwrap_or(Msg::Redraw)
                    },
                );
            }
            Picked(folder) => {
                if let Some(store) = &self.store
                    && let Ok(bytes) = serde_json::to_vec(&folder)
                    && std::fs::write(store.dir.join("download-folder.json"), bytes).is_ok()
                {
                    self.downloads.folder = folder
                } else {
                    self.downloads.error = Some("Could not save destination.".into())
                }
            }
            Tick => {
                let d = &mut self.downloads;
                if let Some(ok) = d
                    .stream
                    .as_ref()
                    .and_then(crate::stream::Server::player_result)
                {
                    d.stop_stream();
                    if !ok {
                        d.error = Some(
                            "The player exited unexpectedly. Try again or play the completed file."
                                .into(),
                        );
                    }
                }
                let Some(q) = &mut d.queue else {
                    return Task::none();
                };
                if let Err(e) = q.tick() {
                    d.error = Some(e);
                    return Task::none();
                }
                let mut pairs = std::collections::HashSet::new();
                let mut count = 0;
                for (j, _) in q.jobs() {
                    if complete(&j.state)
                        && d.jobs
                            .iter()
                            .any(|old| old.id == j.id && !complete(&old.state))
                    {
                        pairs.extend(choice::episode_tags(
                            &j.tag,
                            &j.meta,
                            &j.selected,
                            &self.library,
                        ));
                        count += 1;
                    }
                }
                d.snapshot();
                if d.jobs
                    .iter()
                    .any(|j| d.streaming(j.id) && matches!(j.state, State::Failed(_)))
                {
                    d.stop_stream();
                }
                let mut retry = None;
                for job in &d.jobs {
                    if job.done > 0 || complete(&job.state) {
                        d.alternatives.remove(&job.id);
                    } else if let State::Failed(reason) = &job.state {
                        let Some(other) = d.alternatives.remove(&job.id) else {
                            continue;
                        };
                        if !d.busy
                            && d.manual.is_none()
                            && retry.is_none()
                            && unreachable_peer(reason)
                        {
                            retry = Some((job.id, other));
                        }
                    }
                }
                let mut retry_task = Task::none();
                if let Some((id, other)) = retry {
                    if let Err(error) = d.command(Remove(id)) {
                        d.error = Some(error);
                    } else {
                        retry_task = d.prepare_task(other, false);
                    }
                }
                if !pairs.is_empty() {
                    self.commit(|lib| {
                        for show in &mut lib.shows {
                            for ep in &mut show.episodes {
                                if pairs.contains(&(show.id, ep.id)) {
                                    ep.marks.downloaded = true
                                }
                            }
                        }
                    });
                }
                if count > 0 {
                    return Task::batch([retry_task, self.download_notice(count)]);
                }
                return retry_task;
            }
            event => {
                if matches!(event, ClearDone)
                    && self
                        .downloads
                        .jobs
                        .iter()
                        .any(|j| self.downloads.streaming(j.id) && j.state == State::Completed)
                {
                    self.downloads.stop_stream();
                }
                if let Err(e) = self.downloads.command(event) {
                    self.downloads.error = Some(e)
                }
            }
        }
        Task::none()
    }
}
