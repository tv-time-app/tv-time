use super::*;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{
        basic_auth, body_json, body_string_contains, header as has_header, method, path,
        query_param,
    },
};

const HASH: &str = "1234567890abcdef1234567890abcdef12345678";

async fn connect(server: &MockServer, kind: Kind) -> Remote {
    Remote::connect(Config {
        kind,
        host: server.uri(),
        user: "local".into(),
        password: "test".into(),
    })
    .await
    .unwrap()
}
#[test]
fn actions_must_select_exactly_one_job() {
    for kind in Kind::ALL {
        for id in [
            "",
            "all",
            "recently-active",
            &format!("{HASH}|{HASH}"),
            &"X".repeat(40),
        ] {
            assert!(validate_id(kind, id).is_err());
        }
    }
}

#[tokio::test]
async fn classic_webui_token_cookie_file_list_and_queue_only_remove() {
    let server = MockServer::start().await;
    Mock::given(path("/gui/token.html"))
        .and(basic_auth("local", "test"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("set-cookie", "GUID=local; HttpOnly")
                .set_body_string(
                    "<html><div id='token' style='display:none'>token-123</div></html>",
                ),
        )
        .expect(1)
        .mount(&server)
        .await;
    let request = || {
        Mock::given(path("/gui/"))
            .and(basic_auth("local", "test"))
            .and(query_param("token", "token-123"))
            .and(has_header("cookie", "GUID=local"))
    };
    request()
        .and(query_param("list", "1"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"torrents":[[HASH.to_uppercase(),33,"A & B",200,750]]})),
        )
        .expect(3)
        .mount(&server)
        .await;
    request()
        .and(query_param("action", "getfiles"))
        .and(query_param("hash", HASH))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"files":[HASH,[["sample.txt",200,150,2]]]})),
        )
        .expect(1)
        .mount(&server)
        .await;
    for action in ["start", "remove"] {
        request()
            .and(query_param("action", action))
            .and(query_param("hash", HASH))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"build":1})))
            .expect(1)
            .mount(&server)
            .await;
    }
    let mut client = connect(&server, Kind::Utorrent).await;
    let list = client.list().await.unwrap();
    assert_eq!(list[0].hash, HASH);
    assert!(list[0].paused && !list[0].complete);
    assert_eq!(list[0].progress, 0.75);
    assert_eq!(
        client.files(HASH).await.unwrap()[0],
        FileEntry {
            name: "sample.txt".into(),
            size: 200,
            progress: 0.75
        }
    );
    client
        .execute(&Command::Set(HASH.into(), true))
        .await
        .unwrap();
    client.execute(&Command::Remove(HASH.into())).await.unwrap();
}

#[tokio::test]
async fn classic_webui_upload_and_magnet_encoding() {
    let server = MockServer::start().await;
    Mock::given(path("/gui/token.html"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("set-cookie", "GUID=session")
                .set_body_string("<div id=\"token\">local</div>"),
        )
        .mount(&server)
        .await;
    let magnet = format!("magnet:?xt=urn:btih:{HASH}&dn=private%20fixture");
    Mock::given(method("GET"))
        .and(query_param("action", "add-url"))
        .and(query_param("s", magnet.clone()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"build":1})))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(query_param("action", "add-file"))
        .and(body_string_contains("name=\"torrent_file\""))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"build":1})))
        .expect(1)
        .mount(&server)
        .await;
    let client = connect(&server, Kind::Utorrent).await;
    client.ut_add(&Input::Magnet(magnet)).await.unwrap();
    client
        .ut_add(&Input::File(b"fixture".to_vec()))
        .await
        .unwrap();
}

#[tokio::test]
async fn bigly_web_remote_negotiates_session_and_uses_torrent_hash() {
    let server = MockServer::start().await;
    let req = || {
        Mock::given(method("POST"))
            .and(path("/transmission/rpc"))
            .and(basic_auth("local", "test"))
    };
    req()
        .respond_with(ResponseTemplate::new(409).insert_header("X-Transmission-Session-Id", "abc"))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    let rpc = || req().and(has_header("X-Transmission-Session-Id", "abc"));
    rpc().and(body_string_contains("percentDone")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"result":"success","arguments":{"torrents":[{"hashString":HASH,"percentDone":1.0,"metadataPercentComplete":0.1,"name":"Metadata","status":4}]}}))).expect(2).mount(&server).await;
    rpc().and(body_string_contains("\"files\"")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"result":"success","arguments":{"torrents":[{"hashString":HASH,"files":[{"name":"A","length":32,"bytesCompleted":16}]}]}}))).expect(1).mount(&server).await;
    rpc()
        .and(body_json(
            json!({"method":"torrent-remove","arguments":{"ids":[HASH],"delete-local-data":false}}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"result":"success"})))
        .expect(1)
        .mount(&server)
        .await;
    let mut client = connect(&server, Kind::Bigly).await;
    assert!(!client.list().await.unwrap()[0].complete);
    assert_eq!(client.files(HASH).await.unwrap()[0].progress, 0.5);
    client.execute(&Command::Remove(HASH.into())).await.unwrap();
}

#[tokio::test]
async fn rtorrent_xml_escapes_magnets_and_rejects_faults() {
    let server = MockServer::start().await;
    let rpc = || {
        Mock::given(method("POST"))
            .and(path("/RPC2"))
            .and(basic_auth("local", "test"))
    };
    rpc().and(body_string_contains("load.start")).and(body_string_contains("&amp;dn=abc")).respond_with(ResponseTemplate::new(200).set_body_string("<methodResponse><params><param><value><i4>0</i4></value></param></params></methodResponse>")).expect(1).mount(&server).await;
    rpc().and(body_string_contains("d.multicall2")).respond_with(ResponseTemplate::new(200).set_body_string(format!("<methodResponse><params><param><value><array><data><value><array><data><value><string>{HASH}</string></value><value><string>A &amp; B</string></value><value><i8>100</i8></value><value><i8>80</i8></value><value><i4>1</i4></value><value><i4>0</i4></value><value><i4>0</i4></value></data></array></value></data></array></value></param></params></methodResponse>"))).expect(1).mount(&server).await;
    rpc()
        .and(body_string_contains("f.multicall"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string("<methodResponse><fault>private</fault></methodResponse>"),
        )
        .expect(1)
        .mount(&server)
        .await;
    let mut client = connect(&server, Kind::Rtorrent).await;
    client
        .rt_add(&Input::Magnet(format!("magnet:?xt=urn:btih:{HASH}&dn=abc")))
        .await
        .unwrap();
    let jobs = client.list().await.unwrap();
    assert_eq!(jobs[0].name, "A & B");
    assert_eq!(jobs[0].progress, 0.8);
    assert!(!client.files(HASH).await.unwrap_err().contains("private"));
}

#[tokio::test]
async fn ktorrent_resolves_hash_before_using_volatile_position() {
    let server = MockServer::start().await;
    Mock::given(path("/login/challenge.xml"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<challenge>fixture</challenge>"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(path("/login"))
        .and(body_string_contains(format!(
            "challenge={:x}",
            Sha1::digest(b"fixturetest")
        )))
        .respond_with(
            ResponseTemplate::new(302).insert_header("set-cookie", "KT_SESSID=test; HttpOnly"),
        )
        .expect(1)
        .mount(&server)
        .await;
    let get = |p: &'static str| {
        Mock::given(path(p))
            .and(method("GET"))
            .and(has_header("cookie", "KT_SESSID=test"))
    };
    let rows = format!(
        "<torrents><torrent><name>Other</name><info_hash>{}</info_hash><percentage>0</percentage></torrent><torrent><info_hash>{HASH}</info_hash><name>A &amp; B</name><percentage>23.50</percentage><running>0</running></torrent></torrents>",
        "f".repeat(40)
    );
    get("/data/torrents.xml")
        .respond_with(ResponseTemplate::new(200).set_body_string(rows))
        .expect(5)
        .mount(&server)
        .await;
    get("/data/torrent/files.xml").and(query_param("torrent","1")).respond_with(ResponseTemplate::new(200).set_body_string("<torrent><file><path>name</path><size>1.5 KiB</size><percentage>50</percentage></file></torrent>")).expect(1).mount(&server).await;
    get("/action")
        .and(query_param("start", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<result>OK</result>"))
        .expect(1)
        .mount(&server)
        .await;
    let mut client = connect(&server, Kind::Ktorrent).await;
    let jobs = client.list().await.unwrap();
    assert_eq!(jobs[1].name, "A & B");
    assert!(jobs[1].paused && jobs[1].progress == 0.235);
    let files = client.files(HASH).await.unwrap();
    assert_eq!(files[0].size, 1536);
    assert_eq!(files[0].progress, 0.50);
    client
        .execute(&Command::Set(HASH.into(), true))
        .await
        .unwrap();
    assert!(
        client
            .execute(&Command::Remove("b".repeat(40)))
            .await
            .unwrap_err()
            .contains("expired")
    );
}

#[tokio::test]
async fn ktorrent_rejects_expired_or_invalid_login() {
    let server = MockServer::start().await;
    Mock::given(path("/login/challenge.xml"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>Sign in</html>"))
        .mount(&server)
        .await;
    assert!(
        Remote::connect(Config {
            kind: Kind::Ktorrent,
            host: server.uri(),
            ..Config::default()
        })
        .await
        .is_err()
    );
}

#[tokio::test]
async fn ttorrent_uses_transdroid_endpoints_and_preserves_data() {
    let server = MockServer::start().await;
    let post = |p: String| {
        Mock::given(method("POST"))
            .and(path(p))
            .and(basic_auth("local", "test"))
    };
    post("/json/events".into())
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                json!([{"hash":HASH,"name":"file","progress":0.5,"state":"pausedDL"}]),
            ),
        )
        .expect(3)
        .mount(&server)
        .await;
    post(format!("/json/propertiesFiles/{HASH}"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!([{"name":"test","size":"100 B","progress":"0.5"}])),
        )
        .expect(1)
        .mount(&server)
        .await;
    post("/command/resume".into())
        .and(body_string_contains(format!("hash={HASH}")))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    post("/command/delete".into())
        .and(body_string_contains(format!("hashes={HASH}")))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    let mut client = connect(&server, Kind::Ttorrent).await;
    assert!(client.list().await.unwrap()[0].paused);
    let files = client.files(HASH).await.unwrap();
    assert_eq!(files[0].size, 100);
    assert_eq!(files[0].progress, 0.5);
    client
        .execute(&Command::Set(HASH.into(), true))
        .await
        .unwrap();
    client.execute(&Command::Remove(HASH.into())).await.unwrap();
}

#[test]
fn file_input_checks_actual_v1_piece_hashes_and_rejects_multi_add() {
    let data =
        b"d4:infod6:lengthi1e4:name1:x12:piece lengthi16384e6:pieces20:01234567890123456789ee";
    let expected = format!("{:x}", Sha1::digest(&data[7..data.len() - 1]));
    assert_eq!(Input::File(data.to_vec()).hash().unwrap(), expected);
    assert!(
        Input::File(b"d4:infod4:name8:6:piecesee".to_vec())
            .hash()
            .is_err()
    );
    assert!(
        Input::File(b"d4:infod6:pieces3:abcee".to_vec())
            .hash()
            .is_err()
    );
    assert!(
        Input::Magnet(format!(
            "magnet:?xt=urn:btih:{HASH}\nmagnet:?xt=urn:btih:{HASH}"
        ))
        .hash()
        .is_err()
    );
}

#[tokio::test]
async fn ktorrent_can_omit_single_file_rows() {
    let server = MockServer::start().await;
    Mock::given(path("/login/challenge.xml"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<challenge>fixture</challenge>"))
        .mount(&server)
        .await;
    Mock::given(path("/login"))
        .respond_with(ResponseTemplate::new(200).insert_header("set-cookie", "KT_SESSID=local"))
        .mount(&server)
        .await;
    Mock::given(path("/data/torrents.xml")).respond_with(ResponseTemplate::new(200).set_body_string(format!("<torrents><torrent><info_hash>{HASH}</info_hash><name>test.txt</name><percentage>50.0</percentage><num_files>1</num_files><total_bytes_to_download>200 B</total_bytes_to_download></torrent></torrents>"))).mount(&server).await;
    Mock::given(path("/data/torrent/files.xml"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<torrent/>"))
        .mount(&server)
        .await;
    let mut remote = connect(&server, Kind::Ktorrent).await;
    assert_eq!(
        remote.files(HASH).await.unwrap(),
        vec![FileEntry {
            name: "test.txt".into(),
            size: 200,
            progress: 0.5
        }]
    );
}

#[test]
fn destinations_reject_relative_paths_and_unsupported_options() {
    let folder = |s: &str| Destination {
        folder: s.into(),
        ..Default::default()
    };
    for value in ["/srv/TV Shows", r"D:\Library\Series", "C:/Shows", "/مكتبتي"] {
        assert!(folder(value).validate(Kind::Aria).is_ok());
    }
    for invalid in [
        "./test",
        "folder",
        "~/TV",
        "/TV/../Downloads",
        r"C:\TV\..\file",
        "C:TV",
        "//host/share",
        r"\\server\share",
        "/a\n/b",
        "/a\0file",
        "https://client",
    ] {
        assert!(folder(invalid).validate(Kind::Qbit).is_err(), "{invalid}");
    }
    for kind in Kind::ALL {
        assert!(Destination::default().validate(kind).is_ok());
        let destination = folder("/shows");
        assert_eq!(
            destination.validate(kind).is_ok(),
            matches!(
                kind,
                Kind::Transmission | Kind::Aria | Kind::Qbit | Kind::Deluge
            )
        );
        let category = Destination {
            category: "Shows/Drama".into(),
            ..Default::default()
        };
        assert_eq!(category.validate(kind).is_ok(), kind == Kind::Qbit);
    }
    for invalid in [
        "/shows",
        "Shows/..",
        "Folder//Name",
        "foo\nbar",
        "A:B",
        r"\TV",
        " ",
        &"x".repeat(256),
    ] {
        assert!(
            Destination {
                category: invalid.into(),
                ..Default::default()
            }
            .validate(Kind::Qbit)
            .is_err()
        );
    }
}

#[tokio::test]
async fn unsupported_folder_rejected_before_any_client_request() {
    let server = MockServer::start().await;
    let mut client = connect(&server, Kind::Rtorrent).await;
    let input = Input::Magnet(format!("magnet:?xt=urn:btih:{HASH}"));
    let cmd = Command::AddWith(
        input,
        Destination {
            folder: "/TV".into(),
            ..Default::default()
        },
    );
    assert!(client.execute(&cmd).await.unwrap_err().contains("folder"));
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn custom_destinations_apply_to_magnets_and_files_only_at_add_time() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use wiremock::Request;
    let torrent =
        b"d4:infod6:lengthi1e4:name1:x12:piece lengthi16384e6:pieces20:01234567890123456789ee";
    let magnet = format!("magnet:?xt=urn:btih:{HASH}");
    let dir = "/library/Family shows";
    for kind in [Kind::Transmission, Kind::Qbit, Kind::Aria, Kind::Deluge] {
        for input in [Input::Magnet(magnet.clone()), Input::File(torrent.to_vec())] {
            let server = MockServer::start().await;
            let hash = input.hash().unwrap();
            let sent = Arc::new(AtomicBool::new(false));
            let added = sent.clone();
            let file = matches!(&input, Input::File(_));
            let payload = if file {
                STANDARD.encode(torrent)
            } else {
                magnet.clone()
            };
            let check = payload.clone();
            let expected = hash.clone();
            Mock::given(wiremock::matchers::any())
                .respond_with(move |request: &Request| {
                    let was_sent = added.load(Ordering::Relaxed);
                    let body = if kind == Kind::Qbit {
                        Value::Null
                    } else {
                        serde_json::from_slice::<Value>(&request.body).unwrap()
                    };
                    let method = body["method"].as_str().unwrap_or_default();
                    let json = |v| ResponseTemplate::new(200).set_body_json(v);
                    match kind {
                        Kind::Qbit => {
                            if request.url.path().ends_with("/login") {
                                return ResponseTemplate::new(200)
                                    .insert_header("Set-Cookie", "SID=local");
                            }
                            if request.url.path().ends_with("/info") {
                                return json(if was_sent {
                                    json!([{"hash":expected,"name":"fixture","progress":0.}])
                                } else {
                                    json!([])
                                });
                            }
                            assert_eq!(request.url.path(), "/api/v2/torrents/add");
                            let form = String::from_utf8_lossy(&request.body);
                            for (key, value) in [
                                ("savepath", dir),
                                ("category", "Shows/Drama"),
                                ("autoTMM", "false"),
                            ] {
                                assert!(
                                    form.contains(&format!("name=\"{key}\"\r\n\r\n{value}\r\n"))
                                );
                            }
                            assert!(form.contains(if file {
                                "name=\"torrents\""
                            } else {
                                "name=\"urls\""
                            }));
                            assert!(!added.swap(true, Ordering::Relaxed));
                            ResponseTemplate::new(200).set_body_string("Ok.")
                        }
                        Kind::Transmission => {
                            if method == "torrent-get" {
                                let jobs = if was_sent {
                                    json!([{"hashString":expected,"name":"fixture"}])
                                } else {
                                    json!([])
                                };
                                return json(
                                    json!({"result":"success","arguments":{"torrents":jobs}}),
                                );
                            }
                            assert_eq!(method, "torrent-add");
                            assert_eq!(body["arguments"]["download-dir"], dir);
                            assert_eq!(
                                body["arguments"][if file { "metainfo" } else { "filename" }],
                                check
                            );
                            assert!(!added.swap(true, Ordering::Relaxed));
                            json(json!({"result":"success","arguments":{}}))
                        }
                        Kind::Deluge => {
                            if method == "auth.login" {
                                return json(json!({"result":true}))
                                    .insert_header("set-cookie", "_session=local");
                            }
                            if method == "core.get_torrents_status" {
                                let torrents = if was_sent {
                                    json!({(expected.clone()):{"name":"fixture"}})
                                } else {
                                    json!({})
                                };
                                return json(json!({"result":torrents}));
                            }
                            let options = json!({"download_location":dir});
                            if file {
                                assert_eq!(method, "core.add_torrent_file");
                                assert_eq!(
                                    body["params"],
                                    json!(["episode.torrent", check, options])
                                );
                            } else {
                                assert_eq!(method, "core.add_torrent_magnet");
                                assert_eq!(body["params"], json!([check, options]));
                            }
                            assert!(!added.swap(true, Ordering::Relaxed));
                            json(json!({"result":expected}))
                        }
                        Kind::Aria => {
                            if method.starts_with("aria2.tell") {
                                let entries = if was_sent && method == "aria2.tellActive" {
                                    json!([{"gid":"0000000000000001","infoHash":expected}])
                                } else {
                                    json!([])
                                };
                                return json(json!({"result":entries}));
                            }
                            let options = json!({"dir":dir});
                            if file {
                                assert_eq!(method, "aria2.addTorrent");
                                assert_eq!(
                                    body["params"],
                                    json!(["token:test", check, [], options])
                                );
                            } else {
                                assert_eq!(method, "aria2.addUri");
                                assert_eq!(body["params"], json!(["token:test", [check], options]));
                            }
                            assert!(!added.swap(true, Ordering::Relaxed));
                            json(json!({"result":"0000000000000001"}))
                        }
                        _ => unreachable!(),
                    }
                })
                .mount(&server)
                .await;
            let mut client = connect(&server, kind).await;
            let destination = Destination {
                folder: dir.into(),
                category: if kind == Kind::Qbit {
                    "Shows/Drama".into()
                } else {
                    String::new()
                },
            };
            let cmd = Command::AddWith(input, destination);
            assert_eq!(client.execute(&cmd).await.unwrap()[0].hash, hash);
            assert!(sent.load(Ordering::Relaxed));
            // Duplicate adds should not move a job or reapply its category.
            assert_eq!(client.execute(&cmd).await.unwrap().len(), 1);
        }
    }
}
