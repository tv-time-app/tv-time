use super::*;
use serde_json::{Value, json};
use tv_time_core::{Episode, Library, Marks};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path, query_param},
};

fn api(server: &MockServer) -> Api {
    let mut api = Api::new("fixture", None).unwrap();
    api.trakt = server.uri();
    api.maze = server.uri();
    api
}
async fn get(server: &MockServer, route: &str, response: Value) {
    Mock::given(method("GET"))
        .and(path(route))
        .respond_with(ResponseTemplate::new(200).set_body_json(response))
        .expect(1)
        .mount(server)
        .await
}
fn saved(dir: &tempfile::TempDir) -> App {
    let mut app = App::with_store(Store::at(dir.path().to_owned()));
    app.services.client_id = "fixture".into();
    app.library.merge(Show {
        id: 2,
        name: "Tides".into(),
        episodes: vec![Episode {
            id: 93,
            title: "First".into(),
            airs: None,
            season: 1,
            number: Some(1),
            special: false,
            marks: Marks {
                watched_at: Some(Utc::now()),
                downloaded: true,
            },
        }],
    });
    app
}
#[tokio::test]
async fn refresh_keeps_local_marks_and_failed_schedules_and_persists_only_completed_checks() {
    let server = MockServer::start().await;
    Mock::given(path("/shows/2/episodes")).and(query_param("specials","1")).respond_with(ResponseTemplate::new(200).set_body_json(json!([
        {"id":93,"name":"New title","season":1,"number":1,"type":"regular","airstamp":"2026-03-02T10:00:00Z"},
        {"id":94,"name":"Finale","season":1,"number":2,"type":"regular","airstamp":null}
    ]))).expect(1).mount(&server).await;
    Mock::given(path("/shows/3/episodes"))
        .respond_with(ResponseTemplate::new(429))
        .expect(1)
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let mut app = saved(&dir);
    app.library.merge(Show {
        id: 3,
        name: "Rerun".into(),
        episodes: app.library.show(2).unwrap().episodes.clone(),
    });
    let _ = app.metadata_event(Event::Auto(true));
    assert!(app.metadata.refreshing);
    let batch = refresh(api(&server), vec![(2, "Tides".into()), (3, "Rerun".into())]).await;
    let _ = app.metadata_event(Event::Batch(
        app.metadata.generation,
        app.services.revision,
        batch.clone(),
    ));
    let updated = app.library.show(2).unwrap();
    assert_eq!(updated.episodes.len(), 2);
    assert_eq!(updated.episodes[0].title, "New title");
    assert!(updated.episodes[0].marks.downloaded && updated.episodes[0].marks.watched_at.is_some());
    assert_eq!(app.library.show(3).unwrap().episodes[0].title, "First");
    assert!(!app.metadata.refreshing && app.metadata.status.contains("1 failed"));
    let revision = app.services.revision;
    let _ = app.metadata_event(Event::RefreshAll);
    let _ = app.metadata_event(Event::Batch(app.metadata.generation, revision, batch));
    assert_eq!(app.services.revision, revision);
    drop(app);
    let reloaded = saved_store(&dir);
    assert!(reloaded.metadata.auto);
    let now = Utc::now().timestamp();
    assert!(!reloaded.metadata.due(2, now + INTERVAL - 60));
    assert!(reloaded.metadata.due(2, now + INTERVAL));
    assert!(!reloaded.metadata.due(3, now + 300));
    assert!(reloaded.metadata.due(3, now + 1800));
    assert_eq!(reloaded.library.show(2).unwrap().episodes.len(), 2);
}
fn saved_store(dir: &tempfile::TempDir) -> App {
    App::with_store(Store::at(dir.path().to_owned()))
}
#[test]
fn stale_batches_never_overwrite_edited_or_removed_shows() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = saved(&dir);
    let _ = app.metadata_event(Event::Tick);
    assert!(!app.metadata.refreshing);
    let _ = app.metadata_event(Event::RefreshAll);
    let epoch = app.metadata.generation;
    let rev = app.services.revision;
    let mut incoming = app.library.show(2).unwrap().clone();
    incoming.name = "Renamed".into();
    let _ = app.metadata_event(Event::RefreshAll);
    let _ = app.metadata_event(Event::Batch(epoch, rev, vec![(2, Ok(incoming.clone()))]));
    assert_eq!(app.library.show(2).unwrap().name, "Tides");
    let _ = app.metadata_event(Event::RefreshAll);
    assert!(app.commit(|lib| lib.shows.clear()));
    let _ = app.metadata_event(Event::Batch(
        app.metadata.generation,
        rev,
        vec![(2, Ok(incoming))],
    ));
    assert!(app.library.shows.is_empty() && !app.metadata.refreshing);
}
#[tokio::test]
async fn keyless_tvmaze_details_have_cast_runtime_and_offline_cache() {
    let server = MockServer::start().await;
    let mut api = api(&server);
    api.id.clear();
    Mock::given(path("/shows/2"))
        .and(query_param("embed", "cast"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
          "id":2,"name":"Tides","summary":"<p>A <b>new</b> &amp; old tide</p>","averageRuntime":37,
          "rating":{"average":8.2},"genres":["Drama"],"network":{"name":"North"},
          "_embedded":{"cast":[{"person":{"name":"Robin"}}]}
        })))
        .expect(1)
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let get = || catalog::details(&api, dir.path(), 2, None, Language::Original);
    let item = get().await.unwrap();
    assert_eq!(item.summary, "A new & old tide");
    assert_eq!(item.runtime, Some(37));
    assert!(
        item.facts.contains("37 min")
            && item.facts.contains("Drama")
            && item.facts.contains("8.2/10")
    );
    assert_eq!(get().await.unwrap().cast, "Robin");
    let mut app = saved(&dir);
    app.selection = Some(2);
    let _ = app.metadata_event(Event::Details(2));
    let _ = app.metadata_event(Event::Received(app.metadata.detail_generation, 2, Ok(item)));
    assert_eq!(app.metadata.runtime(2), Some(37));
    drop(app);
    assert_eq!(saved_store(&dir).metadata.runtime(2), Some(37));
}
#[tokio::test]
async fn translated_catalog_details_keep_original_identity_and_fallback() {
    let server = MockServer::start().await;
    let api = api(&server);
    let id = migration::TRAKT_BASE + 5;
    get(
        &server,
        "/shows/5",
        json!({"ids":{"trakt":5},"title":"Tides","runtime":43,"overview":"Waves"}),
    )
    .await;
    get(
        &server,
        "/shows/5/people",
        json!({"cast":[{"person":{"name":"Alex"}}]}),
    )
    .await;
    Mock::given(path("/shows/5/translations")).and(query_param("language","ar")).respond_with(ResponseTemplate::new(200).set_body_json(json!([
        {"language":"de","title":"Wellen"},{"language":"ar","title":"المد والجزر","overview":"أمواج"}
    ]))).expect(1).mount(&server).await;
    let dir = tempfile::tempdir().unwrap();
    let details = catalog::details(&api, dir.path(), id, None, Language::Arabic)
        .await
        .unwrap();
    assert_eq!(details.title, "المد والجزر");
    assert_eq!(details.summary, "أمواج");
    assert_eq!(details.cast, "Alex");
    assert!(details.note.is_empty());
    get(&server, "/shows/2", json!({"id":2,"name":"Tides"})).await;
    get(
        &server,
        "/search/tvdb/8",
        json!([{"show":{"ids":{"trakt":4,"tvdb":99}}}]),
    )
    .await;
    let untranslated = catalog::details(&api, dir.path(), 2, Some(8), Language::French)
        .await
        .unwrap();
    assert_eq!(untranslated.title, "Tides");
    assert!(!untranslated.note.is_empty());
}
#[tokio::test]
async fn trending_reuses_tvdb_and_deduplicates_for_a_day() {
    let server = MockServer::start().await;
    let api = api(&server);
    let dir = tempfile::tempdir().unwrap();
    get(&server,"/shows/trending",json!([
        {"show":{"ids":{"trakt":5,"tvdb":72},"title":"Tides","images":{"poster":["malformed.example/test"]}}},
        {"show":{"ids":{"trakt":5,"tvdb":72},"title":"Tides"}},
        {"show":{"ids":{"trakt":6},"title":"Storm"}},
        {"show":{"ids":{"trakt":0},"title":"Invalid"}}
    ])).await;
    let hits = catalog::trending(&api, dir.path(), 1, None).await.unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].id, migration::TRAKT_BASE + 5);
    assert!(hits[0].poster().is_none());
    let mut library = Library::default();
    library.merge(Show {
        id: 2,
        name: "Tides".into(),
        episodes: vec![],
    });
    library.tvdb.insert(2, 72);
    assert_eq!(hits[0].saved_id(&library), Some(2));
    assert_eq!(
        catalog::trending(&api, dir.path(), 1, None)
            .await
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
#[ignore = "Queries TVmaze for one public show using an empty temporary folder."]
async fn live_public_details() {
    let dir = tempfile::tempdir().unwrap();
    let api = Api::new("", None).unwrap();
    let details = catalog::details(&api, dir.path(), 768, Some(79257), Language::Original)
        .await
        .unwrap();
    assert!(!details.title.is_empty() && !details.facts.is_empty() && !details.summary.is_empty());
}

#[tokio::test]
async fn overlapping_delta_indexes_only_skip_confirmed_unchanged_shows() {
    let server = MockServer::start().await;
    let api = api(&server);
    let yesterday = Utc::now().date_naive().pred_opt().unwrap();
    let base = migration::TRAKT_BASE;
    get(&server, "/updates/shows", json!({"5": 123})).await;
    get(
        &server,
        &format!("/shows/updates/id/{yesterday}"),
        json!([7]),
    )
    .await;
    let skip = unchanged(api, vec![5, 6, base + 7, base + 8]).await;
    assert_eq!(skip, HashSet::from([6, base + 8]));
}

#[test]
fn language_changes_invalidate_in_flight_details_and_trending_has_a_keyless_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = saved(&dir);
    app.selection = Some(2);
    let _ = app.metadata_event(Event::Details(2));
    let old = app.metadata.detail_generation;
    let _ = app.metadata_event(Event::Language(Language::Arabic));
    assert_ne!(app.metadata.detail_generation, old);
    let _ = app.metadata_event(Event::Received(old, 2, Ok(Details::default())));
    assert!(app.metadata.loading && app.metadata.details(2).is_none());
    app.services.client_id.clear();
    let _ = app.metadata_event(Event::Trending);
    assert!(app.pending && !app.metadata.trending && app.page == crate::Page::Discover);
    drop(app);
    assert_eq!(saved_store(&dir).metadata.language, Language::Arabic);
}

#[tokio::test]
async fn translated_details_remain_readable_when_catalog_goes_offline() {
    let server = MockServer::start().await;
    let api = api(&server);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("details-2-ar.json");
    let item = Details {
        title: "المد والجزر".into(),
        summary: "أمواج".into(),
        ..Default::default()
    };
    write(&path, &(item, i64::MIN)).unwrap();
    let cached = catalog::details(&api, dir.path(), 2, Some(8), Language::Arabic)
        .await
        .unwrap();
    assert_eq!(cached.title, "المد والجزر");
    assert!(cached.note.contains("saved"));
}

#[tokio::test]
async fn trending_pages_use_genre_slugs_and_cache_each_scope_separately() {
    let server = MockServer::start().await;
    let api = api(&server);
    let dir = tempfile::tempdir().unwrap();
    // Simulate a fresh legacy cache from before genre support.
    write(
        &dir.path().join("trending.json"),
        &(Vec::<Hit>::new(), Utc::now().timestamp()),
    )
    .unwrap();
    for (page, genre, title) in [
        ("1", "science-fiction", "Planet"),
        ("2", "science-fiction", "Moon"),
        ("1", "drama", "River"),
    ] {
        let response = json!([{"show":{"ids":{"trakt":12},"title":title,"genres":[genre]}}]);
        Mock::given(method("GET"))
            .and(path("/shows/trending"))
            .and(query_param("page", page))
            .and(query_param("limit", "24"))
            .and(query_param("extended", "full,images"))
            .and(query_param("genres", genre))
            .respond_with(ResponseTemplate::new(200).set_body_json(response))
            .expect(1)
            .mount(&server)
            .await;
    }
    for (page, genre, title) in [
        (1, "Science-Fiction", "Planet"),
        (2, "Sci Fi", "Moon"),
        (1, "Drama", "River"),
        (1, "sci-fi", "Planet"),
        (2, "science fiction", "Moon"),
        (1, " DRAMA ", "River"),
    ] {
        let hits = catalog::trending(&api, dir.path(), page, Some(genre))
            .await
            .unwrap();
        assert_eq!(hits[0].name, title);
        assert_eq!(
            hits[0].genres[0],
            if title == "River" {
                "drama"
            } else {
                "science-fiction"
            }
        );
    }
}

#[tokio::test]
async fn trending_stops_on_empty_pages_and_retries_failed_requests() {
    let server = MockServer::start().await;
    let api = api(&server);
    let dir = tempfile::tempdir().unwrap();
    let page = || catalog::trending(&api, dir.path(), 3, None);
    Mock::given(path("/shows/trending"))
        .and(query_param("page", "3"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    assert!(page().await.is_err());
    Mock::given(path("/shows/trending"))
        .and(query_param("page", "3"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(1)
        .mount(&server)
        .await;
    assert!(page().await.unwrap().is_empty());
    assert!(page().await.unwrap().is_empty());
    assert!(catalog::trending(&api, dir.path(), 0, None).await.is_err());
    assert!(
        catalog::trending(&api, dir.path(), 1, Some("../drama"))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn trending_rechecks_after_one_day() {
    let server = MockServer::start().await;
    let api = api(&server);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("trending-v2-1-drama.json");
    let stale = Utc::now().timestamp() - 86_400;
    write(&path, &(Vec::<Hit>::new(), stale)).unwrap();
    get(
        &server,
        "/shows/trending",
        json!([{"show":{"ids":{"trakt":90},"title":"Night","genres":["drama"]}}]),
    )
    .await;
    let hits = catalog::trending(&api, dir.path(), 1, Some("Drama"))
        .await
        .unwrap();
    assert_eq!(hits[0].name, "Night");
}

#[tokio::test]
#[ignore = "Requires TV_TIME_TRAKT_CLIENT_ID. Reads public trending shows only."]
async fn live_public_trakt_trending_pages() {
    let key = std::env::var("TV_TIME_TRAKT_CLIENT_ID").expect("Supply a public Trakt client ID");
    let dir = tempfile::tempdir().unwrap();
    let read = |page| trending_page(key.clone(), dir.path().into(), page, Some("Drama".into()));
    let first = read(1).await.unwrap();
    let second = read(2).await.unwrap();
    assert!(first.len() <= 24 && !first.is_empty());
    assert!(second.len() <= 24 && !second.is_empty());
    let ids: HashSet<_> = first.iter().map(|show| show.id).collect();
    assert!(second.iter().any(|show| !ids.contains(&show.id)));
    assert!(
        first
            .iter()
            .chain(&second)
            .all(|hit| hit.genres.iter().any(|g| g.eq_ignore_ascii_case("drama")))
    );
}
