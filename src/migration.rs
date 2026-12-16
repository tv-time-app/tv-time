//! Stage every edit against a separate snapshot. Never deserialize legacy settings as preferences.
use crate::{
    provider,
    trakt::{Api, Outcome, Upload},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use tv_time_core::{Library, Marks, Show};

#[derive(Debug, Clone)]
pub struct Review {
    pub library: Library,
    pub summary: String,
    pub issues: Vec<String>,
    pub upload: Upload,
    pub changed: Vec<String>,
    pub removals: Vec<String>,
    pub(crate) checkpoint: Option<crate::reconcile::Checkpoint>,
}
impl Review {
    pub fn new(library: Library) -> Self {
        Self {
            library,
            summary: String::new(),
            issues: vec![],
            upload: Upload::default(),
            changed: vec![],
            removals: vec![],
            checkpoint: None,
        }
    }
    fn finish(mut self, initial: usize, marks: usize) -> Self {
        self.summary = format!(
            "{} new shows · {marks} episode updates · {} skipped",
            self.library.shows.len().saturating_sub(initial),
            self.issues.len()
        );
        self
    }
}

pub fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
fn flag(v: &Value) -> bool {
    v == true || number(v) == Some(1) || v == "true"
}
fn timestamp(v: &Value) -> Outcome<Option<DateTime<Utc>>> {
    if v.is_null() || number(v) == Some(0) {
        return Ok(None);
    }
    number(v)
        .and_then(|n| i64::try_from(n).ok())
        .and_then(DateTime::from_timestamp_millis)
        .or_else(|| v.as_str()?.parse().ok())
        .map(Some)
        .ok_or_else(|| "Invalid watch timestamp".into())
}
fn update(marks: &mut Marks, incoming: &Marks) -> bool {
    let old = marks.clone();
    marks.downloaded |= incoming.downloaded;
    marks.watched_at = marks.watched_at.max(incoming.watched_at);
    *marks != old
}

pub fn native(data: &[u8]) -> Outcome<Review> {
    let v: Value = serde_json::from_slice(data).map_err(|_| "Invalid JSON.")?;
    if v["version"] != 1 {
        return Err("Unsupported TV Time backup version.".into());
    }
    let mut l: Library =
        serde_json::from_value(v["library"].clone()).map_err(|_| "Invalid TV Time library.")?;
    let mut shows = HashSet::new();
    for s in &l.shows {
        let mut eps = HashSet::new();
        if s.id == 0
            || !shows.insert(s.id)
            || s.episodes.iter().any(|e| e.id == 0 || !eps.insert(e.id))
        {
            return Err("Duplicate or invalid IDs in backup.".into());
        }
    }
    // Never restore live associations to client jobs from an untrusted file.
    l.transfers.clear();
    let mut review = Review::new(l);
    review.summary = format!(
        "Replace this library with {} shows and {} episodes. A recovery copy will be saved first.",
        review.library.shows.len(),
        review
            .library
            .shows
            .iter()
            .map(|s| s.episodes.len())
            .sum::<usize>()
    );
    review.changed = review
        .library
        .shows
        .iter()
        .map(|s| s.name.clone())
        .collect();
    Ok(review)
}

async fn maze_show(api: &Api, tvdb: u64, lib: &Library) -> Outcome<Show> {
    if let Some((&id, _)) = lib.tvdb.iter().find(|(_, v)| **v == tvdb)
        && let Some(s) = lib.show(id)
    {
        return Ok(s.clone());
    }
    let value: Value = provider::fetch(
        api.http
            .get(format!("{}/lookup/shows", api.maze))
            .query(&[("thetvdb", tvdb)]),
    )
    .await?;
    if number(&value["externals"]["thetvdb"]) != Some(tvdb) {
        return Err("TVmaze ID mismatch".into());
    }
    let id = number(&value["id"]).ok_or("Missing TVmaze ID")?;
    if let Some(s) = lib.show(id) {
        return Ok(s.clone());
    }
    let name = value["name"].as_str().ok_or("Missing TVmaze title")?;
    provider::load_at(&api.http, &api.maze, id, name.into()).await
}
pub(crate) type Code = (u32, u32);
fn code(season: &Value, ep: &Value) -> Option<Code> {
    Some((
        number(season)?.try_into().ok()?,
        number(ep)?.try_into().ok()?,
    ))
}
pub(crate) fn positions(s: &Show) -> HashMap<Code, usize> {
    let mut indexes = HashMap::new();
    let mut ambiguous = HashSet::new();
    for (i, e) in s.episodes.iter().enumerate() {
        if let Some(n) = e.number {
            let key = (e.season, n);
            if indexes.insert(key, i).is_some() {
                ambiguous.insert(key);
            }
        }
    }
    indexes.retain(|k, _| !ambiguous.contains(k));
    indexes
}

// A previously imported show may have aired new episodes. Refresh its own
// catalog only when a requested episode number is absent. Never substitute
// Trakt episode IDs for TVmaze IDs (or the reverse).
async fn refresh_missing(
    api: &Api,
    show: &mut Show,
    requested: impl Iterator<Item = Code>,
) -> Outcome<()> {
    let known: HashSet<_> = show
        .episodes
        .iter()
        .filter_map(|e| Some((e.season, e.number?)))
        .collect();
    if requested.into_iter().all(|code| known.contains(&code)) {
        return Ok(());
    }
    let latest = if let Some(tid) = show.id.checked_sub(TRAKT_BASE) {
        trakt_show(api, tid, &show.name).await?
    } else {
        provider::load_at(&api.http, &api.maze, show.id, show.name.clone()).await?
    };
    // Keep the same merge policy as a manual refresh, including local history
    // for episodes omitted from a partial response.
    let mut staging = Library::default();
    staging.shows.push(show.clone());
    staging.merge(latest);
    *show = staging.shows.pop().unwrap();
    Ok(())
}

fn legacy_id(item: &Value) -> Option<(&'static str, u64)> {
    number(&item["TRAKT_ID"])
        .map(|v| ("trakt", v))
        .or_else(|| number(&item["TVDB_ID"]).map(|v| ("tvdb", v)))
}

async fn legacy_series(
    api: &Api,
    lib: &Library,
    id: u64,
    trakt: bool,
    items: &[Value],
) -> Outcome<(Show, u64, Vec<String>, usize)> {
    let mut issues = vec![];
    let has_marks = items
        .iter()
        .any(|r| r.get("watchedAt").is_some() || r.get("downloaded").is_some());
    let (tvdb, trakt_id) = if trakt {
        let show = api.get(&format!("/shows/{id}")).await?;
        (
            number(&show["ids"]["tvdb"]).ok_or("No TVDB mapping")?,
            Some(id),
        )
    } else if has_marks && !api.id.is_empty() {
        let rows = api.get(&format!("/search/tvdb/{id}?type=show")).await?;
        let found = rows
            .as_array()
            .ok_or("Malformed lookup")?
            .iter()
            .find(|v| number(&v["show"]["ids"]["tvdb"]) == Some(id));
        (id, found.and_then(|v| number(&v["show"]["ids"]["trakt"])))
    } else {
        (id, None)
    };
    let mut show = maze_show(api, tvdb, lib).await?;
    let mut map = HashMap::new();
    if has_marks && let Some(tid) = trakt_id {
        let seasons = api
            .get(&format!("/shows/{tid}/seasons?extended=episodes"))
            .await?;
        for season in seasons.as_array().ok_or("Malformed season list")? {
            for episode in season["episodes"].as_array().into_iter().flatten() {
                if let Some(key) = code(&season["number"], &episode["number"]) {
                    for kind in ["tvdb", "trakt"] {
                        if let Some(eid) = number(&episode["ids"][kind]) {
                            map.insert((kind, eid), key);
                        }
                    }
                }
            }
        }
    }
    if lib.show(show.id).is_some() {
        let codes = items
            .iter()
            .filter_map(legacy_id)
            .filter_map(|id| map.get(&id).copied());
        if let Err(reason) = refresh_missing(api, &mut show, codes).await {
            issues.push(format!("{} · {reason}", show.name));
        }
    }
    let by_code = positions(&show);
    let mut count = 0;
    for item in items {
        if item.get("watchedAt").is_none() && item.get("downloaded").is_none() {
            continue;
        }
        let Some((kind, eid)) = legacy_id(item) else {
            issues.push(format!("{} · missing episode ID", show.name));
            continue;
        };
        let Some(&index) = map.get(&(kind, eid)).and_then(|key| by_code.get(key)) else {
            issues.push(format!("{} · unmapped {kind} episode {eid}", show.name));
            continue;
        };
        let Ok(watched_at) = timestamp(&item["watchedAt"]) else {
            issues.push(format!("{} · invalid timestamp for {eid}", show.name));
            continue;
        };
        count += update(
            &mut show.episodes[index].marks,
            &Marks {
                watched_at,
                downloaded: flag(&item["downloaded"]),
            },
        ) as usize;
    }
    Ok((show, tvdb, issues, count))
}

pub async fn import(api: &Api, library: Library, bytes: &[u8]) -> Outcome<Review> {
    let v: Value = serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes))
        .map_err(|_| "Cannot read backup. Choose a valid JSON file.")?;
    if v.get("library").is_some() {
        return native(&serde_json::to_vec(&v).unwrap());
    }
    let series = v["series"]
        .as_object()
        .ok_or("Choose a TV Time backup or a supported legacy JSON file.")?;
    let trakt = flag(&v["settings"]["useTrakt_id"]);
    if trakt {
        api.validate()?
    }
    let initial = library.shows.len();
    let mut review = Review::new(library);
    let mut marks = 0;
    for (raw, items) in series {
        let (Ok(id), Some(items)) = (raw.parse::<u64>(), items.as_array()) else {
            review.issues.push(format!("Invalid entry {raw}"));
            continue;
        };
        match legacy_series(api, &review.library, id, trakt, items).await {
            Ok((show, tvdb, issues, n)) => {
                marks += n;
                review.issues.extend(issues);
                let key = show.id;
                review.library.tvdb.insert(key, tvdb);
                if let Some(opts) = items.first() {
                    if opts.get("displaycalendar").is_some() && !flag(&opts["displaycalendar"]) {
                        review.library.hidden.insert(key);
                    }
                    if let Some(alias) = opts["alias"].as_str().filter(|v| !v.trim().is_empty()) {
                        review.library.aliases.insert(key, alias.into());
                    }
                }
                review.changed.push(show.name.clone());
                // merge() normally preserves local flags. Here the staged flags already include them.
                if let Some(existing) = review.library.shows.iter_mut().find(|s| s.id == key) {
                    *existing = show
                } else {
                    review.library.merge(show)
                }
            }
            Err(reason) => review.issues.push(format!("Series {id} · {reason}")),
        }
    }
    if review.changed.is_empty() {
        return Err(review
            .issues
            .first()
            .cloned()
            .unwrap_or_else(|| "No series in this backup.".into()));
    }
    Ok(review.finish(initial, marks))
}

#[derive(Default)]
pub(crate) struct Remote {
    title: String,
    trakt: Option<u64>,
    artwork: (String, String),
    pub(crate) marks: BTreeMap<Code, Marks>,
    pub(crate) plays: BTreeMap<Code, u64>,
    pub(crate) collected_at: BTreeMap<Code, DateTime<Utc>>,
}
fn catalog_id(value: &Value) -> Option<u64> {
    number(value).filter(|id| (1..TRAKT_BASE).contains(id))
}

fn combine(
    rows: Vec<Value>,
    tvdb_by_trakt: &HashMap<u64, u64>,
    history: bool,
    out: &mut BTreeMap<u64, Remote>,
    issues: &mut Vec<String>,
) -> Outcome<()> {
    for item in rows {
        let title = item["show"]["title"].as_str().unwrap_or("Unknown show");
        let trakt_id = catalog_id(&item["show"]["ids"]["trakt"]);
        let Some(tvdb) = catalog_id(&item["show"]["ids"]["tvdb"])
            .or_else(|| tvdb_by_trakt.get(&trakt_id?).copied())
            .or_else(|| trakt_id.map(|id| TRAKT_BASE + id))
        else {
            issues.push(format!("{title} · missing show ID"));
            continue;
        };
        let remote = out.entry(tvdb).or_default();
        remote.title = title.into();
        if let (Some(old), Some(new)) = (remote.trakt, trakt_id)
            && old != new
        {
            return Err(format!("{title} · conflicting Trakt IDs. Sync stopped."));
        }
        remote.trakt = trakt_id.or(remote.trakt);
        for (key, slot) in [
            ("poster", &mut remote.artwork.0),
            ("fanart", &mut remote.artwork.1),
        ] {
            if let Some(url) = item["show"]["images"][key][0].as_str() {
                *slot = format!("https://{}", url.trim_start_matches("https://"));
            }
        }
        for season in item["seasons"]
            .as_array()
            .ok_or("Missing season history. Sync stopped.")?
        {
            for episode in season["episodes"]
                .as_array()
                .ok_or("Missing episodes. Sync stopped.")?
            {
                let key = code(&season["number"], &episode["number"])
                    .ok_or("Invalid Trakt numbering.")?;
                let m = remote.marks.entry(key).or_default();
                if history {
                    let time = timestamp(&episode["last_watched_at"])?
                        .ok_or("Missing watched timestamp. Sync stopped.")?;
                    if let Some(plays) = number(&episode["plays"]) {
                        remote.plays.insert(key, plays);
                    }
                    m.watched_at = m.watched_at.max(Some(time))
                } else {
                    if let Some(at) = timestamp(&episode["collected_at"])? {
                        remote.collected_at.insert(key, at);
                    }
                    m.downloaded = true;
                }
            }
        }
    }
    Ok(())
}

pub(crate) type Snapshot = BTreeMap<u64, Remote>;
#[cfg(test)]
pub async fn preview(api: &Api, library: Library) -> Outcome<Review> {
    let mut issues = vec![];
    let remote = snapshot(api, &mut issues).await?;
    merge_snapshot(api, library, &remote, issues).await
}

pub(crate) async fn snapshot(api: &Api, issues: &mut Vec<String>) -> Outcome<Snapshot> {
    let mut remote = BTreeMap::new();
    // A TVDB mapping can be absent from just one of the two Trakt lists.
    // Resolve each show once so the other list's marks aren't re-uploaded.
    let watched = api.rows("/sync/watched/shows").await?;
    let collection = api.rows("/sync/collection/shows").await?;
    let mut tvdb_by_trakt = HashMap::new();
    for row in watched.iter().chain(&collection) {
        let ids = &row["show"]["ids"];
        if let (Some(tid), Some(tvdb)) = (catalog_id(&ids["trakt"]), catalog_id(&ids["tvdb"]))
            && tvdb_by_trakt
                .insert(tid, tvdb)
                .is_some_and(|old| old != tvdb)
        {
            return Err("Conflicting TVDB IDs. Sync stopped.".into());
        }
    }
    combine(watched, &tvdb_by_trakt, true, &mut remote, issues)?;
    combine(collection, &tvdb_by_trakt, false, &mut remote, issues)?;
    Ok(remote)
}

pub(crate) async fn merge_snapshot(
    api: &Api,
    library: Library,
    remote: &Snapshot,
    issues: Vec<String>,
) -> Outcome<Review> {
    let initial = library.shows.len();
    let mut review = Review::new(library);
    review.issues = issues;
    let mut changes = 0;
    for show in &review.library.shows {
        if review.library.tvdb.contains_key(&show.id) || show.id >= TRAKT_BASE {
            continue;
        }
        let meta: Value =
            provider::fetch(api.http.get(format!("{}/shows/{}", api.maze, show.id))).await?;
        if let Some(id) = number(&meta["externals"]["thetvdb"]) {
            review.library.tvdb.insert(show.id, id);
        } else {
            review.issues.push(format!("{} · no TVDB ID", show.name));
        }
    }
    for (tvdb, r) in remote {
        let cached = review
            .library
            .tvdb
            .iter()
            .find(|(_, key)| **key == *tvdb)
            .and_then(|(id, _)| review.library.show(*id))
            .or_else(|| review.library.show(TRAKT_BASE.checked_add(r.trakt?)?));
        let matched = if let Some(show) = cached {
            let mut show = show.clone();
            if let Err(reason) = refresh_missing(api, &mut show, r.marks.keys().copied()).await {
                review.issues.push(format!("{} · {reason}", show.name));
            }
            Ok(show)
        } else if let Some(tid) = r.trakt {
            trakt_show(api, tid, &r.title).await
        } else {
            maze_show(api, *tvdb, &review.library).await
        };
        match matched {
            Err(reason) => review.issues.push(format!("{} · {reason}", r.title)),
            Ok(mut show) => {
                if !r.artwork.0.is_empty() || !r.artwork.1.is_empty() {
                    review.library.artwork.insert(show.id, r.artwork.clone());
                }
                let before = changes;
                let indexes = positions(&show);
                for (key, marks) in &r.marks {
                    if let Some(&i) = indexes.get(key) {
                        changes += update(&mut show.episodes[i].marks, marks) as usize
                    } else {
                        review
                            .issues
                            .push(format!("{} · unmatched S{}E{}", show.name, key.0, key.1))
                    }
                }
                if before != changes || review.library.show(show.id).is_none() {
                    review.changed.push(show.name.clone())
                }
                if *tvdb < TRAKT_BASE {
                    review.library.tvdb.insert(show.id, *tvdb);
                }
                if let Some(old) = review.library.shows.iter_mut().find(|s| s.id == show.id) {
                    *old = show
                } else {
                    review.library.merge(show)
                }
            }
        }
    }
    for show in &review.library.shows {
        let Some(tvdb) = (show.id >= TRAKT_BASE && remote.contains_key(&show.id))
            .then_some(&show.id)
            .or_else(|| review.library.tvdb.get(&show.id))
            .or_else(|| (show.id >= TRAKT_BASE).then_some(&show.id))
        else {
            continue;
        };
        let positions = positions(show);
        for (i, ep) in show.episodes.iter().enumerate() {
            if ep.marks == Marks::default() {
                continue;
            }
            let Some(n) = ep.number else {
                review
                    .issues
                    .push(format!("{} · unnumbered episode", show.name));
                continue;
            };
            let key = (ep.season, n);
            if positions.get(&key) != Some(&i) {
                review
                    .issues
                    .push(format!("{} · ambiguous {}", show.name, ep.code()));
                continue;
            }
            let other = remote.get(tvdb).and_then(|r| r.marks.get(&key));
            let ids = if *tvdb >= TRAKT_BASE {
                json!({"trakt":*tvdb-TRAKT_BASE})
            } else {
                json!({"tvdb":tvdb})
            };
            let wrap = |episode: Value| json!({"ids":ids,"seasons":[{"number":ep.season,"episodes":[episode]}]});
            if let Some(when) = ep.marks.watched_at
                && other.and_then(|m| m.watched_at).is_none()
            {
                review
                    .upload
                    .history
                    .push(wrap(json!({"number":n,"watched_at":when})));
            }
            if ep.marks.downloaded && !other.is_some_and(|m| m.downloaded) {
                review.upload.collection.push(wrap(json!({"number":n})));
            }
        }
    }
    Ok(review.finish(initial, changes))
}

// Keep Trakt-only series separate from existing TVmaze primary keys. Do not match by name.
pub const TRAKT_BASE: u64 = 1 << 52;
pub async fn trakt_show(api: &Api, tid: u64, title: &str) -> Outcome<Show> {
    let seasons = api
        .get(&format!("/shows/{tid}/seasons?extended=episodes,full"))
        .await?;
    let mut episodes = vec![];
    for season in seasons.as_array().ok_or("Unexpected Trakt seasons")? {
        for ep in season["episodes"].as_array().into_iter().flatten() {
            let Some((season, n)) = code(&ep["season"], &ep["number"]) else {
                continue;
            };
            let Some(eid) = number(&ep["ids"]["trakt"]) else {
                continue;
            };
            episodes.push(tv_time_core::Episode {
                id: eid,
                title: ep["title"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Episode {n}")),
                season,
                number: Some(n),
                special: season == 0,
                marks: Marks::default(),
                airs: ep["first_aired"].as_str().and_then(|v| v.parse().ok()),
            });
        }
    }
    if episodes.is_empty() {
        return Err("No numbered episodes returned".into());
    }
    Ok(Show {
        id: TRAKT_BASE.checked_add(tid).ok_or("Invalid Trakt ID")?,
        name: title.into(),
        episodes,
    })
}
