//! A choice snapshots its origin and scope before any asynchronous lookup.
//! Never resolve an indexer magnet through a public metadata cache.
use crate::{
    App,
    indexer::{self, words},
    integrations::Scope,
    rules::Rule,
    sources::Engine,
    transfers::Input,
};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path},
    sync::Arc,
};
use tv_time_core::Library;
use tv_time_engine::{Meta, Source};

type Id = (u64, u64);
type Code = (u32, u32);

#[derive(Clone)]
pub struct Candidate {
    pub title: String,
    pub tag: String,
    hit: indexer::Candidate,
    source: indexer::Source,
    scope: Arc<Plan>,
}

// Indexer URLs, passkeys, trackers and magnet parameters are sensitive.
impl std::fmt::Debug for Candidate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Candidate")
            .field("origin", &self.hit.origin)
            .finish_non_exhaustive()
    }
}

pub(crate) struct Plan {
    names: Vec<Vec<String>>,
    ids: Vec<Id>,
    codes: BTreeSet<Code>,
    scope: Scope,
    query: String,
    quality: Vec<String>,
    movie: bool,
}

impl Plan {
    pub(crate) fn from_search(app: &App, source: &indexer::Source) -> Result<Self, String> {
        let s = &app.services;
        let finder = s.finder.as_ref();
        let target = finder
            .and_then(|f| f.show.map(|id| (id, f.scope)))
            .or_else(|| s.target.map(|(id, ep)| (id, Scope::Episode(ep))));
        let mut plan = Self {
            names: vec![],
            ids: vec![],
            codes: BTreeSet::new(),
            scope: Scope::Show,
            query: s.term.trim().into(),
            quality: words(&source.require)
                .into_iter()
                .filter(|w| resolution(w))
                .collect(),
            movie: target.is_none()
                && !finder.is_some_and(|f| {
                    f.title.is_some() && words(&s.term).last().is_some_and(|w| w == "complete")
                }),
        };
        if let Some(q) = finder.map(|f| f.quality).filter(|q| *q != "All") {
            plan.quality.push(q.to_lowercase());
        }
        if let Some((id, scope)) = target {
            let library = &app.library;
            let show = library.show(id).ok_or("Show no longer in your library.")?;
            let default = Rule::default();
            let rule = s.source.rules.get(&id).unwrap_or(&default);
            let name = rule.name(library, show);
            plan.names = vec![words(name), words(&show.name)];
            plan.scope = scope;
            for ep in &show.episodes {
                let include = match scope {
                    Scope::Episode(eid) => ep.id == eid,
                    Scope::Season(n) => ep.season == n,
                    Scope::Show => !ep.special || library.includes_specials(id),
                };
                if !include {
                    continue;
                }
                if let Scope::Episode(_) = scope {
                    plan.query = rule
                        .query(library, show, ep)
                        .unwrap_or_else(|| format!("{name} {}", ep.code()));
                }
                plan.ids.push((id, ep.id));
                if let Some(n) = ep.number {
                    plan.codes.insert((ep.season, n));
                }
            }
            if plan.ids.is_empty() {
                return Err("No matching episodes remain in your library.".into());
            }
        } else {
            let name = finder
                .and_then(|f| f.title.as_deref())
                .filter(|v| !v.is_empty())
                .unwrap_or(&plan.query);
            plan.names.push(words(name));
        }
        plan.names.retain(|v| !v.is_empty());
        if plan.names.is_empty() {
            return Err("Search for a title first.".into());
        }
        Ok(plan)
    }

    /// Show titles must match at a word boundary. Keep remakes, lookalikes,
    /// episode ranges and unrelated franchise sequels out of automatic adds.
    fn accuracy(&self, title: &str) -> Option<u8> {
        let terms = words(title);
        if !self.quality.iter().all(|q| terms.contains(q)) || bonus(&terms) {
            return None;
        }
        let rest = after_name(&terms, &self.names)?;
        if self.movie {
            return release_tail(rest).then_some(1);
        }
        match self.scope {
            Scope::Episode(_) => {
                if indexer::exact_episode(title, &self.query) {
                    return Some(2);
                }
                let code = episode(rest, None)?;
                self.codes.contains(&code).then_some(1)
            }
            Scope::Season(n) => {
                let (season, len) = season(rest)?;
                (season == n && !rest[len..].iter().any(|w| is_ep(w) || pair(w).is_some()))
                    .then_some(if rest[len..].iter().any(|w| w == "complete") {
                        2
                    } else {
                        1
                    })
            }
            Scope::Show => {
                let complete = rest.first().is_some_and(|w| w == "complete")
                    || (rest
                        .first()
                        .is_some_and(|w| w == "series" || w == "seasons")
                        || (season(rest).is_some() && rest.get(1..).and_then(season).is_some()))
                        && rest.iter().any(|w| w == "complete");
                (complete && !rest.iter().any(|w| is_ep(w) || pair(w).is_some())).then_some(2)
            }
        }
    }
}

fn resolution(w: &str) -> bool {
    matches!(w, "480p" | "576p" | "720p" | "1080p" | "2160p")
}
fn bonus(terms: &[String]) -> bool {
    terms.iter().any(|w| {
        matches!(
            w.as_str(),
            "sample"
                | "samples"
                | "trailer"
                | "trailers"
                | "extras"
                | "featurette"
                | "featurettes"
                | "promo"
                | "preview"
                | "bonus"
                | "proof"
        )
    })
}
fn release_tail(t: &[String]) -> bool {
    t.first().is_none_or(|w| {
        resolution(w)
            || matches!(
                w.as_str(),
                "web"
                    | "webrip"
                    | "bluray"
                    | "bdrip"
                    | "hdtv"
                    | "x264"
                    | "x265"
                    | "hdr"
                    | "remux"
                    | "uhd"
                    | "hevc"
                    | "proper"
                    | "repack"
                    | "extended"
                    | "directors"
            )
            || w.parse::<u32>().is_ok_and(|n| (1888..=2200).contains(&n))
    })
}
fn after_name<'a>(terms: &'a [String], names: &[Vec<String>]) -> Option<&'a [String]> {
    names
        .iter()
        .filter_map(|v| terms.strip_prefix(v.as_slice()))
        .min_by_key(|rest| rest.len())
}
fn number(raw: &str) -> Option<u32> {
    if raw.is_empty() || !raw.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}
fn season(terms: &[String]) -> Option<(u32, usize)> {
    let word = terms.first()?;
    if word == "season" {
        Some((number(terms.get(1)?)?, 2))
    } else {
        Some((number(word.strip_prefix('s')?)?, 1))
    }
}
fn pair(word: &str) -> Option<Code> {
    let (s, e) = word
        .strip_prefix('s')
        .and_then(|w| w.split_once('e'))
        .or_else(|| word.split_once('x'))?;
    Some((number(s)?, number(e)?))
}
fn is_ep(word: &str) -> bool {
    word == "episode" || word.strip_prefix('e').and_then(number).is_some()
}
fn episode(terms: &[String], parent_season: Option<u32>) -> Option<Code> {
    let first = terms.first()?;
    let (code, tail) = if let Some(code) = pair(first) {
        (code, &terms[1..])
    } else {
        let (s, used) = season(terms).or_else(|| parent_season.map(|s| (s, 0)))?;
        let rest = &terms[used..];
        let (n, len) = if rest.first()? == "episode" {
            (number(rest.get(1)?)?, 2)
        } else if let Some(raw) = rest.first()?.strip_prefix('e') {
            (number(raw)?, 1)
        } else if used == 0 && rest.first()?.len() <= 3 {
            (number(rest.first()?)?, 1)
        } else {
            return None;
        };
        ((s, n), &rest[len..])
    };
    if parent_season.is_some_and(|s| s != code.0)
        || tail.first().is_some_and(|w| number(w).is_some())
        || tail.iter().any(|w| {
            pair(w).is_some() || is_ep(w) || matches!(w.as_str(), "complete" | "pack" | "batch")
        })
    {
        return None;
    }
    Some(code)
}

pub fn candidates(app: &App, manual: Option<usize>) -> Result<Vec<Candidate>, String> {
    let s = &app.services;
    if s.searching {
        return Err("Wait for the search to finish.".into());
    }
    let target = s
        .target
        .or_else(|| s.finder.as_ref()?.show.map(|id| (id, 0)));
    let mut source = s.source.for_target(target)?;
    // No service secret is needed for a pinned enclosure or a public result.
    source.key.clear();
    for feed in source.extra.iter_mut().chain(source.routes.values_mut()) {
        feed.key.clear();
    }
    let plan = Arc::new(Plan::from_search(app, &source)?);
    let tag = plan.tag()?;
    let mut ranked = vec![];
    if manual.is_some_and(|i| i >= s.results.len()) {
        return Err("Refresh the search and choose again.".into());
    }
    for (index, hit) in s.results.iter().enumerate() {
        if manual.is_some_and(|i| i != index) {
            continue;
        }
        let engine = hit.engine();
        if engine == Engine::KATws
            || !s.all_sources() && s.active_engine() != engine
            || hit.magnet.is_empty() && hit.detail.is_empty() && hit.torrent.is_empty()
        {
            continue;
        }
        let rank = if manual.is_some() {
            0
        } else {
            let Some(rank) = plan.accuracy(&hit.title) else {
                continue;
            };
            let tokens = words(&hit.title);
            // The publisher catalog does not report peer counts. Keep
            // explicit minimums and require a file plus a valid pinned hash.
            let catalog = engine == Engine::FreeFilms
                && !hit.torrent.is_empty()
                && crate::sources::magnet_hash(&hit.magnet).is_some();
            if hit.seeds < source.min_seeds.max(u64::from(!catalog))
                || hit.bytes < source.min_mb.saturating_mul(1_000_000)
                || source.max_mb > 0
                    && (hit.bytes == 0 || hit.bytes > source.max_mb.saturating_mul(1_000_000))
                || words(&source.require).iter().any(|w| !tokens.contains(w))
                || words(&source.exclude).iter().any(|w| tokens.contains(w))
            {
                continue;
            }
            if catalog && plan.movie && tokens == words(&plan.query) {
                3
            } else {
                rank
            }
        };
        ranked.push((Reverse((rank, hit.seeds)), index, engine))
    }
    ranked.sort_by_key(|r| r.0);
    if ranked.is_empty() {
        return Err(
            "No seeded match for this selection. Choose a result manually or change the filters."
                .into(),
        );
    }
    Ok(ranked
        .into_iter()
        .map(|(_, i, engine)| {
            let hit = s.results[i].clone();
            let mut source = source.clone();
            source.engine = engine;
            source.routes.retain(|e, _| *e == engine);
            if engine != Engine::Torznab {
                source.url.clear();
                source.extra.clear();
            }
            Candidate {
                title: hit.title.clone(),
                tag: tag.clone(),
                hit,
                source,
                scope: plan.clone(),
            }
        })
        .collect())
}

impl Candidate {
    pub async fn source(&self) -> Result<Source, String> {
        // A direct .torrent is verified against the selected hash. Do not
        // silently downgrade a mismatched file or ask a cache for a magnet.
        let private = self.hit.origin.is_none();
        let input = self.source.resolve_download(&self.hit).await?;
        match input {
            Input::File(bytes) => Ok(if private {
                Source::PrivateTorrent(bytes)
            } else {
                Source::Torrent(bytes)
            }),
            Input::Magnet(uri) => {
                crate::sources::magnet_hash(&uri).ok_or("Invalid or ambiguous magnet.")?;
                Ok(if private {
                    Source::PrivateMagnet(uri)
                } else {
                    Source::Magnet(uri)
                })
            }
        }
    }
}

// The engine separately validates the complete torrent path. These checks
// apply to *selection* and completion too, including reopened jobs.
pub(crate) fn video(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|v| v.to_str()) else {
        return false;
    };
    if !matches!(
        ext.to_ascii_lowercase().as_str(),
        "mkv" | "mp4" | "m4v" | "mov" | "avi" | "webm" | "mpg" | "mpeg" | "m2ts" | "ts" | "ogv"
    ) {
        return false;
    }
    path.components().all(|part| {
        let Component::Normal(value) = part else {
            return false;
        };
        value.to_str().is_some_and(|s| {
            !s.contains(['\\', ':']) && !s.chars().any(char::is_control) && !bonus(&words(s))
        })
    })
}

fn stem_terms(path: &Path) -> Vec<String> {
    words(
        path.file_stem()
            .and_then(|v| v.to_str())
            .unwrap_or_default(),
    )
}

// A matching folder can supply a missing series name or season, never an
// episode number. A conflicting series in the filename must not inherit it.
fn file_code(meta: &Meta, path: &Path, names: &[Vec<String>]) -> Option<Code> {
    let root = words(&meta.name);
    let trusted_folder = |rest: &[String]| {
        rest.first().is_none_or(|w| {
            matches!(
                w.as_str(),
                "complete" | "series" | "seasons" | "collection" | "pack"
            ) || resolution(w)
        }) || season(rest).is_some()
            || episode(rest, None).is_some()
    };
    let root_tail = after_name(&root, names);
    let mut trusted = root_tail.is_some_and(trusted_folder);
    // A range such as S01-S04 describes the entire pack. It cannot
    // supply the season for a child called only "Episode 3".
    let unique_season = |tail: &[String]| {
        let (n, used) = season(tail)?;
        if season(&tail[used..]).is_some() || tail.get(used).and_then(|v| number(v)).is_some() {
            return None;
        }
        Some(n)
    };
    let mut folder_season = root_tail.and_then(unique_season);
    for parent in path.parent()?.components() {
        let fields = words(parent.as_os_str().to_str()?);
        let tail = if let Some(rest) = after_name(&fields, names) {
            trusted = trusted_folder(rest);
            rest
        } else {
            fields.as_slice()
        };
        if let Some(n) = unique_season(tail) {
            if folder_season.is_some_and(|v| v != n) {
                return None;
            }
            folder_season = Some(n);
        }
    }
    let terms = stem_terms(path);
    let tail = match after_name(&terms, names) {
        Some(t) => t,
        None if trusted => &terms,
        _ => return None,
    };
    episode(tail, folder_season)
}

impl Candidate {
    pub fn select(&self, meta: &Meta) -> Vec<usize> {
        self.scope.select(meta)
    }
}

impl Plan {
    pub(crate) fn tag(&self) -> Result<String, String> {
        serde_json::to_string(&self.ids).map_err(|_| "Cannot prepare episode links.".into())
    }
    pub(crate) fn select(&self, meta: &Meta) -> Vec<usize> {
        let plan = self;
        let mut best = BTreeMap::new();
        for (index, file) in meta.files.iter().enumerate() {
            if file.length == 0 || !video(&file.path) {
                continue;
            }
            let terms = stem_terms(&file.path);
            let res = terms.iter().filter(|w| resolution(w)).collect::<Vec<_>>();
            if !res.is_empty()
                && plan
                    .quality
                    .iter()
                    .any(|q| resolution(q) && !res.contains(&q))
            {
                continue;
            }
            let code = if plan.movie {
                if !after_name(&terms, &plan.names).is_some_and(release_tail) {
                    continue;
                }
                (0, 0)
            } else if let Scope::Episode(_) = plan.scope {
                let matched = file_code(meta, &file.path, &plan.names);
                let code = *plan.codes.first().unwrap_or(&(0, 0));
                let alternate = words(&plan.query).last().and_then(|w| pair(w)) != Some(code);
                if !(alternate && indexer::exact_episode(&terms.join(" "), &plan.query))
                    && matched != Some(code)
                {
                    continue;
                }
                code
            } else {
                let Some(code) = file_code(meta, &file.path, &plan.names) else {
                    continue;
                };
                if !plan.ids.is_empty() && !plan.codes.contains(&code) {
                    continue;
                }
                code
            };
            let score = (
                plan.quality.iter().filter(|q| terms.contains(q)).count(),
                file.length,
                Reverse(index),
            );
            let current = best.entry(code).or_insert(score);
            *current = (*current).max(score);
        }
        let mut files: Vec<_> = best.into_values().map(|(_, _, Reverse(i))| i).collect();
        files.sort_unstable();
        files
    }
}

pub fn episode_tags(tag: &str, meta: &Meta, selected: &[usize], library: &Library) -> Vec<Id> {
    let Ok(ids) = serde_json::from_str::<Vec<Id>>(tag) else {
        return vec![];
    };
    let Some(&(id, _)) = ids.first() else {
        return vec![];
    };
    let Some(show) = library.show(id) else {
        return vec![];
    };
    if ids.iter().any(|(s, _)| *s != id) {
        return vec![];
    }
    let allowed = ids.into_iter().collect::<BTreeSet<_>>();
    let mut lookup = BTreeMap::new();
    for ep in &show.episodes {
        if let Some(n) = ep.number {
            lookup
                .entry((ep.season, n))
                .and_modify(|slot| *slot = None)
                .or_insert(Some((id, ep.id)));
        }
    }
    let mut names = vec![words(&show.name)];
    if let Some(alias) = library.aliases.get(&id) {
        names.push(words(alias));
    }
    names.retain(|n| !n.is_empty());
    let mut marked = BTreeSet::new();
    for i in selected {
        let Some(file) = meta.files.get(*i) else {
            continue;
        };
        if file.length > 0
            && video(&file.path)
            && let Some(code) = file_code(meta, &file.path, &names)
            && let Some(Some(pair)) = lookup.get(&code)
            && allowed.contains(pair)
        {
            marked.insert(*pair);
        }
    }
    marked.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Store,
        integrations::{Event, msg},
    };
    use tv_time_core::{Episode, Show};
    use tv_time_engine::File;

    fn fixture(scope: Scope) -> (tempfile::TempDir, App) {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().into()));
        app.library.merge(Show {
            id: 7,
            name: "Test Bay".into(),
            episodes: [(1, 1, 11), (1, 2, 12), (2, 1, 21)]
                .into_iter()
                .map(|(season, n, id)| Episode {
                    id,
                    season,
                    number: Some(n),
                    airs: None,
                    title: format!("Chapter {id}"),
                    special: false,
                    marks: Default::default(),
                })
                .collect(),
        });
        // Only build the search state. No external searches are executed.
        let _ = app.update(msg(Event::Find(7, scope)));
        app.services.searching = false;
        (dir, app)
    }

    fn hit(title: &str, seeds: u64) -> indexer::Candidate {
        indexer::Candidate {
            title: title.into(),
            bytes: 500_000_000,
            seeds,
            magnet: format!("magnet:?xt=urn:btih:{seeds:040x}&tr=https://tracker.invalid/secret"),
            ..Default::default()
        }
    }

    fn metadata(name: &str, files: &[&str]) -> Meta {
        Meta {
            v2: None,
            hash: [0; 20],
            name: name.into(),
            files: files
                .iter()
                .enumerate()
                .map(|(i, path)| File {
                    path: path.into(),
                    length: 10 + i as u64,
                    offset: 0,
                })
                .collect(),
            piece_length: 1,
            pieces: vec![],
            total: 1,
            trackers: vec![],
            private: false,
            info: vec![],
        }
    }

    #[test]
    fn automatic_rank_respects_quality_scope_seeds_and_manual_index() {
        let (_dir, mut app) = fixture(Scope::Episode(12));
        app.services.finder.as_mut().unwrap().quality = "1080p";
        app.services.source.exclude = "dubbed".into();
        app.services.results = vec![
            hit("Test Bay S01E02 720p", 300),
            hit("Test Bay 1x02 1080p", 200),
            hit("Test Bay S01E02 1080p web", 4),
            hit("Test Bay S01E02 1080p proper", 8),
            hit("Test Bay S01E02 1080p dubbed", 999),
            hit("Test Bay S01E02 1080p", 0),
            hit("Test Bay S01E02-E03 1080p", 900),
            hit("Test Bay Nights S01E02 1080p", 800),
        ];
        let matches = candidates(&app, None).unwrap();
        assert_eq!(
            matches.iter().map(|c| c.hit.seeds).collect::<Vec<_>>(),
            [8, 4, 200]
        );
        assert_eq!(matches[0].tag, "[[7,12]]");
        let chosen = candidates(&app, Some(0)).unwrap();
        assert_eq!(chosen.len(), 1);
        assert_eq!(chosen[0].title, "Test Bay S01E02 720p");
        assert!(candidates(&app, Some(90)).is_err());
        app.services.searching = true;
        assert!(candidates(&app, Some(0)).is_err());
    }

    #[test]
    fn packs_link_only_the_selected_matching_episodes() {
        let (_dir, mut app) = fixture(Scope::Season(1));
        app.services.results = vec![
            hit("Test Bay S02 Complete", 99),
            hit("Test Bay S01E02", 21),
            hit("Test Bay S01 Complete", 40),
        ];
        let c = candidates(&app, None).unwrap().remove(0);
        let meta = metadata(
            "Test Bay S01 Complete",
            &[
                "Test Bay S01 Complete/Test.Bay.S01E01.mp4",
                "Test Bay S01 Complete/Season 1/E02 - Dawn.mkv",
                "Test Bay S01 Complete/Test.Bay.S02E01.MKV",
                "Test Bay S01 Complete/Samples/Test.Bay.S01E02.mp4",
                "Test Bay S01 Complete/Test.Bay.S01E01.mkv.exe",
                "Test Bay S01 Complete/Other.Show.S01E02.mkv",
                "Test Bay S01 Complete/Test.Bay.S01E02-E03.mkv",
                "Test Bay S01 Complete/Test.Bay.S01E02.ass",
                "Test Bay S01 Complete/Test.Bay.S01E01.mkv",
                "../Test.Bay.S01E02.mkv",
            ],
        );
        assert_eq!(c.select(&meta), [1, 8]);
        assert_eq!(
            episode_tags(
                &c.tag,
                &meta,
                &[1, 1, 2, 3, 4, 5, 6, 7, 9, 90],
                &app.library
            ),
            [(7, 12)]
        );
        assert_eq!(
            episode_tags(&c.tag, &meta, &[1, 8], &app.library),
            [(7, 11), (7, 12)]
        );
        assert!(episode_tags("broken", &meta, &[1], &app.library).is_empty());
        let duplicate = Episode {
            id: 99,
            ..app.library.shows[0].episodes[1].clone()
        };
        app.library.shows[0].episodes.push(duplicate);
        assert!(episode_tags(&c.tag, &meta, &[1], &app.library).is_empty());
    }

    #[test]
    fn show_and_movie_scope_do_not_guess_or_mark_unrelated_files() {
        let (_dir, mut app) = fixture(Scope::Show);
        app.services.results = vec![hit("Test Bay Complete", 7)];
        let c = candidates(&app, None).unwrap().remove(0);
        let m = metadata(
            "Test Bay Complete",
            &[
                "S01E01.mkv",
                "Season 2/01.mkv",
                "S03E01.mkv",
                "Bonus/Trailer.mp4",
            ],
        );
        assert_eq!(c.select(&m), [0, 1]);
        assert_eq!(episode_tags(&c.tag, &m, &[1], &app.library), [(7, 21)]);
        assert!(
            c.select(&metadata("Unknown", &["video.mp4", "file.exe"]))
                .is_empty()
        );
        app.services.title_finder("Test Bay".into());
        app.services.results = vec![hit("Test Bay (2026) 1080p", 8)];
        let movie = candidates(&app, None).unwrap().remove(0);
        assert_eq!(movie.tag, "[]");
        let m = metadata(
            "Test Bay",
            &[
                "Test Bay 2026.mp4",
                "Test Bay 2026.mkv",
                "Test Bay 2026 sample.mp4",
                "Test Bay 2026.exe",
            ],
        );
        assert_eq!(movie.select(&m), [1]);
        assert!(episode_tags(&movie.tag, &m, &[1], &app.library).is_empty());
    }

    #[test]
    fn discovery_series_uses_pack_selection_without_inventing_library_ids() {
        let (_dir, mut app) = fixture(Scope::Show);
        let _ = app.update(crate::Msg::FindSeries("Test Bay".into()));
        app.services.searching = false;
        app.services.results = vec![hit("Test Bay S01-S02 Complete", 10)];
        let c = candidates(&app, None).unwrap().remove(0);
        let pack = metadata(
            "Test Bay S01-S02 Complete",
            &[
                "Season 1/E01.mkv",
                "Season 2/E02.mkv",
                "Test Bay S03E03-04.mp4",
            ],
        );
        assert_eq!(c.select(&pack), [0, 1]);
        assert_eq!(c.tag, "[]");
        let unrelated = metadata("Test Bay Nights Complete", &["S01E01.mp4"]);
        assert!(c.select(&unrelated).is_empty());
        assert!(episode_tags("[[7,11]]", &unrelated, &[0], &app.library).is_empty());
    }

    #[test]
    fn standalone_catalog_exact_match_precedes_copies_but_obeys_filters() {
        let (_dir, mut app) = fixture(Scope::Show);
        let _ = app.service(crate::integrations::Event::FindFile);
        app.services.term = "Test Bay".into();
        let mut catalog = hit("Test Bay", 0);
        catalog.origin = Some(Engine::FreeFilms);
        catalog.torrent = "https://webtorrent.io/torrents/fixture.torrent".into();
        catalog.bytes = 0;
        let mut copy = hit("Test Bay 1080p", 111);
        copy.origin = Some(Engine::Nyaa);
        app.services.results = vec![copy, catalog];
        let matches = candidates(&app, None).unwrap();
        assert_eq!(matches[0].hit.origin, Some(Engine::FreeFilms));
        assert_eq!(matches[0].tag, "[]");
        app.services.source.min_seeds = 1;
        assert_eq!(candidates(&app, None).unwrap().len(), 1);
        app.services.source.min_seeds = 0;
        app.services.results[1].magnet.clear();
        assert_eq!(candidates(&app, None).unwrap().len(), 1);
    }

    #[tokio::test]
    async fn no_private_magnet_cache_or_debug_disclosure() {
        let (_dir, mut app) = fixture(Scope::Episode(11));
        let mut public = hit("Test Bay S01E01", 5);
        public.origin = Some(Engine::Nyaa);
        app.services.results = vec![hit("Test Bay S01E01", 7), public];
        let matches = candidates(&app, None).unwrap();
        assert!(!format!("{matches:?}").contains("secret"));
        assert!(matches!(
            matches[0].source().await.unwrap(),
            Source::PrivateMagnet(_)
        ));
        assert!(matches!(
            matches[1].source().await.unwrap(),
            Source::Magnet(_)
        ));
    }

    #[tokio::test]
    async fn direct_enclosure_is_pinned_and_hash_checked() {
        use wiremock::{
            Mock, MockServer, ResponseTemplate,
            matchers::{method, path},
        };
        let server = MockServer::start().await;
        let addr = *server.address();
        let data =
            b"d4:infod6:lengthi1e4:name1:x12:piece lengthi16384e6:pieces20:01234567890123456789ee"
                .to_vec();
        let hash = Input::File(data.clone()).hash().unwrap();
        Mock::given(method("GET"))
            .and(path("/file"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(data.clone()))
            .expect(2)
            .mount(&server)
            .await;
        let (_dir, mut app) = fixture(Scope::Episode(11));
        app.services.source.url = format!("{}/api", server.uri());
        app.services.results = vec![indexer::Candidate {
            torrent: format!("{}/file", server.uri()),
            feed_peer: Some(addr),
            magnet: format!("magnet:?xt=urn:btih:{hash}"),
            ..hit("Test Bay S01E01", 4)
        }];
        let c = candidates(&app, None).unwrap().remove(0);
        assert!(matches!(c.source().await.unwrap(),Source::PrivateTorrent(file) if file==data));
        app.services.results[0].magnet = format!("magnet:?xt=urn:btih:{:040x}", 2);
        assert!(candidates(&app, None).unwrap()[0].source().await.is_err());
    }
}
