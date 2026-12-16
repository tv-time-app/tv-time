//! Finder → Torznab → private tracker/peer → verified files → library.
//! These are ordinary test bytes with synthetic filenames. The tracker accepts
//! only loopback requests, and no public source, DHT, or media player is used.
use crate::{
    App, Msg, Store,
    downloads::Event as Download,
    integrations::{Event, Scope},
    sources::Engine,
};
use iced::{Task, futures::StreamExt};
use iced_test::runtime::{Action, task::into_stream};
use sha1::{Digest, Sha1};
use std::{fs, path::Path, sync::Arc, time::Duration};
use tokio::{
    net::TcpListener,
    time::{sleep, timeout},
};
use tv_time_engine::{State, meta, wire};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path, query_param},
};

const NAME: &str = "Blue Harbor S01";
const FILES: [(&str, &[u8]); 3] = [
    ("Blue.Harbor.S01E01.mp4", b"first synthetic episode"),
    ("Blue.Harbor.S01E02.mkv", b"second synthetic episode"),
    ("Blue.Harbor.S01E02.sample.mp4", b"skip this sample"),
];

fn pack(dir: &Path, tracker: &str) -> Vec<u8> {
    let seed = dir.join(NAME);
    fs::create_dir_all(&seed).unwrap();
    let mut listing = format!("d8:announce{}:{tracker}4:infod5:filesl", tracker.len());
    let mut digest = Sha1::new();
    for (name, bytes) in FILES {
        fs::write(seed.join(name), bytes).unwrap();
        digest.update(bytes);
        listing.push_str(&format!(
            "d6:lengthi{}e4:pathl{}:{name}ee",
            bytes.len(),
            name.len()
        ));
    }
    listing.push_str(&format!(
        "e4:name{}:{NAME}12:piece lengthi16384e6:pieces20:",
        NAME.len()
    ));
    let mut torrent = listing.into_bytes();
    torrent.extend_from_slice(&digest.finalize());
    torrent.extend_from_slice(b"ee");
    torrent
}

async fn drive(app: &mut App, task: Task<Msg>) {
    let mut tasks = vec![task];
    while let Some(task) = tasks.pop() {
        if let Some(mut messages) = into_stream(task) {
            while let Some(action) = messages.next().await {
                if let Action::Output(message) = action {
                    tasks.push(app.update(message))
                }
            }
        }
    }
    assert!(app.downloads.error.is_none(), "{:?}", app.downloads.error);
}

async fn dispatch(app: &mut App, event: Download) {
    let task = app.download_event(event);
    drive(app, task).await
}

async fn roundtrip(manual: bool) {
    let (tmp, mut app) = crate::ui_tests::fixture();
    let output = tmp.path().join("outputs");
    fs::create_dir_all(&output).unwrap();
    app.downloads.folder = output.clone();
    let seed_dir = tmp.path().join("fixture");
    let server = MockServer::start().await;
    let tracker = format!("{}/announce", server.uri());
    let raw = pack(&seed_dir, &tracker);
    let meta = Arc::new(meta::parse(&raw).unwrap());
    let hash = data_encoding::HEXLOWER.encode(&meta.hash);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut peers = b"d8:intervali1800e5:peers6:".to_vec();
    peers.extend_from_slice(&[127, 0, 0, 1]);
    peers.extend_from_slice(&port.to_be_bytes());
    peers.push(b'e');
    Mock::given(method("GET"))
        .and(path("/announce"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(peers))
        .expect(1..)
        .mount(&server)
        .await;
    let seed = tokio::spawn(async move {
        loop {
            let (stream, addr) = listener.accept().await.unwrap();
            assert!(addr.ip().is_loopback());
            let sent = wire::seed(stream, meta.clone(), seed_dir.clone(), [42; 20], 0)
                .await
                .unwrap();
            if sent > 0 {
                return sent;
            }
        }
    });
    let (scope, term, enclosure) = if manual {
        // Use the magnet path here to exercise peer metadata exchange too.
        let link = format!("magnet:?xt=urn:btih:{hash}&amp;tr={tracker}");
        (Scope::Season(1), NAME, link)
    } else {
        Mock::given(method("GET"))
            .and(path("/set.torrent"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(raw))
            .expect(1)
            .mount(&server)
            .await;
        (
            Scope::Episode(2),
            "Blue Harbor S01E02",
            "/set.torrent".into(),
        )
    };
    let broken = if manual {
        String::new()
    } else {
        // The top-ranked source is unavailable. The next one must download
        // without a user copying a link or repeating the search.
        Mock::given(method("GET"))
            .and(path("/gone.torrent"))
            .respond_with(ResponseTemplate::new(503))
            .expect(1)
            .mount(&server)
            .await;
        format!(
            r#"<item><title>{term} 1080p WEB</title>
          <torznab:attr name="seeders" value="100"/>
          <enclosure type="application/x-bittorrent" url="/gone.torrent"/></item>"#
        )
    };
    let rss = format!(
        r#"<rss><channel>{broken}<item><title>{term} 1080p</title>
        <torznab:attr name="seeders" value="8"/>
        <enclosure type="application/x-bittorrent" url="{enclosure}"/>
        </item></channel></rss>"#
    );
    Mock::given(method("GET"))
        .and(path("/feed"))
        .and(query_param("q", term))
        .respond_with(ResponseTemplate::new(200).set_body_string(rss))
        .expect(1)
        .mount(&server)
        .await;
    app.services.source.url = format!("{}/feed", server.uri());
    // Establish the finder without polling its default multi-source request.
    drop(app.service(Event::Find(1, scope)));
    let search = app.service(Event::FindWith(Some(Engine::Torznab)));
    drive(&mut app, search).await;
    assert_eq!(
        app.services.results.len(),
        if manual { 1 } else { 2 },
        "{}",
        app.services.search_note
    );
    let epoch = app.services.search_epoch;
    dispatch(&mut app, Download::Start(epoch, manual.then_some(0))).await;
    if manual {
        crate::ui_tests::snapshot(&app, "download-picker");
        assert!(app.downloads.manual.is_some());
        assert!(app.downloads.jobs.is_empty());
        // Deselect episode one. The sample must never be preselected.
        dispatch(&mut app, Download::Toggle(0)).await;
        dispatch(&mut app, Download::Confirm).await;
    }
    loop {
        dispatch(&mut app, Download::Tick).await;
        if let Some(job) = app.downloads.jobs.first() {
            assert!(!matches!(job.state, State::Failed(_)), "{:?}", job.state);
            if matches!(job.state, State::Completed | State::Seeding) {
                break;
            }
        }
        sleep(Duration::from_millis(15)).await;
    }
    crate::ui_tests::snapshot(
        &app,
        if manual {
            "manual-complete"
        } else {
            "automatic-complete"
        },
    );
    assert!(app.downloads.jobs[0].playable);
    let root = output.join(hash).join(NAME);
    assert!(!root.join(FILES[0].0).exists());
    assert_eq!(fs::read(root.join(FILES[1].0)).unwrap(), FILES[1].1);
    assert!(!root.join(FILES[2].0).exists());
    assert_eq!(
        seed.await.unwrap(),
        FILES.iter().map(|(_, d)| d.len() as u64).sum::<u64>()
    );
    drop(app);
    let (_, saved) = Store::at(tmp.path().into()).unwrap();
    let show = saved.show(1).unwrap();
    assert!(!show.episodes[0].marks.downloaded);
    assert!(show.episodes[1].marks.downloaded);
    assert!(show.episodes[1].marks.watched_at.is_none());
}

#[tokio::test]
async fn automatic_finder_download_verifies_and_marks_only_the_target() {
    timeout(Duration::from_secs(20), roundtrip(false))
        .await
        .expect("Local automatic download timed out");
}

#[tokio::test]
async fn manual_finder_magnet_respects_file_selection_and_persists_completion() {
    timeout(Duration::from_secs(20), roundtrip(true))
        .await
        .expect("Local manual download timed out");
}
