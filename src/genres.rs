//! Device-local genre index. Only provider IDs and public genre names are
//! persisted. The index is disposable and independent of library backups.
use crate::{Msg, Store, migration::TRAKT_BASE, trakt::Api};
use iced::{Task, futures::SinkExt, stream};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    time::Duration,
};
use tokio::time::Instant;
use tv_time_core::Library;

const CACHE: &str = "genres-v1.json";

type Index = BTreeMap<u64, Vec<String>>;

#[derive(Default)]
pub struct Genres {
    values: Index,
    loading: bool,
    retry_after: [Option<Instant>; 2],
}

#[derive(Clone)]
pub enum Event {
    Matches(Index),
    Done([Option<Instant>; 2]),
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Matches(rows) => write!(f, "Genre metadata ({} shows)", rows.len()),
            Self::Done(_) => f.write_str("Genre lookup finished"),
        }
    }
}

impl Genres {
    pub fn load(store: Option<&Store>) -> Self {
        let values = store
            .and_then(|s| fs::read(s.dir.join(CACHE)).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            values,
            ..Self::default()
        }
    }

    pub fn loading(&self) -> bool {
        self.loading
    }

    /// A provider-confirmed empty list differs from an unresolved show.
    pub fn get(&self, id: u64) -> Option<&[String]> {
        self.values.get(&id).map(Vec::as_slice)
    }

    fn save(&self, store: Option<&Store>) {
        let Some(store) = store else { return };
        // Failed writes leave the last checkpoint usable. Continue in memory.
        if let Ok(bytes) = serde_json::to_vec(&self.values)
            && let Ok(mut file) = tempfile::NamedTempFile::new_in(&store.dir)
            && file.write_all(&bytes).is_ok()
        {
            let _ = file.persist(store.dir.join(CACHE));
        }
    }

    pub fn remember(&mut self, id: u64, genres: Vec<String>, store: Option<&Store>) {
        // Abbreviated discovery results may omit genres entirely.
        if !genres.is_empty() && self.values.get(&id) != Some(&genres) {
            self.values.insert(id, genres);
            self.save(store);
        }
    }

    pub fn update(&mut self, event: Event, store: Option<&Store>) {
        match event {
            Event::Matches(rows) => {
                for (id, genres) in rows {
                    // Preserve a newly saved discovery result during a scan.
                    self.values.entry(id).or_insert(genres);
                }
                self.save(store);
            }
            Event::Done(deadlines) => {
                self.retry_after = deadlines;
                self.loading = false;
            }
        }
    }

    pub fn task(&mut self, library: &Library, store: Option<&Store>, client_id: &str) -> Task<Msg> {
        if self.loading || store.is_none() {
            return Task::none();
        }
        let Ok(api) = Api::new(client_id, None) else {
            return Task::none();
        };
        self.start(library, api)
    }

    fn start(&mut self, library: &Library, api: Api) -> Task<Msg> {
        let mut retry = self.retry_after;
        let ids: BTreeSet<_> = library
            .shows
            .iter()
            .map(|s| s.id)
            .filter(|&id| {
                let provider = usize::from(id >= TRAKT_BASE);
                id != 0
                    && id != TRAKT_BASE
                    && id < TRAKT_BASE * 2
                    && (provider == 0 || !api.id.is_empty())
                    && retry[provider].is_none_or(|t| t <= Instant::now())
                    && !self.values.contains_key(&id)
            })
            .collect();
        if ids.is_empty() {
            return Task::none();
        }
        self.loading = true;
        Task::run(
            stream::channel(2, async move |mut sender| {
                let mut rows = Index::new();
                let mut next = [Instant::now(); 2];
                let mut failures = [0u8; 2];
                let mut first = true;
                for id in ids {
                    let provider = usize::from(id >= TRAKT_BASE);
                    if failures[provider] >= 2
                        || retry[provider].is_some_and(|t| t > Instant::now())
                    {
                        continue;
                    }
                    // Space starts, not completions. Leave capacity for user searches.
                    tokio::time::sleep_until(next[provider]).await;
                    next[provider] = Instant::now() + Duration::from_millis([950, 300][provider]);
                    match fetch(&api, id).await {
                        Lookup::Found(genres) => {
                            failures[provider] = 0;
                            rows.insert(id, genres);
                            if first || rows.len() >= 5 {
                                first = false;
                                if sender
                                    .send(Event::Matches(std::mem::take(&mut rows)))
                                    .await
                                    .is_err()
                                {
                                    return;
                                }
                            }
                        }
                        Lookup::Unavailable => failures[provider] += 1,
                        Lookup::Limited(delay) => retry[provider] = Some(Instant::now() + delay),
                        Lookup::Missing => {}
                    }
                }
                if !rows.is_empty() {
                    let _ = sender.send(Event::Matches(rows)).await;
                }
                let _ = sender.send(Event::Done(retry)).await;
            }),
            Msg::Genres,
        )
    }
}

enum Lookup {
    Found(Vec<String>),
    Missing,
    Limited(Duration),
    Unavailable,
}

#[derive(Deserialize)]
struct Record {
    id: Option<u64>,
    ids: Option<TraktId>,
    genres: Vec<String>,
}
#[derive(Deserialize)]
struct TraktId {
    trakt: u64,
}

async fn fetch(api: &Api, id: u64) -> Lookup {
    let trakt = id.checked_sub(TRAKT_BASE);
    let request = if let Some(tid) = trakt {
        let Ok(req) = api.request(&format!("/shows/{tid}?extended=full"), None) else {
            return Lookup::Unavailable;
        };
        req
    } else {
        api.http.get(format!("{}/shows/{id}", api.maze))
    };
    let Ok(response) = request.timeout(Duration::from_secs(10)).send().await else {
        return Lookup::Unavailable;
    };
    match response.status().as_u16() {
        200 => {}
        429 => {
            let seconds = response
                .headers()
                .get("Retry-After")
                .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
                .unwrap_or(60);
            return Lookup::Limited(Duration::from_secs(seconds.clamp(1, 86_400)));
        }
        404 | 410 => return Lookup::Missing,
        _ => return Lookup::Unavailable,
    }
    let Ok(data) = response.json::<Record>().await else {
        return Lookup::Missing;
    };
    let matches = match trakt {
        Some(tid) => data.ids.is_some_and(|v| v.trakt == tid),
        None => data.id == Some(id),
    };
    if matches {
        Lookup::Found(data.genres)
    } else {
        Lookup::Missing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::StreamExt;
    use iced_test::runtime::{Action, task::into_stream};
    use tv_time_core::Show;

    fn library(ids: impl IntoIterator<Item = u64>) -> Library {
        Library {
            shows: ids
                .into_iter()
                .map(|id| Show {
                    id,
                    name: String::new(),
                    episodes: vec![],
                })
                .collect(),
            ..Library::default()
        }
    }

    async fn finish(index: &mut Genres, task: Task<Msg>, store: &Store) {
        if let Some(mut stream) = into_stream(task) {
            while let Some(action) = stream.next().await {
                if let Action::Output(Msg::Genres(event)) = action {
                    index.update(event, Some(store));
                }
            }
        }
        assert!(!index.loading());
    }

    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{header, path, query_param},
    };

    #[tokio::test]
    async fn independent_provider_ids_resume_offline_after_interruption() {
        let server = MockServer::start().await;
        let mut api = Api::new("public", None).unwrap();
        api.maze = server.uri();
        api.trakt = server.uri();
        Mock::given(path("/shows/89"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id":89,"genres":["Science-Fiction","Drama"]
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(path("/shows/90"))
            .and(|request: &wiremock::Request| !request.headers.contains_key("trakt-api-key"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id":90,"genres":["Western"]
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(path("/shows/90"))
            .and(query_param("extended", "full"))
            .and(header("trakt-api-key", "public"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ids":{"trakt":90},"genres":["sci-fi","drama"]
            })))
            .expect(1)
            .mount(&server)
            .await;
        let dir = tempfile::tempdir().unwrap();
        let (store, _) = Store::at(dir.path().to_owned()).unwrap();
        let lib = library([89, 89, 90, TRAKT_BASE + 90]);
        let mut first = Genres::default();
        let mut stream = into_stream(first.start(&lib, api.clone())).unwrap();
        assert!(first.loading());
        assert_eq!(first.task(&lib, Some(&store), "public").units(), 0);
        if let Some(Action::Output(Msg::Genres(event))) = stream.next().await {
            first.update(event, Some(&store));
        }
        drop(stream);
        let mut second = Genres::load(Some(&store));
        assert_eq!(second.get(89).unwrap(), ["Science-Fiction", "Drama"]);
        assert!(second.get(TRAKT_BASE + 90).is_none());
        let resumed = second.start(&lib, api);
        finish(&mut second, resumed, &store).await;
        let mut offline = Genres::load(Some(&store));
        assert_eq!(offline.get(TRAKT_BASE + 90).unwrap(), ["sci-fi", "drama"]);
        assert_eq!(offline.get(90).unwrap(), ["Western"]);
        assert_eq!(offline.task(&lib, Some(&store), "public").units(), 0);
        assert_eq!(
            offline
                .task(&library([TRAKT_BASE + 50]), Some(&store), "")
                .units(),
            0
        );
        for request in server.received_requests().await.unwrap() {
            assert!(!request.headers.contains_key("authorization"));
            if request.url.path() == "/shows/89" {
                assert!(!request.headers.contains_key("trakt-api-key"));
            }
        }
    }

    #[tokio::test]
    async fn incorrect_identity_and_rate_limited_responses_are_never_cached() {
        let server = MockServer::start().await;
        let mut api = Api::new("public", None).unwrap();
        api.trakt = server.uri();
        Mock::given(path("/shows/1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ids":{"trakt":55},"genres":["history"]
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(path("/shows/2"))
            .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "30"))
            .expect(1)
            .mount(&server)
            .await;
        let dir = tempfile::tempdir().unwrap();
        let (store, _) = Store::at(dir.path().to_owned()).unwrap();
        let mut index = Genres::default();
        let ids = library([TRAKT_BASE + 1, TRAKT_BASE + 2, TRAKT_BASE + 3]);
        let task = index.start(&ids, api.clone());
        finish(&mut index, task, &store).await;
        assert!(index.values.is_empty());
        assert_eq!(index.start(&ids, api).units(), 0);
        assert_eq!(server.received_requests().await.unwrap().len(), 2);
    }

    #[test]
    fn malformed_cache_recovers_and_partial_results_do_not_clear_known_genres() {
        let dir = tempfile::tempdir().unwrap();
        let (store, _) = Store::at(dir.path().to_owned()).unwrap();
        fs::write(store.dir.join(CACHE), b"{").unwrap();
        let mut index = Genres::load(Some(&store));
        assert!(index.get(17).is_none());
        index.remember(17, vec!["Thriller".into()], Some(&store));
        index.remember(17, vec![], Some(&store));
        index.update(
            Event::Matches(Index::from([(17, vec!["drama".into()]), (18, vec![])])),
            Some(&store),
        );
        let result = Genres::load(Some(&store));
        assert_eq!(result.get(17).unwrap(), ["Thriller"]);
        assert!(result.get(18).unwrap().is_empty());
        assert!(!store.dir.join("library.json").exists());
    }

    #[tokio::test]
    #[ignore = "Read-only public metadata QA. Requires TV_TIME_GENRE_PROFILE, writes only to a new private temporary folder."]
    async fn live_genre_cache() {
        #[derive(Deserialize)]
        struct Profile {
            library: Saved,
        }
        #[derive(Deserialize)]
        struct Saved {
            shows: Vec<Id>,
        }
        #[derive(Deserialize)]
        struct Id {
            id: u64,
        }
        let source = std::path::PathBuf::from(
            std::env::var_os("TV_TIME_GENRE_PROFILE")
                .expect("Supply a read-only profile directory"),
        );
        let key = fs::read_to_string(source.join("trakt-client-id")).unwrap();
        let profile: Profile =
            serde_json::from_reader(fs::File::open(source.join("library.json")).unwrap()).unwrap();
        let lib = library(profile.library.shows.into_iter().map(|s| s.id));
        let mut builder = tempfile::Builder::new();
        builder.prefix("tv-time-genres-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let temp = builder.tempdir().unwrap().keep();
        let (store, _) = Store::at(temp.clone()).unwrap();
        println!(
            "Private scratch folder {}. Looking up {} shows.",
            temp.file_name().unwrap().to_string_lossy(),
            lib.shows.len()
        );
        let mut index = Genres::default();
        let task = index.task(&lib, Some(&store), key.trim());
        finish(&mut index, task, &store).await;
        let cached = Genres::load(Some(&store));
        assert_eq!(cached.values.len(), index.values.len());
        println!(
            "Matched {} of {} shows, {} with genres.",
            cached.values.len(),
            lib.shows.len(),
            cached.values.values().filter(|v| !v.is_empty()).count()
        );
        assert!(!cached.values.is_empty());
    }
}
