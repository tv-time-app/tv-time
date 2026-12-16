//! Catalog refresh and supplemental details. No account token is required.
//! The refresh journal and metadata caches belong to this installation.
use crate::{
    App, Hit, Msg, Page, Show, Store, migration, provider,
    trakt::{Api, Outcome},
};
use chrono::Utc;
use iced::Task;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    io::Write,
    path::Path,
    time::Duration,
};

mod catalog;
mod episodes;
pub use catalog::{Details, Language};
pub use episodes::EpisodeText;
#[cfg(test)]
mod tests;

const INTERVAL: i64 = 12 * 3600;
const BATCH: usize = 6;

#[derive(Clone, Debug)]
pub enum Event {
    Auto(bool),
    Tick,
    RefreshAll,
    Batch(u64, u64, Vec<(u64, Outcome<Show>)>),
    Unchanged(u64, u64, HashSet<u64>),
    Details(u64),
    Episodes,
    EpisodeRows(u64, u64, u32, Outcome<BTreeMap<u32, EpisodeText>>),
    Language(Language),
    Received(u64, u64, Outcome<Details>),
    Trending,
}

pub fn msg(event: Event) -> Msg {
    Msg::Metadata(Box::new(event))
}

#[derive(Default, Serialize, Deserialize)]
struct Check {
    due: i64,
    failures: u32,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Metadata {
    pub auto: bool,
    pub language: Language,
    checks: BTreeMap<u64, Check>,
    runtimes: BTreeMap<u64, u64>,
    #[serde(skip)]
    pub refreshing: bool,
    #[serde(skip)]
    pub status: String,
    #[serde(skip)]
    pub trending: bool,
    #[serde(skip)]
    pub loading: bool,
    #[serde(skip)]
    pub detail_status: String,
    #[serde(skip)]
    pub episode_status: String,
    #[serde(skip)]
    localized: episodes::Localized,
    #[serde(skip)]
    detail: Option<(u64, Details)>,
    #[serde(skip)]
    detail_generation: u64,
    #[serde(skip)]
    generation: u64,
    #[serde(skip)]
    queue: VecDeque<u64>,
    #[serde(skip)]
    total: usize,
    #[serde(skip)]
    failures: usize,
    #[serde(skip)]
    reason: Option<String>,
}

fn write(path: &Path, data: &impl Serialize) -> std::io::Result<()> {
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(std::io::ErrorKind::InvalidInput)?)?;
    serde_json::to_writer(&mut temp, data)?;
    temp.flush()?;
    temp.persist(path)?;
    Ok(())
}

impl Metadata {
    pub fn load(store: Option<&Store>) -> Self {
        store
            .and_then(|s| std::fs::read(s.dir.join("refresh.json")).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }
    pub fn runtime(&self, id: u64) -> Option<u64> {
        self.runtimes
            .get(&id)
            .copied()
            .filter(|n| (1..=1440).contains(n))
    }
    pub fn details(&self, id: u64) -> Option<&Details> {
        self.detail
            .as_ref()
            .filter(|(show, _)| *show == id)
            .map(|(_, detail)| detail)
    }
    fn stop(&mut self, reason: &str) {
        self.generation += 1;
        self.refreshing = false;
        self.queue.clear();
        self.status = reason.into();
    }
    fn due(&self, id: u64, now: i64) -> bool {
        self.checks
            .get(&id)
            .is_none_or(|c| c.due <= now || c.due > now + INTERVAL)
    }
    fn checked(&mut self, id: u64, error: Option<String>, now: i64) {
        let check = self.checks.entry(id).or_default();
        if let Some(reason) = error {
            self.failures += 1;
            self.reason.get_or_insert(reason);
            check.failures = check.failures.saturating_add(1);
            check.due = now
                + match check.failures {
                    1 => 300,
                    2 => 1800,
                    3 => 7200,
                    _ => INTERVAL,
                };
        } else {
            check.failures = 0;
            check.due = now + INTERVAL;
        }
    }
}

impl App {
    fn save_metadata(&mut self) {
        if let Some(s) = &self.store
            && write(&s.dir.join("refresh.json"), &self.metadata).is_err()
        {
            self.error = Some("Could not save catalog preferences.".into());
        }
    }
    fn next_refresh(&mut self) -> Task<Msg> {
        let meta = &mut self.metadata;
        if meta.queue.is_empty() {
            meta.refreshing = false;
            meta.status = if meta.failures == 0 {
                format!("{} checked. Schedules are up to date.", meta.total)
            } else {
                format!(
                    "{} checked, {} failed. {}",
                    meta.total,
                    meta.failures,
                    meta.reason.as_deref().unwrap_or_default()
                )
            };
            return Task::none();
        }
        // Saving a preview while the local library changes would obscure
        // which revision the user approved. Resume on a later timer tick.
        if self.services.busy.is_some() || self.services.preview.is_some() {
            meta.stop("Refresh paused during sync or backup.");
            return Task::none();
        }
        let api = match Api::new(&self.services.client_id, None) {
            Ok(a) => a,
            Err(e) => {
                meta.stop(&e);
                return Task::none();
            }
        };
        meta.status = format!(
            "Checking schedules… {} of {}",
            meta.total - meta.queue.len(),
            meta.total
        );
        let batch: Vec<_> = meta
            .queue
            .drain(..meta.queue.len().min(BATCH))
            .filter_map(|id| self.library.show(id).map(|show| (id, show.name.clone())))
            .collect();
        let (epoch, revision) = (meta.generation, self.services.revision);
        Task::perform(refresh(api, batch), move |v| {
            msg(Event::Batch(epoch, revision, v))
        })
    }

    fn apply_batch(
        &mut self,
        epoch: u64,
        revision: u64,
        batch: Vec<(u64, Outcome<Show>)>,
    ) -> Task<Msg> {
        if !self.metadata.refreshing || epoch != self.metadata.generation {
            return Task::none();
        }
        if revision != self.services.revision
            || self.services.busy.is_some()
            || self.services.preview.is_some()
        {
            self.metadata
                .stop("Library changed. Refresh again to continue.");
            return Task::none();
        }
        let now = Utc::now().timestamp();
        let mut changes = vec![];
        for (id, result) in batch {
            let Some(original) = self.library.show(id) else {
                continue;
            };
            match result {
                Ok(show) if !changed(original, &show) => self.metadata.checked(id, None, now),
                Ok(show) => changes.push(show),
                Err(e) => self.metadata.checked(id, Some(e), now),
            }
        }
        if !changes.is_empty() {
            let ids: Vec<_> = changes.iter().map(|s| s.id).collect();
            if !self.commit(move |l| {
                for show in changes {
                    l.merge(show)
                }
            }) {
                self.metadata
                    .stop("Saving failed. Previous schedules were kept.");
                return Task::none();
            }
            for id in ids {
                self.metadata.checked(id, None, now)
            }
        }
        self.save_metadata();
        self.next_refresh()
    }

    pub fn metadata_event(&mut self, event: Event) -> Task<Msg> {
        match event {
            Event::Auto(enabled) => {
                self.metadata.auto = enabled;
                self.save_metadata();
                if enabled {
                    return self.metadata_event(Event::Tick);
                }
                if self.metadata.refreshing {
                    self.metadata.stop("Refresh stopped.")
                }
            }
            Event::Tick | Event::RefreshAll => {
                let manual = matches!(event, Event::RefreshAll);
                if self.metadata.refreshing {
                    if manual {
                        self.metadata.stop("Refresh stopped.")
                    }
                    return Task::none();
                }
                if (!manual && !self.metadata.auto) || self.store.is_none() {
                    return Task::none();
                }
                let now = Utc::now().timestamp();
                let meta = &mut self.metadata;
                let saved: HashSet<_> = self.library.shows.iter().map(|show| show.id).collect();
                meta.checks.retain(|id, _| saved.contains(id));
                meta.runtimes.retain(|id, _| saved.contains(id));
                meta.queue = self
                    .library
                    .shows
                    .iter()
                    .map(|s| s.id)
                    .filter(|id| manual || meta.due(*id, now))
                    .collect();
                if meta.queue.is_empty() {
                    if manual {
                        meta.status = "No saved shows.".into()
                    }
                    return Task::none();
                }
                meta.total = meta.queue.len();
                meta.failures = 0;
                meta.reason = None;
                meta.generation += 1;
                meta.refreshing = true;
                // The delta feeds overlap the 12h check by at least two hours.
                // Fresh imports, long absences, retries and explicit refreshes
                // always fetch the complete series directly.
                if !manual && self.services.busy.is_none() && self.services.preview.is_none() {
                    let recent: Vec<_> = meta
                        .queue
                        .iter()
                        .copied()
                        .filter(|id| {
                            meta.checks.get(id).is_some_and(|c| {
                                c.failures == 0 && now.saturating_sub(c.due) < 10 * 3600
                            })
                        })
                        .collect();
                    if recent.len() >= BATCH
                        && let Ok(api) = Api::new(&self.services.client_id, None)
                    {
                        meta.status = "Checking for updated shows…".into();
                        let (epoch, revision) = (meta.generation, self.services.revision);
                        return Task::perform(unchanged(api, recent), move |ids| {
                            msg(Event::Unchanged(epoch, revision, ids))
                        });
                    }
                }
                return self.next_refresh();
            }
            Event::Unchanged(epoch, revision, ids)
                if self.metadata.refreshing && epoch == self.metadata.generation =>
            {
                if revision != self.services.revision {
                    self.metadata
                        .stop("Library changed. Refresh again to continue.");
                    return Task::none();
                }
                self.metadata.queue.retain(|id| !ids.contains(id));
                let now = Utc::now().timestamp();
                for id in ids {
                    self.metadata.checked(id, None, now)
                }
                self.save_metadata();
                return self.next_refresh();
            }
            Event::Batch(epoch, revision, batch) => {
                return self.apply_batch(epoch, revision, batch);
            }
            Event::Language(language) => {
                self.metadata.language = language;
                self.metadata.detail_generation += 1;
                self.metadata.detail = None;
                self.metadata.localized = Default::default();
                self.metadata.episode_status.clear();
                self.metadata.loading = false;
                self.metadata.detail_status.clear();
                self.save_metadata();
                if let Some(id) = self.selection {
                    return self.metadata_event(Event::Details(id));
                }
            }
            Event::Details(id) => {
                if self.library.show(id).is_none() {
                    return Task::none();
                }
                let Some(store) = &self.store else {
                    return Task::none();
                };
                let dir = store.dir.clone();
                let tvdb = self.library.tvdb.get(&id).copied();
                let client_id = self.services.client_id.clone();
                let meta = &mut self.metadata;
                meta.detail_generation += 1;
                let (gen_id, lang) = (meta.detail_generation, meta.language);
                meta.loading = true;
                meta.localized = Default::default();
                meta.episode_status.clear();
                meta.detail_status.clear();
                if meta.details(id).is_none() {
                    meta.detail = None;
                }
                let info = Task::perform(
                    async move {
                        let api = Api::new(&client_id, None)?;
                        catalog::details(&api, &dir, id, tvdb, lang).await
                    },
                    move |d| msg(Event::Received(gen_id, id, d)),
                );
                return Task::batch([info, self.translated_episodes()]);
            }
            Event::Episodes => return self.translated_episodes(),
            Event::EpisodeRows(epoch, id, season, result) => {
                return self.accept_episode_text(epoch, id, season, result);
            }
            Event::Received(gen_id, id, result) if gen_id == self.metadata.detail_generation => {
                self.metadata.loading = false;
                if self.selection != Some(id) {
                    return Task::none();
                }
                match result {
                    Ok(mut details) => {
                        self.metadata.detail_status = std::mem::take(&mut details.note);
                        let runtime = details.runtime;
                        self.metadata.detail = Some((id, details));
                        if let Some(n) = runtime
                            && self.metadata.runtimes.insert(id, n) != Some(n)
                        {
                            self.save_metadata()
                        }
                    }
                    Err(e) => self.metadata.detail_status = e,
                }
            }
            Event::Trending if self.services.client_id.trim().is_empty() => {
                self.results = None;
                self.query.clear();
                self.metadata.trending = false;
                return self.update(Msg::Go(Page::Discover));
            }
            Event::Trending => {
                let Some(store) = &self.store else {
                    return Task::none();
                };
                let dir = store.dir.clone();
                self.cancel();
                self.page = Page::Discover;
                self.selection = None;
                self.day = None;
                self.backlog = false;
                self.pending = true;
                self.query.clear();
                self.results = None;
                self.error = None;
                self.metadata.trending = true;
                let request = self.request;
                let client_id = self.services.client_id.clone();
                return Task::perform(
                    async move {
                        let api = Api::new(&client_id, None)?;
                        catalog::trending(&api, &dir).await
                    },
                    move |r| Msg::Results(request, r),
                );
            }
            _ => {}
        }
        Task::none()
    }
}

// Check provider-owned fields only. A partial response never deletes an episode.
fn changed(old: &Show, new: &Show) -> bool {
    let known: std::collections::HashMap<_, _> = old.episodes.iter().map(|e| (e.id, e)).collect();
    old.name != new.name
        || new.episodes.iter().any(|ep| {
            known.get(&ep.id).is_none_or(|old| {
                old.title != ep.title
                    || old.airs != ep.airs
                    || old.number != ep.number
                    || old.special != ep.special
                    || old.season != ep.season
            })
        })
}

// A malformed or empty provider index is never evidence that a local show
// is current. In that case, leave its full refresh in the queue.
async fn unchanged(api: Api, recent: Vec<u64>) -> HashSet<u64> {
    let (trakt, maze): (Vec<_>, Vec<_>) = recent
        .into_iter()
        .partition(|&id| id >= migration::TRAKT_BASE);
    let mut keep = HashSet::new();
    if !maze.is_empty()
        && let Ok(rows) = provider::fetch::<BTreeMap<u64, u64>>(
            api.http
                .get(format!("{}/updates/shows?since=day", api.maze)),
        )
        .await
        && !rows.is_empty()
    {
        keep.extend(maze.into_iter().filter(|id| !rows.contains_key(id)));
    }
    if !trakt.is_empty() && !api.id.is_empty() {
        let yesterday = Utc::now().date_naive().pred_opt().unwrap();
        if let Ok(items) = api
            .rows(&format!("/shows/updates/id/{yesterday}?limit=100"))
            .await
            && let Some(ids) = items
                .iter()
                .map(|v| v.as_u64())
                .collect::<Option<HashSet<_>>>()
            && !ids.is_empty()
        {
            keep.extend(
                trakt
                    .into_iter()
                    .filter(|id| !ids.contains(&(id - migration::TRAKT_BASE))),
            );
        }
    }
    keep
}

async fn refresh(api: Api, batch: Vec<(u64, String)>) -> Vec<(u64, Outcome<Show>)> {
    let mut out = Vec::with_capacity(batch.len());
    for (id, name) in batch {
        if id >= migration::TRAKT_BASE
            && let Err(reason) = api.validate()
        {
            out.push((id, Err(reason)));
            continue;
        }
        // Reserve API capacity for interactive searches and artwork.
        tokio::time::sleep(Duration::from_millis(900)).await;
        let result = if let Some(tid) = id.checked_sub(migration::TRAKT_BASE) {
            migration::trakt_show(&api, tid, &name).await
        } else {
            provider::load_at(&api.http, &api.maze, id, name).await
        };
        out.push((id, result));
    }
    out
}
