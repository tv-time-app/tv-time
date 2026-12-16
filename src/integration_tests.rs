use super::*;
use crate::{
    integrations::{Event, msg},
    trakt::{Api, Session},
    transfers::Job,
};
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{body_json, header, method, path, query_param},
};

fn session() -> Session {
    serde_json::from_value(json!({"client_id":"example","access_token":"test-session","refresh_token":"refresh","created_at":0,"expires_in":10})).unwrap()
}
fn mock_api(server: &MockServer) -> Api {
    let mut api = Api::new("example", Some(session())).unwrap();
    api.auth = server.uri();
    api.maze = server.uri();
    api.trakt = server.uri();
    api
}
async fn get(server: &MockServer, route: &str, value: Value) {
    Mock::given(method("GET"))
        .and(path(route))
        .respond_with(ResponseTemplate::new(200).set_body_json(value))
        .mount(server)
        .await;
}
async fn mock_catalog(server: &MockServer) {
    get(
        server,
        "/shows/100",
        json!({"ids":{"tvdb":200,"trakt":100}}),
    )
    .await;
    get(
        server,
        "/search/tvdb/200",
        json!([{"show":{"ids":{"tvdb":200,"trakt":100}}}]),
    )
    .await;
    get(
        server,
        "/shows/100/seasons",
        json!([{"number":1,"episodes":[
            {"number":1,"ids":{"trakt":101,"tvdb":201}},{"number":2,"ids":{"trakt":102,"tvdb":202}}
        ]}]),
    )
    .await;
    get(
        server,
        "/lookup/shows",
        json!({"id":300,"name":"Tides","externals":{"thetvdb":200}}),
    )
    .await;
    get(server,"/shows/300/episodes",json!([
        {"id":301,"name":"One","season":1,"number":1,"airstamp":"2020-02-01T00:00:00Z","type":"regular"},
        {"id":302,"name":"Two","season":1,"number":2,"airstamp":"2020-02-02T00:00:00Z","type":"regular"}
    ])).await;
}
fn assert_marks(l: &Library) {
    let eps = &l.show(300).unwrap().episodes;
    assert_eq!(
        eps[0].marks.watched_at.unwrap().timestamp_millis(),
        1680000000000
    );
    assert!(
        !eps[0].marks.downloaded && eps[1].marks.downloaded && eps[1].marks.watched_at.is_none()
    );
}
#[tokio::test]
async fn both_backup_generations_are_idempotent_and_rollback_is_readable() {
    let server = MockServer::start().await;
    mock_catalog(&server).await;
    let api = mock_api(&server);
    let legacy = json!({"series":{"200":[{"TVDB_ID":201,"watchedAt":1680000000000_i64},{"TVDB_ID":"202","downloaded":"1"}]}});
    let first = migration::import(&api, Library::default(), legacy.to_string().as_bytes())
        .await
        .unwrap();
    assert_marks(&first.library);
    let newer = json!({"settings":{"useTrakt_id":true,"password":"never-import-this"},"series":{"100":[{"alias":"The Tides","displaycalendar":0,"dlPath":"never-import-this"},{"TRAKT_ID":"101","watchedAt":"1680000000000"},{"TRAKT_ID":102,"downloaded":1},{"TRAKT_ID":1111,"downloaded":1}]}});
    let mut library = first.library;
    for _ in 0..2 {
        let result = migration::import(&api, library, newer.to_string().as_bytes())
            .await
            .unwrap();
        assert_eq!(result.issues.len(), 1);
        library = result.library;
        assert_marks(&library);
        assert_eq!(library.shows.len(), 1);
        assert!(library.hidden.contains(&300));
    }
    let dir = tempfile::tempdir().unwrap();
    let open = || Store::at(dir.path().into());
    let mut app = App::with_store(open());
    let _ = app.update(msg(Event::Ready(0, Ok(migration::Review::new(library)))));
    assert!(app.library.shows.is_empty());
    let _ = app.update(msg(Event::Apply(false)));
    assert_marks(&app.library);
    drop(app);
    let (store, lib) = open().unwrap();
    assert_marks(&lib);
    let saved = store.recovery(&lib).unwrap();
    let bytes = std::fs::read(saved).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("never-import-this"));
    assert_marks(&migration::native(&bytes).unwrap().library);
    assert_eq!(
        std::fs::read_dir(dir.path().join("Recovery"))
            .unwrap()
            .count(),
        2
    );
}
#[tokio::test]
async fn additive_sync_previews_both_directions_then_publishes_only_missing_marks() {
    let server = MockServer::start().await;
    mock_catalog(&server).await;
    let api = mock_api(&server);
    let local = json!({"series":{"200":[{"TVDB_ID":201,"watchedAt":1680000000000_i64},{"TVDB_ID":202,"downloaded":1}]}});
    let initial = migration::import(&api, Library::default(), local.to_string().as_bytes())
        .await
        .unwrap()
        .library;
    for (route, ep) in [
        (
            "watched",
            json!({"number":2,"last_watched_at":"2023-04-01T12:00:00Z"}),
        ),
        ("collection", json!({"number":1})),
    ] {
        Mock::given(method("GET")).and(path(format!("/sync/{route}/shows"))).and(header("authorization","Bearer test-session"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([{"show":{"title":"Tides","ids":{"tvdb":200}},"seasons":[{"number":1,"episodes":[ep]}]}]))).expect(1).mount(&server).await;
    }
    let r = migration::preview(&api, initial.clone()).await.unwrap();
    assert_marks(&initial);
    assert!(
        r.library.shows[0]
            .episodes
            .iter()
            .all(|ep| ep.marks.downloaded && ep.marks.watched_at.is_some())
    );
    assert_eq!(r.upload.len(), 2);
    assert!(
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .all(|r| r.method.as_str() == "GET")
    );
    for (path_suffix, ep) in [
        (
            "history",
            json!({"number":1,"watched_at":"2023-03-28T10:40:00Z"}),
        ),
        ("collection", json!({"number":2})),
    ] {
        Mock::given(method("POST"))
            .and(path(format!("/sync/{path_suffix}")))
            .and(header("authorization", "Bearer test-session"))
            .and(body_json(
                json!({"shows":[{"ids":{"tvdb":200},"seasons":[{"number":1,"episodes":[ep]}]}]}),
            ))
            .respond_with(
                ResponseTemplate::new(201)
                    .set_body_json(json!({"added":{"episodes":1},"not_found":{}})),
            )
            .expect(1)
            .mount(&server)
            .await;
    }
    r.upload.publish(&api).await.unwrap();
}
#[tokio::test]
async fn oauth_poll_refresh_and_pagination() {
    let server = MockServer::start().await;
    let mut api = mock_api(&server);
    Mock::given(path("/oauth/device/code")).and(body_json(json!({"client_id":"example"}))).respond_with(ResponseTemplate::new(200).set_body_json(json!({
        "verification_url":"https://auth.trakt.tv/activate","interval":1,"expires_in":60,"user_code":"TEST","device_code":"test-code"
    }))).mount(&server).await;
    let poll = || {
        Mock::given(path("/oauth/device/token"))
            .and(body_json(json!({"code":"test-code","client_id":"example"})))
    };
    poll()
        .respond_with(ResponseTemplate::new(400))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    poll()
        .respond_with(ResponseTemplate::new(200).set_body_json(session()))
        .expect(1)
        .mount(&server)
        .await;
    let d = api.device().await.unwrap();
    api.session = Some(api.poll(d).await.unwrap());
    Mock::given(path("/oauth/token")).and(method("POST")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"access_token":"new","refresh_token":"rotated","expires_in":604800,"created_at":Utc::now().timestamp()}))).mount(&server).await;
    api.session = api.refresh().await.unwrap();
    assert!(api.refresh().await.unwrap().is_none());
    Mock::given(path("/sync/watched/shows"))
        .and(header("authorization", "Bearer new"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([2])))
        .mount(&server)
        .await;
    Mock::given(path("/sync/watched/shows"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("X-Pagination-Page-Count", "2")
                .set_body_json(json!([1])),
        )
        .mount(&server)
        .await;
    assert_eq!(
        api.rows("/sync/watched/shows").await.unwrap(),
        vec![json!(1), json!(2)]
    );
}
#[tokio::test]
async fn stale_backup_and_unrelated_completion_never_change_library() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::with_store(Store::at(dir.path().into()));
    let server = MockServer::start().await;
    mock_catalog(&server).await;
    let api = mock_api(&server);
    app.library = migration::import(&api, Library::default(), br#"{"series":{"200":[]}}"#)
        .await
        .unwrap()
        .library;
    let _ = app.service(Event::Ready(
        0,
        Ok(migration::Review::new(Library::default())),
    ));
    let job = Job {
        id: "one".into(),
        name: "test".into(),
        hash: "abc".into(),
        paused: false,
        complete: true,
        progress: 1.0,
    };
    let _ = app.service(Event::Finished(0, Ok(vec![job.clone()]), None));
    assert!(!app.library.shows[0].episodes[0].marks.downloaded);
    let key = app.services.link_key("abc");
    let _ = app.service(Event::Finished(
        0,
        Ok(vec![job.clone()]),
        Some((key, (300, 301))),
    ));
    assert!(app.library.shows[0].episodes[0].marks.downloaded);
    let revision = app.services.revision;
    let _ = app.service(Event::Finished(0, Ok(vec![job]), None));
    assert_eq!(app.services.revision, revision);
    let _ = app.service(Event::Apply(false));
    assert!(app.error.unwrap().contains("changed"));
    assert_eq!(app.library.shows.len(), 1);
}
#[tokio::test]
#[ignore = "Live public catalog test with synthetic backup data. No personal history is sent."]
async fn live_trakt_and_tvmaze_migration() {
    let api = Api::new(&std::env::var("TV_TIME_TRAKT_CLIENT_ID").unwrap(), None).unwrap();
    for fixture in [
        json!({"series":{"79257":[{"TVDB_ID":306329,"watchedAt":1680000000000_i64}]}}),
        json!({"settings":{"useTrakt_id":true},"series":{"1039":[{"displaycalendar":1},{"TRAKT_ID":65896,"watchedAt":1680000000000_i64}]}}),
    ] {
        let r = migration::import(&api, Library::default(), fixture.to_string().as_bytes())
            .await
            .unwrap();
        assert!(r.issues.is_empty(), "{:?}", r.issues);
        let ep = r
            .library
            .show(768)
            .unwrap()
            .episodes
            .iter()
            .find(|e| e.season == 1 && e.number == Some(1))
            .unwrap();
        assert_eq!(
            ep.marks.watched_at.unwrap().timestamp_millis(),
            1680000000000
        );
    }
}

#[tokio::test]
#[ignore = "Reads an authorized Trakt account. Writes only to an empty, explicit test folder."]
async fn live_account_preview() {
    let session = trakt::saved().unwrap();
    let id = session.client_id.clone();
    let api = Api::new(&id, Some(session)).unwrap();
    let target = std::path::PathBuf::from(std::env::var_os("TV_TIME_REVIEW_DIR").unwrap());
    assert!(!target.exists(), "Use a fresh preview directory");
    let (store, library) = Store::at(target.clone()).unwrap();
    let library = if let Some(file) = std::env::var_os("TV_TIME_SEED_PATH") {
        migration::native(&std::fs::read(file).unwrap())
            .unwrap()
            .library
    } else {
        library
    };
    let r = reconcile::preview(&api, library, &target, false)
        .await
        .unwrap();
    let mut issue_counts = std::collections::BTreeMap::new();
    for reason in &r.issues {
        let kind = reason
            .split(" · ")
            .last()
            .unwrap_or("")
            .split_whitespace()
            .next()
            .unwrap_or("");
        *issue_counts.entry(kind).or_insert(0) += 1;
    }
    println!("Issue categories {issue_counts:?}");
    assert_eq!(r.upload.len(), 0);
    println!("{}", r.summary);
    println!("Cached artwork sources {}", r.library.artwork.len());
    println!(
        "Matched {} shows, {} episodes",
        r.library.shows.len(),
        r.library
            .shows
            .iter()
            .map(|s| s.episodes.len())
            .sum::<usize>()
    );
    assert!(!r.library.shows.is_empty());
    store.save(&r.library).unwrap();
    r.checkpoint().unwrap();
    drop(store);
    let (_, reloaded) = Store::at(target.clone()).unwrap();
    assert_eq!(reloaded.shows.len(), r.library.shows.len());
    let repeated = reconcile::preview(&api, reloaded, &target, true)
        .await
        .unwrap();
    println!("Second preview {}", repeated.summary);
    assert_eq!(repeated.upload.len(), 0);
    assert!(repeated.removals.is_empty());
}

#[tokio::test]
async fn sync_fetches_new_episodes_without_losing_old_marks_or_repeating_the_fetch() {
    let server = MockServer::start().await;
    let api = mock_api(&server);
    get(
        &server,
        "/sync/watched/shows",
        json!([{"show":{"title":"Tides","ids":{"tvdb":200,"trakt":100}},
            "seasons":[{"number":1,"episodes":[{"number":2,"last_watched_at":"2023-04-01T12:00:00Z"}]}]}]),
    ).await;
    get(&server, "/sync/collection/shows", json!([])).await;
    for (route, data) in [
        (
            "/shows/100/seasons",
            json!([{"number":1,"episodes":[
                {"season":1,"number":2,"ids":{"trakt":102},"title":"Two"}
            ]}]),
        ),
        (
            "/shows/300/episodes",
            json!([
                {"id":302,"name":"Two","season":1,"number":2,"airstamp":"2020-02-02T00:00:00Z","type":"regular"}
            ]),
        ),
    ] {
        Mock::given(method("GET"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(200).set_body_json(data))
            .expect(1)
            .mount(&server)
            .await;
    }
    for (id, ep) in [(migration::TRAKT_BASE + 100, 101), (300, 301)] {
        let mut library = Library::default();
        library.tvdb.insert(id, 200);
        library.merge(Show {
            id,
            name: "Tides".into(),
            episodes: vec![tv_time_core::Episode {
                id: ep,
                season: 1,
                number: Some(1),
                title: "One".into(),
                airs: None,
                special: false,
                marks: tv_time_core::Marks {
                    downloaded: true,
                    watched_at: None,
                },
            }],
        });
        for _ in 0..2 {
            let review = migration::preview(&api, library).await.unwrap();
            assert!(review.issues.is_empty());
            assert_eq!(review.upload.len(), 1);
            library = review.library;
            assert_eq!(library.shows.len(), 1);
            let episodes = &library.show(id).unwrap().episodes;
            assert_eq!(episodes.len(), 2);
            assert!(episodes[0].marks.downloaded);
            assert_eq!(episodes[1].id, ep + 1);
            assert!(episodes[1].marks.watched_at.is_some());
        }
    }
}

#[tokio::test]
async fn inconsistent_optional_tvdb_fields_do_not_produce_duplicate_uploads() {
    let mut library = Library::default();
    let id = migration::TRAKT_BASE + 100;
    library.tvdb.insert(id, 200);
    library.merge(Show {
        id,
        name: "Tides".into(),
        episodes: vec![tv_time_core::Episode {
            id: 101,
            season: 1,
            number: Some(1),
            title: "One".into(),
            airs: None,
            special: false,
            marks: Default::default(),
        }],
    });
    for tvdb in [Some(200), None] {
        let server = MockServer::start().await;
        let api = mock_api(&server);
        get(
            &server,
            "/sync/watched/shows",
            json!([{"show":{"title":"Tides","ids":{"tvdb":tvdb,"trakt":100}},
                "seasons":[{"number":1,"episodes":[{"number":1,"last_watched_at":"2023-04-01T12:00:00Z"}]}]}]),
        ).await;
        get(
            &server,
            "/sync/collection/shows",
            json!([{"show":{"title":"Tides","ids":{"trakt":100}},
                "seasons":[{"number":1,"episodes":[{"number":1}]}]}]),
        )
        .await;
        let review = migration::preview(&api, library).await.unwrap();
        assert_eq!(review.upload.len(), 0);
        assert!(review.issues.is_empty());
        library = review.library;
        assert_eq!(library.shows.len(), 1);
        let ep = &library.show(id).unwrap().episodes[0];
        assert!(ep.marks.watched_at.is_some() && ep.marks.downloaded);
    }
}

mod reconciliation {
    use super::*;
    use std::{
        path::Path,
        sync::{
            Arc,
            atomic::{AtomicU8, Ordering::SeqCst},
        },
    };
    const WATCHED: u8 = 1;
    const COLLECTED: u8 = 2;
    const NEW_PLAY: u8 = 4;
    const RECOLLECTED: u8 = 8;

    async fn setup(dir: &Path) -> (MockServer, Api, Arc<AtomicU8>, Library) {
        let server = MockServer::start().await;
        let api = mock_api(&server);
        mock_catalog(&server).await;
        Mock::given(method("GET"))
            .and(path("/users/settings"))
            .and(header("authorization", "Bearer test-session"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                json!({"user":{"email":"private@example.org","ids":{"uuid":"one"}}}),
            ))
            .mount(&server)
            .await;
        let state = Arc::new(AtomicU8::new(WATCHED | COLLECTED));
        for (route, kind) in [("watched", WATCHED), ("collection", COLLECTED)] {
            let s = state.clone();
            Mock::given(method("GET")).and(path(format!("/sync/{route}/shows"))).and(header("authorization","Bearer test-session"))
                .respond_with(move|_:&wiremock::Request|{
                    let mask=s.load(SeqCst);
                    let ep=if kind==WATCHED {
                        json!({"number":1,"plays":if mask & NEW_PLAY==0{1}else{2},"last_watched_at":"2025-05-18T15:00:00Z"})
                    }else{
                        json!({"number":1,"collected_at":if mask & RECOLLECTED==0{"2025-04-01T01:00:00Z"}else{"2025-06-01T01:00:00Z"}})
                    };
                    let data=if mask & kind==0 {json!([])} else{
                        json!([{"show":{"title":"Tides","ids":{"tvdb":200}},"seasons":[{"number":1,"episodes":[ep]}]}])
                    };
                    ResponseTemplate::new(200).set_body_json(data)
                }).mount(&server).await;
        }
        let review = reconcile::preview(&api, Library::default(), dir, false)
            .await
            .unwrap();
        assert_eq!(review.upload.len(), 0);
        assert!(!dir.join("trakt-comparison.json").exists());
        review.checkpoint().unwrap();
        let raw = std::fs::read_to_string(dir.join("trakt-comparison.json")).unwrap();
        assert!(!raw.contains("private@example.org") && !raw.contains("test-session"));
        (server, api, state, review.library)
    }
    async fn removals(server: &MockServer, state: &Arc<AtomicU8>, fail_collection: bool) {
        for (route, kind) in [("history", WATCHED), ("collection", COLLECTED)] {
            let s = state.clone();
            let should_fail = fail_collection && kind == COLLECTED;
            let remaining = AtomicU8::new(u8::from(should_fail));
            let payload = json!({"shows":[{"ids":{"tvdb":200},"seasons":[{"number":1,"episodes":[{"number":1}]}]}]});
            Mock::given(method("POST"))
                .and(path(format!("/sync/{route}/remove")))
                .and(header("authorization", "Bearer test-session"))
                .and(body_json(payload))
                .respond_with(move |_: &wiremock::Request| {
                    if remaining.swap(0, SeqCst) == 1 {
                        return ResponseTemplate::new(503);
                    }
                    s.fetch_and(!kind, SeqCst);
                    ResponseTemplate::new(200)
                        .set_body_json(json!({"deleted":{"episodes":1,"movies":0},"not_found":{}}))
                })
                .expect(if should_fail { 2 } else { 1 })
                .mount(server)
                .await;
        }
    }
    #[tokio::test]
    async fn local_clear_survives_reopen_and_requires_explicit_send() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let (server, api, state, mut library) = setup(dir).await;
        library.shows[0].episodes[0].marks = Default::default();
        Store::at(dir.into()).unwrap().0.save(&library).unwrap();
        let (_, reloaded) = Store::at(dir.into()).unwrap();
        let default = reconcile::preview(&api, reloaded.clone(), dir, false)
            .await
            .unwrap();
        assert!(default.library.shows[0].episodes[0].marks.downloaded);
        assert_eq!(default.upload.removal_count(), 0);
        let local = reconcile::preview(&api, reloaded, dir, true).await.unwrap();
        assert_eq!(local.removals.len(), 2);
        assert_eq!(local.upload.removal_count(), 2);
        local.checkpoint().unwrap();
        let retry = reconcile::preview(&api, local.library, dir, true)
            .await
            .unwrap();
        assert_eq!(retry.upload.removal_count(), 2);
        assert!(
            server
                .received_requests()
                .await
                .unwrap()
                .iter()
                .all(|r| r.method.as_str() == "GET")
        );
        removals(&server, &state, false).await;
        retry.upload.publish(&api).await.unwrap();
        assert_eq!(state.load(SeqCst), 0);
        let repeated = reconcile::preview(&api, retry.library, dir, true)
            .await
            .unwrap();
        assert!(repeated.removals.is_empty());
        assert_eq!(repeated.upload.len(), 0);
    }
    #[tokio::test]
    async fn stale_changes_and_replays_cancel_removals() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let (server, api, state, mut library) = setup(dir).await;
        library.shows[0].episodes[0].marks = Default::default();
        let before = reconcile::preview(&api, library.clone(), dir, true)
            .await
            .unwrap();
        state.fetch_or(NEW_PLAY | RECOLLECTED, SeqCst);
        assert!(
            before
                .upload
                .publish(&api)
                .await
                .unwrap_err()
                .contains("changed")
        );
        let fresh = reconcile::preview(&api, library, dir, true).await.unwrap();
        assert_eq!(fresh.upload.len(), 0);
        assert_eq!(fresh.issues.len(), 2);
        assert!(fresh.library.shows[0].episodes[0].marks.downloaded);
        assert!(
            fresh.library.shows[0].episodes[0]
                .marks
                .watched_at
                .is_some()
        );
        assert!(
            server
                .received_requests()
                .await
                .unwrap()
                .iter()
                .all(|r| r.method.as_str() == "GET")
        );
    }
    #[tokio::test]
    async fn partial_publish_retries_only_remaining_work() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let (server, api, state, mut library) = setup(dir).await;
        removals(&server, &state, true).await;
        library.shows[0].episodes[0].marks = Default::default();
        let before = reconcile::preview(&api, library, dir, true).await.unwrap();
        before.checkpoint().unwrap();
        assert!(before.upload.publish(&api).await.is_err());
        assert_eq!(state.load(SeqCst), COLLECTED);
        let retry = reconcile::preview(&api, before.library, dir, true)
            .await
            .unwrap();
        assert_eq!(retry.upload.removal_count(), 1);
        assert!(retry.removals[0].contains("collection"));
        retry.checkpoint().unwrap();
        retry.upload.publish(&api).await.unwrap();
        assert_eq!(state.load(SeqCst), 0);
        assert_eq!(
            reconcile::preview(&api, retry.library, dir, true)
                .await
                .unwrap()
                .upload
                .len(),
            0
        );
    }
    #[tokio::test]
    async fn re_following_a_series_never_clears_remote_history() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let (_server, api, _, mut library) = setup(dir).await;
        reconcile::forget(dir, 300).unwrap();
        library.shows[0].episodes[0].marks = Default::default();
        let fresh = reconcile::preview(&api, library, dir, true).await.unwrap();
        assert_eq!(fresh.upload.len(), 0);
        assert!(fresh.removals.is_empty());
        assert!(fresh.library.shows[0].episodes[0].marks.downloaded);
    }
    #[tokio::test]
    async fn refuse_incomplete_pagination_and_unconfirmed_removals() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/sync/watched/shows"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("x-pagination-page-count", "2")
                    .set_body_json(json!([])),
            )
            .mount(&server)
            .await;
        let err = mock_api(&server)
            .rows("/sync/watched/shows")
            .await
            .unwrap_err();
        assert!(err.contains("Incomplete"));
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let (server, api, _, mut library) = setup(dir).await;
        library.shows[0].episodes[0].marks.watched_at = None;
        Mock::given(method("POST"))
            .and(path("/sync/history/remove"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"deleted":{"episodes":1},"not_found":{}})),
            )
            .expect(1)
            .mount(&server)
            .await;
        let pending = reconcile::preview(&api, library, dir, true).await.unwrap();
        pending.checkpoint().unwrap();
        assert!(
            pending
                .upload
                .publish(&api)
                .await
                .unwrap_err()
                .contains("confirmed")
        );
        assert_eq!(
            reconcile::preview(&api, pending.library, dir, true)
                .await
                .unwrap()
                .upload
                .removal_count(),
            1
        );
    }
    #[tokio::test]
    async fn remote_deletions_only_clear_unchanged_local_marks_after_review() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let (_server, api, state, mut library) = setup(dir).await;
        state.store(0, SeqCst);
        let additive = reconcile::preview(&api, library.clone(), dir, false)
            .await
            .unwrap();
        assert_eq!(additive.upload.len(), 2);
        let pending = reconcile::preview(&api, library.clone(), dir, true)
            .await
            .unwrap();
        assert_eq!(pending.removals.len(), 2);
        assert_eq!(pending.upload.len(), 0);
        assert_eq!(
            pending.library.shows[0].episodes[0].marks,
            Default::default()
        );
        assert!(library.shows[0].episodes[0].marks.downloaded);
        library.shows[0].episodes[0].marks.watched_at = Some(Utc::now());
        let altered = reconcile::preview(&api, library, dir, true).await.unwrap();
        assert_eq!(altered.issues.len(), 1);
        assert_eq!(altered.removals.len(), 1);
        assert_eq!(altered.upload.history.len(), 1);
    }
    #[tokio::test]
    async fn refuse_cross_account_removals_and_reset_after_backup() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let (_server, api, _, library) = setup(dir).await;
        let other = MockServer::start().await;
        get(
            &other,
            "/users/settings",
            json!({"user":{"ids":{"uuid":"two"}}}),
        )
        .await;
        for route in ["/sync/watched/shows", "/sync/collection/shows"] {
            get(&other, route, json!([])).await;
        }
        let result = reconcile::preview(&mock_api(&other), library.clone(), dir, true).await;
        assert!(result.unwrap_err().contains("regular sync"));
        let raw = serde_json::to_vec(&json!({"version":1,"library":library})).unwrap();
        let restored = reconcile::import(&api, library, &raw, dir).await.unwrap();
        assert!(dir.join("trakt-comparison.json").is_file());
        restored.checkpoint().unwrap();
        assert!(!dir.join("trakt-comparison.json").exists());
        assert!(
            reconcile::preview(&api, restored.library, dir, true)
                .await
                .is_err()
        );
    }
}
