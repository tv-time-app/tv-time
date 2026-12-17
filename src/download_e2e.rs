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

async fn click(app: &mut App, label: &str) {
    let messages = {
        let mut sim = iced_test::Simulator::with_size(Default::default(), app.window, app.view());
        sim.click(label).unwrap();
        sim.into_messages().collect::<Vec<_>>()
    };
    assert!(!messages.is_empty(), "No action for {label}");
    for message in messages {
        let task = app.update(message);
        drive(app, task).await;
    }
}

async fn roundtrip(manual: bool, engine: Engine) {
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
        // First result is offline, second has valid metadata but no peers.
        // Neither failure should require a second user action.
        let inactive = pack(
            &tmp.path().join("offline"),
            &format!("{}/empty", server.uri()),
        );
        Mock::given(path("/empty"))
            .respond_with(
                ResponseTemplate::new(200).set_body_bytes(b"d8:intervali1800e5:peers0:e".to_vec()),
            )
            .expect(1..)
            .mount(&server)
            .await;
        Mock::given(path("/dead.torrent"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(inactive))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/gone.torrent"))
            .respond_with(ResponseTemplate::new(503))
            .expect(1)
            .mount(&server)
            .await;
        format!(
            r#"<item><title>{term} 1080p WEB</title>
          <torznab:attr name="seeders" value="100"/>
          <enclosure type="application/x-bittorrent" url="/gone.torrent"/></item>
          <item><title>{term} 1080p WEB</title><torznab:attr name="seeders" value="90"/>
          <enclosure type="application/x-bittorrent" url="/dead.torrent"/></item>"#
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
    let url = format!("{}/feed", server.uri());
    if engine == Engine::Torznab {
        app.services.source.url = url;
    } else {
        app.services.source.url = "https://other.invalid/feed".into();
        app.services.source.key = "main-key".into();
        let _ = app.service(Event::Engine(engine));
        let _ = app.service(Event::SourceEdit("route_url", url));
        let _ = app.service(Event::SourceEdit("route_key", "routed".into()));
    }
    // Establish the finder without polling its default multi-source request.
    drop(app.service(Event::Find(1, scope)));
    let search = app.service(Event::FindWith(Some(engine)));
    drive(&mut app, search).await;
    if engine != Engine::Torznab {
        assert_eq!(app.services.results[0].route, Some(engine));
        assert!(app.services.results[0].origin.is_none());
        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 1);
        assert!(
            requests[0]
                .url
                .query_pairs()
                .any(|(k, v)| k == "apikey" && v == "routed")
        );
    }
    assert_eq!(
        app.services.results.len(),
        if manual { 1 } else { 3 },
        "{}",
        app.services.search_note
    );
    let epoch = app.services.search_epoch;
    if manual {
        dispatch(&mut app, Download::Start(epoch, Some(0))).await;
    } else {
        click(&mut app, "Auto download").await;
    }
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
    timeout(Duration::from_secs(20), roundtrip(false, Engine::Torznab))
        .await
        .expect("Local automatic download timed out");
}

#[tokio::test]
async fn manual_finder_magnet_respects_file_selection_and_persists_completion() {
    timeout(Duration::from_secs(20), roundtrip(true, Engine::Torznab))
        .await
        .expect("Local manual download timed out");
}

#[tokio::test]
async fn configured_provider_routes_download_through_private_feeds() {
    for engine in Engine::ALL.into_iter().filter(|e| e.supports_feed()) {
        timeout(Duration::from_secs(25), roundtrip(false, engine))
            .await
            .unwrap_or_else(|_| panic!("Private route failed for {engine}"));
    }
}

// Exercise the visible buttons, the real player handoff and an independent
// decoder. Use only a generated silent clip and loopback tracker and peer.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "Requires ffmpeg and launches the desktop player for a generated silent video"]
async fn auto_download_stream_and_decode() {
    timeout(Duration::from_secs(50), stream_clip())
        .await
        .expect("Streaming test timed out");
}

async fn stream_clip() {
    use std::process::Command;
    let (tmp, mut app) = crate::ui_tests::fixture();
    let seed_dir = tmp.path().join("seed");
    fs::create_dir(&seed_dir).unwrap();
    let name = "Blue.Harbor.S01E02.mp4";
    let original = seed_dir.join(name);
    let output = tmp.path().join("destination");
    fs::create_dir(&output).unwrap();
    app.downloads.folder = output.clone();
    assert!(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=400x240:r=25:d=5",
                "-an",
                "-c:v",
                "mpeg4",
                "-q:v",
                "3",
                "-movflags",
                "+faststart"
            ])
            .arg(&original)
            .status()
            .unwrap()
            .success()
    );
    let bytes = fs::read(&original).unwrap();
    let server = MockServer::start().await;
    let tracker = format!("{}/announce", server.uri());
    let chunks = bytes.chunks(16384);
    assert!(chunks.len() > 10);
    let mut raw=format!("d8:announce{}:{tracker}4:infod6:lengthi{}e4:name{}:{name}12:piece lengthi16384e6:pieces{}:",tracker.len(),bytes.len(),name.len(),chunks.len()*20).into_bytes();
    for part in chunks {
        raw.extend(Sha1::digest(part));
    }
    raw.extend(b"ee");
    let meta = Arc::new(meta::parse(&raw).unwrap());
    let hash = data_encoding::HEXLOWER.encode(&meta.hash);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut peers = b"d8:intervali1800e5:peers6:".to_vec();
    peers.extend([127, 0, 0, 1]);
    peers.extend(listener.local_addr().unwrap().port().to_be_bytes());
    peers.push(b'e');
    Mock::given(path("/announce"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(peers))
        .expect(1..)
        .mount(&server)
        .await;
    let seed = tokio::spawn(async move {
        let (socket, addr) = listener.accept().await.unwrap();
        assert!(addr.ip().is_loopback());
        wire::seed(socket, meta, seed_dir, [47; 20], 0)
            .await
            .unwrap()
    });
    Mock::given(path("/video.torrent"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(raw))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/feed")).and(query_param("q","Blue Harbor S01E02")).respond_with(ResponseTemplate::new(200).set_body_string(
        r#"<rss><channel><item><title>Blue Harbor S01E02 1080p</title><torznab:attr name="seeders" value="8"/><enclosure type="application/x-bittorrent" url="/video.torrent"/></item></channel></rss>"#
    )).expect(1).mount(&server).await;
    // Force a measurable interval after the first piece and before completion.
    dispatch(&mut app, Download::Down("96".into())).await;
    dispatch(&mut app, Download::Apply).await;
    app.services.source.url = format!("{}/feed", server.uri());
    drop(app.service(Event::Find(1, Scope::Episode(2))));
    let search = app.service(Event::FindWith(Some(Engine::Torznab)));
    drive(&mut app, search).await;
    click(&mut app, "Auto download").await;
    assert_eq!(app.page, crate::Page::Downloads);
    loop {
        dispatch(&mut app, Download::Tick).await;
        let job = &app.downloads.jobs[0];
        if matches!(job.state, State::Downloading) && job.done > 0 {
            break;
        }
        assert!(
            !matches!(job.state, State::Failed(_) | State::Completed),
            "{:?}",
            job.state
        );
        sleep(Duration::from_millis(30)).await;
    }
    click(&mut app, "Stream").await;
    let url = app.downloads.stream.as_ref().unwrap().url.clone();
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let prefix = http
        .get(&url)
        .header("Range", "bytes=0-16383")
        .send()
        .await
        .unwrap();
    assert_eq!(prefix.status(), 206);
    assert_eq!(&prefix.bytes().await.unwrap()[..], &bytes[..16384]);
    let decode = |input: String, first: bool| {
        tokio::task::spawn_blocking(move || {
            let mut cmd = Command::new("ffmpeg");
            cmd.args([
                "-nostdin", "-v", "error", "-xerror", "-i", &input, "-map", "0:v", "-an",
            ]);
            if first {
                cmd.args(["-frames:v", "1"]);
            }
            let out = cmd
                .args(["-f", "hash", "-hash", "sha256", "-"])
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(out.stdout.starts_with(b"SHA256="));
            out.stdout
        })
    };
    let source = original.to_str().unwrap().to_owned();
    let first = decode(url.clone(), true).await.unwrap();
    assert_eq!(first, decode(source.clone(), true).await.unwrap());
    dispatch(&mut app, Download::Tick).await;
    let job = &app.downloads.jobs[0];
    assert!(job.done < job.total && matches!(job.state, State::Downloading));
    println!(
        "First frame decoded from verified stream at {}/{} bytes",
        job.done, job.total
    );
    let all = decode(url.clone(), false);
    loop {
        dispatch(&mut app, Download::Tick).await;
        let job = &app.downloads.jobs[0];
        assert!(!matches!(job.state, State::Failed(_)), "{:?}", job.state);
        if job.state == State::Completed {
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(all.await.unwrap(), decode(source, false).await.unwrap());
    assert_eq!(seed.await.unwrap(), bytes.len() as u64);
    assert_eq!(fs::read(output.join(hash).join(name)).unwrap(), bytes);
    assert!(app.downloads.jobs[0].playable);
    click(&mut app, "Stop stream").await;
    assert!(app.downloads.stream.is_none());
    sleep(Duration::from_millis(50)).await;
    assert!(http.get(url).send().await.is_err());
    drop(app);
    let (_, library) = Store::at(tmp.path().into()).unwrap();
    assert!(library.show(1).unwrap().episodes[1].marks.downloaded);
}

#[tokio::test]
async fn browser_file_requires_confirmation_and_a_current_search() {
    use crate::{download_choice::Plan, downloads::Selection};
    let (dir, mut app) = crate::ui_tests::fixture();
    app.downloads.folder = dir.path().join("output");
    drop(app.service(Event::Find(1, Scope::Episode(2))));
    let epoch = app.services.search_epoch;
    let task = app.service(Event::Matches(epoch, None, Err("HTTP 403".into())));
    drive(&mut app, task).await;
    let plan = Plan::from_search(&app, &app.services.source).unwrap();
    assert!(Selection::imported(b"<html>not a torrent</html>", &plan).is_err());
    let raw = pack(
        &dir.path().join("fixture"),
        "https://tracker.invalid/announce",
    );
    let picked = Arc::new(Selection::imported(&raw, &plan).unwrap());
    assert_eq!(
        picked.files.iter().map(|f| f.2).collect::<Vec<_>>(),
        [false, true]
    );
    {
        let mut sim = iced_test::Simulator::with_size(Default::default(), app.window, app.view());
        sim.click("Open .torrent…").unwrap();
        assert!(sim.into_messages().any(
            |m| matches!(m,Msg::Download(e) if matches!(*e,Download::OpenFile(n) if n==epoch))
        ));
    }
    dispatch(
        &mut app,
        Download::Opened(epoch.wrapping_add(1), Ok(Some(picked.clone()))),
    )
    .await;
    assert!(app.downloads.manual.is_none());
    dispatch(&mut app, Download::Opened(epoch, Ok(Some(picked)))).await;
    assert!(app.downloads.manual.is_some() && app.downloads.jobs.is_empty());
    dispatch(&mut app, Download::Confirm).await;
    assert_eq!(app.downloads.jobs.len(), 1);
    assert_eq!(app.downloads.jobs[0].total, FILES[1].1.len() as u64);
}

// This opt-in check sends one public title query. Resolve metadata only,
// without joining a swarm. The live desktop transfer uses this same listing.
#[tokio::test]
#[ignore = "Public search and publisher metainfo for Blender Foundation's Big Buck Bunny"]
async fn live_free_film_all_sources_selects_publisher() {
    let (_tmp, mut app) = crate::ui_tests::fixture();
    let _ = app.service(Event::FindFile);
    let _ = app.service(Event::SourceEdit("term", "Big Buck Bunny".into()));
    let search = app.service(Event::FindWith(None));
    drive(&mut app, search).await;
    let choices = crate::download_choice::candidates(&app, None).unwrap();
    let top = &choices[0];
    assert_eq!(top.title, "Big Buck Bunny");
    let tv_time_engine::Source::Torrent(bytes) = top.source().await.unwrap() else {
        panic!("Expected the public catalog enclosure")
    };
    let meta = meta::parse(&bytes).unwrap();
    assert_eq!(
        data_encoding::HEXLOWER.encode(&meta.hash),
        "dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c"
    );
    assert_eq!(top.select(&meta), [1]);
    assert_eq!(meta.files[1].length, 276134947);
    println!(
        "{} results. Top pick verified against the publisher torrent.",
        app.services.results.len()
    );
}
