//! Optional integration check. Ubuntu's release metadata provides the independent
//! expected hash. No catalog row can redirect this test to a different payload.
use super::*;
use iced::futures::StreamExt;
use iced_test::runtime::{Action, task::into_stream};
use sources::Engine;

const ISO: &str = "ubuntu-26.04-desktop-amd64.iso";
const HASH: &str = "dafc8c076ca2f3ed376eeae7c76a0d6be2415c45";

async fn dispatch(app: &mut App, event: Event) {
    let mut tasks = vec![app.service(event)];
    while let Some(task) = tasks.pop() {
        if let Some(mut stream) = into_stream(task) {
            while let Some(action) = stream.next().await {
                if let Action::Output(message) = action {
                    tasks.push(app.update(message));
                }
            }
        }
    }
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(
        app.services.job_error.is_empty(),
        "{}",
        app.services.job_error
    );
}

#[tokio::test]
#[ignore = "Search public indexes for the fixed Ubuntu ISO, verify and save metadata to a temporary folder. Optional isolated qBittorrent."]
async fn ubuntu_search_save_and_handoff() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = App::with_store(Store::at(tmp.path().into()));
    let _ = app.update(Msg::Go(Page::Transfers));
    dispatch(&mut app, Event::Indexer).await;
    let mut successes = 0;
    let path = tmp.path().join("ubuntu.torrent");
    for engine in [Engine::Knaben, Engine::ThePirateBay] {
        dispatch(&mut app, Event::Engine(engine)).await;
        dispatch(&mut app, Event::SourceEdit("term", "Ubuntu".into())).await;
        dispatch(&mut app, Event::Search).await;
        let s = &app.services;
        let Some(index) = s.results.iter().position(|hit| {
            hit.title.eq_ignore_ascii_case(ISO)
                && Input::Magnet(hit.magnet.clone()).hash().as_deref() == Ok(HASH)
        }) else {
            println!("{engine} did not return pinned release: {}", s.search_note);
            continue;
        };
        // Exercise the real selection task up to the native dialog boundary.
        let mut stream =
            into_stream(app.service(Event::SelectResult(s.search_epoch, index, Selection::Save)))
                .unwrap();
        let Some(Action::Output(Msg::Service(event))) = stream.next().await else {
            panic!("No selection response")
        };
        let Event::Resolved(epoch, Selection::Save, result) = *event else {
            panic!("Invalid response")
        };
        let input = result.unwrap();
        assert_eq!(input.hash().unwrap(), HASH);
        let Input::File(bytes) = input else {
            panic!("Expected a file")
        };
        let dest = if successes == 0 {
            path.clone()
        } else {
            tmp.path().join("second.torrent")
        };
        save_torrent(&dest, &bytes).unwrap();
        assert_eq!(
            Input::File(std::fs::read(&dest).unwrap()).hash().unwrap(),
            HASH
        );
        dispatch(&mut app, Event::TorrentSaved(epoch, Ok(Some(dest)))).await;
        assert!(!app.services.searching);
        println!(
            "{engine} searched, resolved, saved and verified {} bytes.",
            bytes.len()
        );
        successes += 1;
    }
    assert!(successes > 0);
    if std::env::var("QA_ISOLATED_QBIT").as_deref() != Ok("1") {
        return;
    }
    let port = std::env::var("QA_PORT").unwrap().parse::<u16>().unwrap();
    dispatch(&mut app, Event::Client(Kind::Qbit)).await;
    dispatch(&mut app, Event::Host(format!("http://127.0.0.1:{port}"))).await;
    dispatch(&mut app, Event::User("admin".into())).await;
    dispatch(
        &mut app,
        Event::Password(std::env::var("QA_PASSWORD").unwrap()),
    )
    .await;
    dispatch(&mut app, Event::Run(Command::List)).await;
    assert!(app.services.connected && app.services.jobs.is_empty());
    let input = Input::File(std::fs::read(path).unwrap());
    assert_eq!(input.hash().unwrap(), HASH);
    dispatch(&mut app, Event::Run(Command::Add(input))).await;
    let job = app
        .services
        .jobs
        .iter()
        .find(|job| job.hash == HASH)
        .unwrap();
    let id = job.id.clone();
    dispatch(&mut app, Event::Files(id.clone())).await;
    assert!(
        app.services
            .files
            .as_ref()
            .unwrap()
            .1
            .iter()
            .any(|file| file.name == ISO)
    );
    dispatch(&mut app, Event::AskRemove(Some(id.clone()))).await;
    dispatch(&mut app, Event::ConfirmRemove(id)).await;
    assert!(app.services.jobs.is_empty());
    println!(
        "Isolated qBittorrent accepted the saved metadata, listed the ISO and removed the job."
    );
}

/// The test client runs in a private network namespace with only loopback.
/// A fresh file must really be transferred from its local WebSeed.
#[tokio::test]
#[ignore = "Use scripts/check-transfers.py with an isolated Alpine aria2 daemon."]
async fn private_index_to_payload() {
    use sha1::{Digest, Sha1};
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{path, query_param},
    };
    assert_eq!(std::env::var("QA_ONLY_LOOPBACK").as_deref(), Ok("1"));
    let port = std::env::var("QA_PORT").unwrap().parse::<u16>().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let mut app = App::with_store(Store::at(temp.path().into()));
    app.library.merge(Show {
        id: 1,
        name: "Private Fixture".into(),
        episodes: vec![],
    });
    let _ = app.update(Msg::Select(1));
    let payload = b"private transfer fixture\n";
    let url = "http://127.0.0.1:8147/verified.txt";
    let mut torrent=format!("d8:announce27:http://127.0.0.1:1/announce4:infod6:lengthi{}e4:name12:verified.txt12:piece lengthi16384e6:pieces20:",payload.len()).into_bytes();
    torrent.extend(Sha1::digest(payload));
    torrent.extend(format!("7:privatei1ee8:url-list{}:{url}e", url.len()).bytes());
    let hash = Input::File(torrent.clone()).hash().unwrap();
    let mock = MockServer::start().await;
    Mock::given(path("/api")).and(query_param("q","Private Fixture Complete")).respond_with(
        ResponseTemplate::new(200).set_body_string(r#"<rss><channel><item><title>Private Fixture Complete</title><enclosure type="application/x-bittorrent" url="/fixture.torrent"/></item></channel></rss>"#)
    ).expect(1).mount(&mock).await;
    Mock::given(path("/fixture.torrent"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(torrent))
        .expect(1)
        .mount(&mock)
        .await;
    dispatch(&mut app, Event::Client(Kind::Aria)).await;
    dispatch(&mut app, Event::Host(format!("http://127.0.0.1:{port}"))).await;
    dispatch(&mut app, Event::Run(Command::List)).await;
    assert!(app.services.connected);
    dispatch(
        &mut app,
        Event::SourceEdit("url", format!("{}/api", mock.uri())),
    )
    .await;
    dispatch(&mut app, Event::Find(1, Scope::Show)).await;
    assert!(app.services.finder.is_some());
    assert_eq!(app.services.target, None);
    assert_eq!(app.services.results.len(), 1);
    let epoch = app.services.search_epoch;
    dispatch(&mut app, Event::ChooseListing(epoch, 0)).await;
    dispatch(&mut app, Event::SelectResult(epoch, 0, Selection::Add)).await;
    assert!(app.library.transfers.is_empty());
    dispatch(&mut app, Event::CloseFinder).await;
    assert_eq!(app.selection, Some(1));
    for _ in 0..45 {
        if app
            .services
            .jobs
            .iter()
            .any(|job| job.hash == hash && job.complete)
        {
            println!("aria2 reported a complete private WebSeed transfer.");
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        dispatch(&mut app, Event::Poll).await;
    }
    panic!(
        "Private transfer did not finish. {}",
        app.services.search_note
    );
}
