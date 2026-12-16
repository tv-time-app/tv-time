//! A private, per-library comparison point for Trakt. Only an explicit removals
//! review considers missing marks. An absent show or episode never means delete.
use crate::{
    migration::{self, Code, Review, Snapshot, TRAKT_BASE},
    trakt::{Api, Outcome},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};
use tv_time_core::{Library, Marks, Show};

const FILE: &str = "trakt-comparison.json";
const STALE: &str = "Trakt changed after this review. Review sync again before sending changes.";

// Compare stable local identities, stable provider identities and exact episode
// numbers. Never infer a removal across a renumbering or a catalog remapping.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Serialize, Deserialize)]
struct Identity {
    show: u64,
    episode: u64,
    key: u64,
    code: Code,
}
impl Identity {
    fn body(self) -> Value {
        let ids = if self.key >= TRAKT_BASE {
            json!({"trakt":self.key-TRAKT_BASE})
        } else {
            json!({"tvdb":self.key})
        };
        json!({"ids":ids,"seasons":[{"number":self.code.0,"episodes":[{"number":self.code.1}]}]})
    }
}
#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Observation {
    watched: Option<DateTime<Utc>>,
    plays: Option<u64>,
    collected: Option<DateTime<Utc>>,
    in_collection: bool,
}
impl Observation {
    fn read(remote: &Snapshot, id: Identity) -> Self {
        let Some(show) = remote.get(&id.key) else {
            return Self::default();
        };
        let mark = show.marks.get(&id.code);
        Self {
            watched: mark.and_then(|m| m.watched_at),
            plays: show.plays.get(&id.code).copied(),
            in_collection: mark.is_some_and(|m| m.downloaded),
            collected: show.collected_at.get(&id.code).copied(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Baseline {
    account: String,
    rows: Vec<(Identity, Marks, Observation)>,
}
#[derive(Clone, Debug)]
pub(crate) struct Checkpoint {
    path: PathBuf,
    data: Option<Arc<Baseline>>,
}
impl Checkpoint {
    fn save(&self) -> Outcome<()> {
        let Some(data) = &self.data else {
            return match fs::remove_file(&self.path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(_) => Err(
                    "Restored your library but could not clear the earlier Trakt comparison."
                        .into(),
                ),
            };
        };
        let err = "Library saved. Could not save the Trakt comparison. Review sync again.";
        let mut temp =
            tempfile::NamedTempFile::new_in(self.path.parent().ok_or(err)?).map_err(|_| err)?;
        let bytes = serde_json::to_vec(data.as_ref()).map_err(|_| err)?;
        temp.write_all(&bytes).map_err(|_| err)?;
        temp.as_file().sync_all().map_err(|_| err)?;
        temp.persist(&self.path).map_err(|_| err)?;
        Ok(())
    }
}
impl Review {
    pub fn checkpoint(&self) -> Outcome<()> {
        if let Some(point) = &self.checkpoint {
            point.save()?;
        }
        Ok(())
    }
}

async fn account(api: &Api) -> Outcome<String> {
    let settings = api.get("/users/settings").await?;
    settings["user"]["ids"]["uuid"]
        .as_str()
        .filter(|id| !id.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "Could not verify the Trakt account for this comparison.".into())
}

#[derive(Debug)]
pub(crate) struct Plan {
    before: Arc<Baseline>,
    path: PathBuf,
    pub(crate) unwatch: Vec<Value>,
    pub(crate) uncollect: Vec<Value>,
}
impl Plan {
    pub(crate) fn removal_count(&self) -> usize {
        self.unwatch.len() + self.uncollect.len()
    }
    pub(crate) async fn validate(&self, api: &Api) -> Outcome<()> {
        if account(api).await? != self.before.account {
            return Err(STALE.into());
        }
        // Guard writes against account edits made while the review was open.
        let mut issues = vec![];
        let current = migration::snapshot(api, &mut issues).await?;
        if !issues.is_empty()
            || self.before.rows.iter().any(|(id, local, seen)| {
                (local.watched_at.is_some() != seen.watched.is_some()
                    || local.downloaded != seen.in_collection)
                    && Observation::read(&current, *id) != *seen
            })
        {
            return Err(STALE.into());
        }
        Ok(())
    }
    pub(crate) async fn confirm(&self, api: &Api) -> Outcome<()> {
        let mut issues = vec![];
        let current = migration::snapshot(api, &mut issues).await?;
        let mut rows = Vec::new();
        for (id, local, _) in &self.before.rows {
            let seen = Observation::read(&current, *id);
            if local.watched_at.is_some() != seen.watched.is_some()
                || local.downloaded != seen.in_collection
            {
                return Err("Trakt hasn't confirmed all changes. Review sync again.".into());
            }
            if *local != Marks::default() {
                rows.push((*id, local.clone(), seen));
            }
        }
        Checkpoint {
            path: self.path.clone(),
            data: Some(Arc::new(Baseline {
                account: self.before.account.clone(),
                rows,
            })),
        }
        .save()
    }
}

/// Do not replay the previous series history if a show gets followed again.
pub fn forget(dir: &Path, show: u64) -> Outcome<()> {
    let path = dir.join(FILE);
    let data = match fs::read(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err("Could not reset the previous Trakt comparison.".into()),
        Ok(data) => data,
    };
    let mut baseline: Baseline = serde_json::from_slice(&data)
        .map_err(|_| "Damaged Trakt comparison. Apply regular sync to replace it.")?;
    baseline.rows.retain(|(id, _, _)| id.show != show);
    Checkpoint {
        path,
        data: Some(Arc::new(baseline)),
    }
    .save()
}

pub async fn import(api: &Api, library: Library, bytes: &[u8], dir: &Path) -> Outcome<Review> {
    let mut review = migration::import(api, library, bytes).await?;
    // A restored snapshot is not a series of intentional unwatch actions.
    review.checkpoint = Some(Checkpoint {
        path: dir.join(FILE),
        data: None,
    });
    Ok(review)
}

fn key_for(show: &Show, map: &BTreeMap<u64, u64>, remote: &Snapshot) -> Option<u64> {
    if show.id >= TRAKT_BASE && remote.contains_key(&show.id) {
        Some(show.id)
    } else {
        map.get(&show.id)
            .copied()
            .or_else(|| (show.id >= TRAKT_BASE).then_some(show.id))
    }
}

#[derive(Default)]
struct Changes {
    unwatch: Vec<Value>,
    uncollect: Vec<Value>,
    descriptions: Vec<String>,
    conflicts: Vec<String>,
    guards: HashMap<Identity, Observation>,
}
impl Changes {
    fn stage(&mut self, library: &mut Library, remote: &mut Snapshot, baseline: Baseline) {
        let mut counts = HashMap::new();
        for show in &library.shows {
            if let Some(key) = key_for(show, &library.tvdb, remote) {
                *counts.entry(key).or_insert(0usize) += 1;
            }
        }
        let saved: HashMap<_, _> = baseline
            .rows
            .into_iter()
            .map(|(id, m, obs)| (id, (m, obs)))
            .collect();
        for show in &mut library.shows {
            let Some(key) = key_for(show, &library.tvdb, remote) else {
                continue;
            };
            if counts.get(&key) != Some(&1) {
                self.conflicts.push(format!(
                    "{} · Skipped removal for a duplicated series ID",
                    show.name
                ));
                continue;
            }
            let positions = migration::positions(show);
            for (code, i) in positions {
                let ep = &mut show.episodes[i];
                let id = Identity {
                    show: show.id,
                    episode: ep.id,
                    key,
                    code,
                };
                let Some((previous, old)) = saved.get(&id) else {
                    continue;
                };
                let seen = Observation::read(remote, id);
                let title = format!("{} · {}", show.name, ep.code());
                let m = &mut ep.marks;
                // Both sides had the mark previously. If the surviving side
                // changed too, preserve it and show why we skipped removal.
                if previous.watched_at.is_some() && old.watched.is_some() {
                    match (m.watched_at, seen.watched) {
                        (None, Some(_))
                            if seen.watched == old.watched && seen.plays == old.plays =>
                        {
                            self.guards.insert(id, seen.clone());
                            if let Some(r) =
                                remote.get_mut(&key).and_then(|r| r.marks.get_mut(&code))
                            {
                                r.watched_at = None;
                            }
                            self.unwatch.push(id.body());
                            self.descriptions
                                .push(format!("{title} · Clear watch history on Trakt"));
                        }
                        (Some(t), None) if previous.watched_at == Some(t) => {
                            m.watched_at = None;
                            self.descriptions
                                .push(format!("{title} · Clear watched locally"));
                        }
                        (None, Some(_)) | (Some(_), None) => self
                            .conflicts
                            .push(format!("{title} · Kept a changed watch record")),
                        _ => {}
                    }
                }
                if previous.downloaded && old.in_collection {
                    match (m.downloaded, seen.in_collection) {
                        (false, true)
                            if seen.collected.is_some() && seen.collected == old.collected =>
                        {
                            self.guards.insert(id, seen.clone());
                            if let Some(r) =
                                remote.get_mut(&key).and_then(|r| r.marks.get_mut(&code))
                            {
                                r.downloaded = false;
                            }
                            self.uncollect.push(id.body());
                            self.descriptions
                                .push(format!("{title} · Remove from Trakt collection"));
                        }
                        (false, true) => self.conflicts.push(format!(
                            "{title} · Kept a changed or undated collection record"
                        )),
                        (true, false) => {
                            m.downloaded = false;
                            self.descriptions
                                .push(format!("{title} · Clear downloaded locally"));
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

pub async fn preview(
    api: &Api,
    mut library: Library,
    dir: &Path,
    include_removals: bool,
) -> Outcome<Review> {
    let path = dir.join(FILE);
    let account = account(api).await?;
    let mut issues = vec![];
    let mut remote = migration::snapshot(api, &mut issues).await?;
    let mut changes = Changes::default();
    if include_removals {
        if !issues.is_empty() {
            return Err("Trakt returned incomplete data. Removals are disabled.".into());
        }
        let msg = "Apply a regular sync first to establish a comparison for this account.";
        let previous: Baseline =
            serde_json::from_slice(&fs::read(&path).map_err(|_| msg)?).map_err(|_| msg)?;
        if previous.account != account {
            return Err(msg.into());
        }
        changes.stage(&mut library, &mut remote, previous);
    }
    issues.extend(changes.conflicts);
    let mut review = migration::merge_snapshot(api, library, &remote, issues).await?;
    let mut rows = vec![];
    for show in &review.library.shows {
        let Some(key) = key_for(show, &review.library.tvdb, &remote) else {
            continue;
        };
        for (code, i) in migration::positions(show) {
            let ep = &show.episodes[i];
            let id = Identity {
                show: show.id,
                episode: ep.id,
                key,
                code,
            };
            let seen = changes
                .guards
                .remove(&id)
                .unwrap_or_else(|| Observation::read(&remote, id));
            if ep.marks != Marks::default() || seen.watched.is_some() || seen.in_collection {
                rows.push((id, ep.marks.clone(), seen));
            }
        }
    }
    if !changes.guards.is_empty() {
        return Err("Episode identities changed. Review again.".into());
    }
    // Preserve the previous mark for unconfirmed sends, so local-only apply,
    // interrupted requests and partial remote failures remain retryable.
    let mut pending = rows.clone();
    for (_, local, seen) in &mut pending {
        local.watched_at = local.watched_at.or(seen.watched);
        local.downloaded |= seen.in_collection;
    }
    review.checkpoint = Some(Checkpoint {
        path: path.clone(),
        data: Some(Arc::new(Baseline {
            account: account.clone(),
            rows: pending,
        })),
    });
    review.removals = changes.descriptions;
    if !review.removals.is_empty() {
        review
            .summary
            .push_str(&format!(" · {} proposed removals", review.removals.len()));
    }
    if review.upload.len() > 0 || !changes.unwatch.is_empty() || !changes.uncollect.is_empty() {
        review.upload.plan = Some(Arc::new(Plan {
            before: Arc::new(Baseline { account, rows }),
            path,
            unwatch: changes.unwatch,
            uncollect: changes.uncollect,
        }));
    }
    Ok(review)
}
