//! Season-level requests keep one request per season, never one per episode.
//! Titles are display-only and never replace provider IDs or local history.
use super::*;
use serde_json::Value;
use tv_time_core::Episode;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EpisodeText {
    pub title: String,
    pub summary: String,
    episode_id: Option<u64>,
}

#[derive(Default)]
pub(super) struct Localized {
    show: Option<u64>,
    pending: bool,
    seasons: BTreeMap<u32, BTreeMap<u32, EpisodeText>>,
}

impl Metadata {
    pub fn episode(&self, id: u64, ep: &Episode) -> Option<&EpisodeText> {
        if self.localized.show != Some(id) {
            return None;
        }
        let item = self.localized.seasons.get(&ep.season)?.get(&ep.number?)?;
        if id >= migration::TRAKT_BASE && item.episode_id.is_some_and(|raw| raw != ep.id) {
            return None;
        }
        Some(item)
    }
}

impl App {
    pub(super) fn translated_episodes(&mut self) -> Task<Msg> {
        let Some(id) = self.selection else {
            return Task::none();
        };
        let Some(show) = self.library.show(id) else {
            return Task::none();
        };
        let meta = &mut self.metadata;
        if meta.localized.pending
            || meta.language == Language::Original
            || self.services.client_id.trim().is_empty()
        {
            return Task::none();
        }
        let Some(season) = show
            .episodes
            .iter()
            .rev()
            .filter(|e| {
                self.season.is_none_or(|s| s == e.season)
                    && (!self.unwatched || e.marks.watched_at.is_none())
            })
            .take(self.limit)
            .find(|e| e.number.is_some() && !meta.localized.seasons.contains_key(&e.season))
            .map(|e| e.season)
        else {
            return Task::none();
        };
        let Some(store) = &self.store else {
            return Task::none();
        };
        let dir = store.dir.clone();
        let tvdb = self.library.tvdb.get(&id).copied();
        let (epoch, lang) = (meta.detail_generation, meta.language);
        let client_id = self.services.client_id.clone();
        meta.localized.pending = true;
        meta.localized.show = Some(id);
        Task::perform(
            async move {
                let api = Api::new(&client_id, None)?;
                season_text(&api, &dir, id, tvdb, season, lang).await
            },
            move |result| msg(Event::EpisodeRows(epoch, id, season, result)),
        )
    }

    pub(super) fn accept_episode_text(
        &mut self,
        epoch: u64,
        id: u64,
        season: u32,
        result: Outcome<BTreeMap<u32, EpisodeText>>,
    ) -> Task<Msg> {
        if self.metadata.detail_generation != epoch || self.selection != Some(id) {
            return Task::none();
        }
        self.metadata.localized.pending = false;
        match result {
            Ok(texts) => {
                self.metadata.localized.seasons.insert(season, texts);
                self.metadata.episode_status.clear();
                self.translated_episodes()
            }
            Err(e) => {
                self.metadata.episode_status = e;
                Task::none()
            }
        }
    }
}

async fn season_text(
    api: &Api,
    dir: &Path,
    id: u64,
    tvdb: Option<u64>,
    season: u32,
    lang: Language,
) -> Outcome<BTreeMap<u32, EpisodeText>> {
    let code = lang.code();
    let path = dir.join(format!("episodes-{id}-{season}-{code}.json"));
    let now = Utc::now().timestamp();
    let cache = catalog::cached::<BTreeMap<u32, EpisodeText>>(&path);
    if let Some((_, at)) = &cache
        && (0..INTERVAL).contains(&now.saturating_sub(*at))
    {
        return Ok(cache.unwrap().0);
    }
    let result = async {
        // Trakt documents season-local translations as a list per episode.
        // Query only the requested language, with full metadata for overviews.
        tokio::time::sleep(Duration::from_millis(400)).await;
        let tid = catalog::trakt_id(api, id, tvdb).await?;
        let rows = api
            .get(&format!(
                "/shows/{tid}/seasons/{season}?extended=full&translations={code}"
            ))
            .await?;
        parse(&rows, season, code)
    }
    .await;
    match result {
        Ok(items) => {
            let _ = write(&path, &(&items, now));
            Ok(items)
        }
        Err(e) => cache.map(|v| v.0).ok_or(e),
    }
}

fn parse(rows: &Value, season: u32, code: &str) -> Outcome<BTreeMap<u32, EpisodeText>> {
    let mut out = BTreeMap::new();
    let mut seen = HashSet::new();
    for row in rows
        .as_array()
        .ok_or("Invalid season translation response.")?
    {
        if row["season"].as_u64() != Some(season.into()) {
            continue;
        }
        let Some(n) = row["number"].as_u64().and_then(|n| u32::try_from(n).ok()) else {
            continue;
        };
        if !seen.insert(n) {
            out.remove(&n);
            continue;
        }
        let translation = row["translations"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|t| t["language"].as_str() == Some(code));
        if let Some(t) = translation {
            let text = EpisodeText {
                title: catalog::clean(t["title"].as_str().unwrap_or_default()),
                summary: catalog::clean(t["overview"].as_str().unwrap_or_default()),
                episode_id: row["ids"]["trakt"].as_u64(),
            };
            if !text.title.is_empty() || !text.summary.is_empty() {
                out.insert(n, text);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{path, query_param},
    };
    #[tokio::test]
    async fn season_requests_are_cached_and_never_replace_local_titles() {
        let server = MockServer::start().await;
        let mut api = Api::new("test", None).unwrap();
        api.trakt = server.uri();
        let dir = tempfile::tempdir().unwrap();
        Mock::given(path("/shows/5/seasons/1")).and(query_param("translations","fr"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"ids":{"trakt":93},"season":1,"number":1,"translations":[{"language":"en","title":"First"},{"language":"fr","title":"Début","overview":"<p>Bref</p>"}]},
                {"season":1,"number":2,"translations":[{"language":"de","title":"Falsch"}]},
                {"season":2,"number":3,"translations":[{"language":"fr","title":"Autre saison"}]}
            ]))).expect(1).mount(&server).await;
        let id = migration::TRAKT_BASE + 5;
        let read = || season_text(&api, dir.path(), id, None, 1, Language::French);
        assert_eq!(read().await.unwrap().len(), 1);
        let mut metadata = Metadata::default();
        metadata.localized.show = Some(id);
        metadata.localized.seasons.insert(1, read().await.unwrap());
        let mut ep = Episode {
            id: 93,
            season: 1,
            number: Some(1),
            title: "First".into(),
            airs: None,
            special: false,
            marks: Default::default(),
        };
        let translated = metadata.episode(id, &ep).unwrap();
        assert_eq!(translated.title, "Début");
        assert_eq!(translated.summary, "Bref");
        assert_eq!(ep.title, "First");
        ep.id += 1;
        assert!(metadata.episode(id, &ep).is_none());
    }
}

#[cfg(test)]
#[tokio::test]
#[ignore = "Requires TV_TIME_TRAKT_CLIENT_ID. Public catalogs only. No account access."]
async fn live_public_trakt_catalog() {
    let key = std::env::var("TV_TIME_TRAKT_CLIENT_ID").expect("Supply a public Trakt client ID");
    let api = Api::new(&key, None).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let id = migration::TRAKT_BASE + 1039;
    let hits = catalog::trending(&api, dir.path(), 1, None).await.unwrap();
    assert!(!hits.is_empty());
    let details = catalog::details(&api, dir.path(), id, Some(79257), Language::French)
        .await
        .unwrap();
    assert!(!details.title.is_empty() && !details.summary.is_empty());
    assert!(
        details.note.is_empty(),
        "Translation failed: {}",
        details.note
    );
    let rows = season_text(&api, dir.path(), id, Some(79257), 1, Language::French)
        .await
        .unwrap();
    assert!(
        rows.values().any(|t| !t.title.is_empty()),
        "No French episode titles in this season."
    );
}
