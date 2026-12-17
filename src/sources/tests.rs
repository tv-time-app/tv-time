//! Synthetic HTML and metainfo except for the explicitly ignored Ubuntu check.
use super::*;
use Engine::*;
use std::{cell::RefCell, collections::VecDeque};

const TITLE: &str = "Local Fixture S01E02";
const INFO: &[u8] =
    b"d4:infod6:lengthi1e4:name1:x12:piece lengthi16384e6:pieces20:01234567890123456789ee";
fn hash() -> String {
    Input::File(INFO.to_vec()).hash().unwrap()
}

#[derive(Default)]
struct Script(RefCell<VecDeque<(String, bool, Vec<u8>)>>);
impl Script {
    fn page(&self, url: &Url, doc: impl AsRef<str>) {
        self.0
            .borrow_mut()
            .push_back((url.to_string(), false, doc.as_ref().as_bytes().to_vec()))
    }
    fn torrent(&self, url: &str, data: &[u8]) {
        self.0
            .borrow_mut()
            .push_back((url.to_string(), true, data.to_vec()))
    }
    fn done(&self) {
        assert!(self.0.borrow().is_empty())
    }
}
impl transport::Fetch for Script {
    async fn get(&self, _: Engine, url: &Url, file: bool) -> Outcome<Vec<u8>> {
        let (expected, kind, bytes) = self
            .0
            .borrow_mut()
            .pop_front()
            .expect("unexpected source request");
        assert_eq!(url.as_str(), expected);
        assert_eq!(file, kind);
        Ok(bytes)
    }
}

fn listing(engine: Engine) -> String {
    let hash = hash();
    let link = format!("<a href='magnet:?xt=urn:btih:{hash}&amp;dn=Fixture'>Magnet</a>");
    let row = match engine {
        Torznab => panic!("Separate Torznab fixtures"),
        ThePirateBay => format!(
            "<table id='searchResult'><tr><td></td><td><div><a class='detLink'>{TITLE}</a></div>{link}<div class='detDesc'>Uploaded 5 minutes ago, Size 2 MiB, example</div></td><td>12</td></tr></table>"
        ),
        X1337 => format!(
            "<table><tr><td class='coll-1'><a>Category</a><a href='/torrent/17/'>{TITLE}</a></td><td class='coll-2'>12</td><td class='coll-4'>2 MiB<span>4</span></td></tr></table>"
        ),
        ETag => format!(
            "<table><tr class='tl-1'><td><a href='/torrent/17/'>{TITLE}</a>{link}</td><td>2 MiB</td><td class='sy'>12</td><td></td><td></td></tr></table>"
        ),
        FileMood => format!(
            "<table><tr><td><a class='btn-success' title='{TITLE}' href='/fixture-{hash}-.html'>Details</a></td><td class='dn-size'>2 MiB</td><td class='dn-status'>12/3</td></tr></table>"
        ),
        Idope => format!(
            "<div class='resultdiv'><div class='resultdivtopname'>{TITLE}</div><div class='resultdivbottonseed'>12</div><div class='resultdivbottonlength'>2 MiB</div><span class='hideinfohash'>{hash}</span></div>"
        ),
        KATws => unreachable!("retired source"),
        Knaben => format!(
            "<table><tr data-id='17'><td></td><td><a href='magnet:?xt=urn:btih:{hash}'>{TITLE}</a></td><td>2 MiB</td><td></td><td>12</td></tr></table>"
        ),
        LimeTorrents => format!(
            "<table><tr bgcolor='#FFFFFE'><td><div><a></a><a href='/example-torrent-17.html'>{TITLE}</a></div></td><td></td><td>2 MiB</td><td>12</td></tr></table>"
        ),
        Nyaa => format!(
            "<table><tr><td></td><td><a>1 comment</a><a href='/view/17'>{TITLE}</a></td><td><a href='/download/17.torrent'>File</a>{link}</td><td>2 MiB</td><td></td><td>12</td></tr></table>"
        ),
        FreeFilms => format!(
            "<ul><li><p>{TITLE} <a href='/torrents/fixture.torrent'>Download</a>{link}</p></li></ul>"
        ),
        ShowRSS => format!(
            "<ul class='user-timeline'><li><a href='magnet:?xt=urn:btih:{hash}'>{TITLE}</a></li></ul>"
        ),
        TheRarbg => format!(
            "<table><tr class='list-entry'><td><a href='/post-detail/17'>{TITLE}</a></td><td class='se'>12</td><td class='s'>2 MiB</td></tr></table>"
        ),
        TorrentDownloads => format!(
            "<div class='grey_bar3'><p><a href='/torrent/17/'>{TITLE}</a></p><span></span><span></span><span>12</span><span>2 MiB</span></div>"
        ),
        Uindex => format!(
            "<table class='sr-table'><tr><td><a href='/details.php?id=17'>{TITLE}</a>{link}</td><td class='sr-col-seeders'>12</td><td class='sr-col-size'>2 MiB</td></tr></table>"
        ),
    };
    format!("<html><head><base href='https://example.invalid/'></head><body>{row}</body></html>")
}

fn detail(engine: Engine) -> String {
    let scope = match engine {
        X1337 => "no-top-radius",
        TheRarbg => "dl",
        TorrentDownloads => "inner_container",
        LimeTorrents => "torrentinfo",
        _ => panic!(),
    };
    let hash = hash();
    let file = match engine {
        X1337 => format!("<a href='https://itorrents.net/torrent/{hash}.torrent'>File</a>"),
        TorrentDownloads => {
            format!("<a href='http://itorrents.org/torrent/{hash}.torrent?title=private'>File</a>")
        }
        LimeTorrents => "<a href='/dl/file.torrent'>File</a>".into(),
        _ => String::new(),
    };
    format!(
        "<div class='{scope}'><ul><li><a href='magnet:?xt=urn:btih:{hash}'>Magnet</a>{file}</li></ul></div>"
    )
}

#[tokio::test]
async fn all_native_profiles_search_then_resolve_magnet_and_verified_file() {
    assert_eq!(Engine::ALL.len(), 14);
    assert!(!Engine::ALL.contains(&KATws));
    for engine in Engine::ALL.into_iter().filter(|v| *v != Torznab) {
        let script = Script::default();
        let search = engine.search_url(TITLE).unwrap();
        if engine == TheRarbg {
            let api = Url::parse("https://therarbg.to/get-posts/order:-se:keywords:Local%20Fixture%20S01E02:paginate_by:100:format:json/").unwrap();
            script.page(
                &api,
                serde_json::json!({"results":[{"n":TITLE,"s":2097152,"se":12,"le":2,"h":hash()}]})
                    .to_string(),
            );
        } else if engine == ShowRSS {
            script.page(&search,"<select><option value='2'>Local</option><option value='7'>Local Fixture</option></select>");
            script.page(&search.join("/browse/7").unwrap(), listing(engine));
        } else {
            script.page(&search, listing(engine))
        }
        let hits = engine
            .search_with(TITLE, &script)
            .await
            .unwrap_or_else(|e| panic!("{engine}: {e}"));
        script.done();
        assert_eq!(hits.len(), 1, "{engine}");
        let item = &hits[0];
        assert_eq!(item.origin, Some(engine));
        assert_eq!(item.title, TITLE, "{engine}");
        if !matches!(engine, ShowRSS | FreeFilms) {
            assert_eq!(item.seeds, 12, "{engine}");
            assert_eq!(item.bytes, 2 * 1024 * 1024, "{engine}");
        }
        let expected = hash();
        for prefer_file in [false, true] {
            if engine.needs_details() && engine != TheRarbg {
                assert!(item.magnet.is_empty() && item.torrent.is_empty());
                script.page(&Url::parse(&item.detail).unwrap(), detail(engine));
            }
            if prefer_file {
                let target = match engine {
                    Nyaa => "https://nyaa.si/download/17.torrent".to_owned(),
                    FreeFilms => "https://webtorrent.io/torrents/fixture.torrent".to_owned(),
                    LimeTorrents => "https://www.limetorrents.fun/dl/file.torrent".to_owned(),
                    _ => cache_url(&expected),
                };
                script.torrent(&target, INFO);
            }
            let input = resolve_with(item, prefer_file, &script)
                .await
                .unwrap_or_else(|e| panic!("{engine}: {e}"));
            assert_eq!(input.hash().unwrap(), expected, "{engine}");
            assert_eq!(matches!(input, Input::File(_)), prefer_file);
            script.done();
        }
    }
}
#[test]
fn query_cannot_change_origin_or_add_parameters() {
    assert_eq!(Engine::default(), Torznab);
    for engine in Engine::ALL.into_iter().skip(1) {
        let url = engine.search_url("Fixture /?a=b&injected=true #x").unwrap();
        assert_eq!(url.origin(), engine.base().unwrap().origin());
        assert!(!url.query_pairs().any(|(k, _)| k == "injected"));
        assert!(url.fragment().is_none());
        assert!(engine.search_url(" ").is_err());
    }
}
#[tokio::test]
async fn unavailable_pages_do_not_trigger_requests_to_other_sites() {
    let script = Script::default();
    let engine = ThePirateBay;
    let url = engine.search_url(TITLE).unwrap();
    script.page(&url, "<html><body>Sign in to continue</body></html>");
    assert!(engine.search_with(TITLE, &script).await.is_err());
    script.page(&url, "<html><body>No results</body></html>");
    assert!(engine.search_with(TITLE, &script).await.unwrap().is_empty());
    let bad = Candidate {
        origin: Some(X1337),
        detail: "https://elsewhere.invalid/post".into(),
        ..Default::default()
    };
    assert!(resolve_with(&bad, true, &script).await.is_err());
    script.done();
}
#[tokio::test]
async fn mismatched_file_or_changed_detail_never_falls_back() {
    let script = Script::default();
    let url = "https://nyaa.si/download/17.torrent";
    let mut hit = Candidate {
        origin: Some(Nyaa),
        torrent: url.into(),
        magnet: format!("magnet:?xt=urn:btih:{}", "b".repeat(40)),
        ..Default::default()
    };
    script.torrent(url, INFO);
    assert!(resolve_with(&hit, true, &script).await.is_err());
    hit.origin = Some(X1337);
    hit.torrent.clear();
    hit.detail = "https://1337x.to/torrent/17/".into();
    script.page(&Url::parse(&hit.detail).unwrap(), detail(X1337));
    assert!(resolve_with(&hit, true, &script).await.is_err());
    script.done();
}

#[tokio::test]
async fn showrss_filters_the_selected_episode_and_handles_the_multiplication_sign() {
    let script = Script::default();
    assert!(ShowRSS.search_with("Local Fixture", &script).await.is_err());
    let url = ShowRSS.search_url(TITLE).unwrap();
    script.page(
        &url,
        "<select><option value='18'>Local Fixture</option></select>",
    );
    let body =
        listing(ShowRSS).replace("S01E02", "1×02") + &listing(ShowRSS).replace("S01E02", "1×020");
    script.page(&url.join("/browse/18").unwrap(), body);
    let results = ShowRSS.search_with(TITLE, &script).await.unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].title, TITLE);
    script.done();
}

#[tokio::test]
async fn direct_file_only_result_never_requires_a_magnet() {
    let script = Script::default();
    let url = Nyaa.search_url(TITLE).unwrap();
    script.page(&url, listing(Nyaa).replace("magnet:?", "unsupported:?"));
    let hits = Nyaa.search_with(TITLE, &script).await.unwrap();
    assert!(hits[0].magnet.is_empty());
    script.torrent("https://nyaa.si/download/17.torrent", INFO);
    assert!(matches!(
        resolve_with(&hits[0], false, &script).await.unwrap(),
        Input::File(_)
    ));
    script.done()
}

#[test]
fn ambiguous_magnets_and_foreign_detail_links_are_rejected() {
    let url = X1337.search_url(TITLE).unwrap();
    let other = format!(
        "<a href='magnet:?xt=urn:btih:{}'>Second</a>",
        "1".repeat(40)
    );
    let ambiguous = detail(X1337).replace("</li>", &format!("{other}</li>"));
    assert!(html::details(X1337, &url, &ambiguous).is_err());
    let external = listing(X1337).replace("/torrent/17/", "https://unknown.invalid/torrent/17/");
    assert!(html::parse(X1337, &url, &external).is_err());
}

#[tokio::test]
async fn no_network_for_invalid_origins_or_disagreeing_cache_and_magnet_hashes() {
    let script = Script::default();
    let magnet = format!("magnet:?xt=urn:btih:{}", hash());
    for target in [
        cache_url(&"d".repeat(40)),
        format!("https://itorrents.org/torrent/{}.torrent?secret=1", hash()),
        "http://nyaa.si/17.torrent".into(),
        "https://elsewhere.invalid/17.torrent".into(),
    ] {
        let hit = Candidate {
            origin: Some(Nyaa),
            torrent: target,
            magnet: magnet.clone(),
            ..Default::default()
        };
        assert!(resolve_with(&hit, true, &script).await.is_err());
    }
    assert!(
        resolve_with(&Candidate::default(), true, &script)
            .await
            .is_err()
    );
    script.done();
}

#[tokio::test]
#[ignore = "Public Ubuntu 26.04 desktop .torrent metadata only. No client or peers."]
async fn live_ubuntu_magnet_metadata() {
    // v1 info hash of releases.ubuntu.com/26.04/ubuntu-26.04-desktop-amd64.iso.torrent.
    const HASH: &str = "dafc8c076ca2f3ed376eeae7c76a0d6be2415c45";
    let magnet = format!("magnet:?xt=urn:btih:{HASH}&dn=ubuntu-26.04-desktop-amd64.iso");
    let file = magnet_file(&magnet).await.unwrap();
    assert_eq!(file.hash().unwrap(), HASH);
    assert!(matches!(file, Input::File(_)));
}

#[test]
fn cache_urls_use_only_the_uppercase_hash_over_https() {
    let value = hash();
    let base = LimeTorrents.base().unwrap();
    for host in ["itorrents.net", "itorrents.org"] {
        for scheme in ["http", "https"] {
            let link =
                format!("{scheme}://{host}/torrent/{value}.torrent?title=fixture&token=unused");
            let expected = format!(
                "https://itorrents.net/torrent/{}.torrent",
                value.to_ascii_uppercase()
            );
            assert_eq!(
                transport::link(LimeTorrents, &base, &link, true),
                Some(expected)
            );
        }
    }
    for spec in [
        "https://bad.itorrents.net",
        "ftp://itorrents.org",
        "https://user@itorrents.net",
        "http://itorrents.org:9091",
        "http://itorrents.net.invalid",
    ] {
        let link = format!("{spec}/torrent/{value}.torrent");
        assert!(transport::link(LimeTorrents, &base, &link, true).is_none());
    }
}

#[tokio::test]
async fn direct_files_skip_optional_details_and_are_hash_checked() {
    let fixture = Script::default();
    let expected = hash();
    let url = cache_url(&expected);
    let hit = Candidate {
        origin: Some(LimeTorrents),
        detail: "https://www.limetorrents.fun/unused".into(),
        torrent: format!("http://itorrents.org/torrent/{expected}.torrent"),
        ..Default::default()
    };
    fixture.torrent(&url, INFO);
    let input = resolve_with(&hit, false, &fixture).await.unwrap();
    assert_eq!(input.hash().unwrap(), expected);
    fixture.done();
}

#[tokio::test]
async fn unavailable_and_retired_profiles_do_not_submit_automated_queries() {
    for engine in [KATws, Torznab] {
        assert!(engine.browser_url("Ubuntu").is_err());
    }
    assert!(
        KATws
            .search("Ubuntu")
            .await
            .err()
            .unwrap()
            .contains("retired")
    );
    assert!(TheRarbg.browser_url("Ubuntu").is_ok());
    assert!(rarbg("<script>blocked</script>").is_err());
    assert!(rarbg(r#"{"results":[{"n":"Title","h":"bad&tr=evil"}]}"#).is_err());
    assert!(rarbg(r#"{"results":[]}"#).unwrap().is_empty());
    assert_eq!(
        FileMood.browser_url("Ubuntu Desktop").unwrap().as_str(),
        "https://filemood.com/result?q=ubuntu+desktop+in:title"
    );
}

#[tokio::test]
async fn pasted_magnets_reject_ambiguous_handoffs_before_network() {
    let good = format!("magnet:?xt=urn:btih:{}", hash());
    for input in [
        "https://example.org",
        "magnet:?dn=Name",
        &format!("{good}&xt=urn:btih:{}", "a".repeat(40)),
        &format!("{good}\n{good}"),
    ] {
        assert!(magnet_file(input).await.is_err());
    }
}

#[test]
fn pure_v2_magnets_keep_the_full_sha256_digest_and_hybrids_check_both_hashes() {
    let sha256 = "a5".repeat(32);
    let sha1 = hash();
    let v2 = format!("magnet:?xt=urn:btmh:1220{sha256}");
    assert_eq!(magnet_hash(&v2), Some(sha256.clone()));
    assert_eq!(Input::Magnet(v2.clone()).hash().unwrap(), sha256);
    assert!(magnet_hash(&format!("{v2}&xt=urn:btmh:1220{sha256}")).is_none());
    assert!(magnet_hash(&format!("magnet:?xt=urn:btmh:1220{sha1}")).is_none());
    let hybrid = format!("{v2}&xt=urn:btih:{sha1}");
    assert_eq!(magnet_hash(&hybrid), Some(sha1));
    assert!(check_listing(&Input::File(INFO.to_vec()), &hybrid).is_err());
}

#[tokio::test]
async fn v2_magnets_never_use_public_v1_metadata_cache() {
    let uri = format!("magnet:?xt=urn:btmh:1220{}", "3c".repeat(32));
    assert!(magnet_file(&uri).await.unwrap_err().contains("v2"));
    let hit = Candidate {
        origin: Some(Nyaa),
        magnet: uri,
        ..Default::default()
    };
    let script = Script::default();
    assert!(
        resolve_with(&hit, true, &script)
            .await
            .unwrap_err()
            .contains("v2")
    );
    script.done();
}

#[tokio::test]
async fn v2_direct_file_resolution_is_verified_against_full_magnet_digest() {
    use sha2::{Digest, Sha256};
    let mut info = b"d9:file treed7:Bay.mkvd0:d6:lengthi1e11:pieces root32:".to_vec();
    info.extend_from_slice(&Sha256::digest(b"x"));
    info.extend_from_slice(b"eee12:meta versioni2e4:name7:Bay.mkv12:piece lengthi16384ee");
    let digest = format!("{:x}", Sha256::digest(&info));
    let bytes = [b"d4:info".as_slice(), &info, b"12:piece layersdee"].concat();
    let uri = format!("magnet:?xt=urn:btmh:1220{digest}");
    let parsed = tv_time_engine::meta::parse(&bytes).unwrap();
    assert_eq!(parsed.files[0].length, 1);
    assert_eq!(Input::File(bytes.clone()).hash().unwrap(), digest);
    let mut hit = Candidate {
        origin: Some(Nyaa),
        magnet: uri,
        torrent: "https://nyaa.si/download/17.torrent".into(),
        ..Default::default()
    };
    let script = Script::default();
    script.torrent(&hit.torrent, &bytes);
    let input = resolve_with(&hit, true, &script).await.unwrap();
    assert!(matches!(input, Input::File(_)));
    assert_eq!(input.hash().unwrap(), digest);
    // Same truncated routing key, different remaining digest.
    hit.magnet = format!(
        "magnet:?xt=urn:btmh:1220{}{}",
        &digest[..40],
        "ee".repeat(12)
    );
    script.torrent(&hit.torrent, &bytes);
    assert!(resolve_with(&hit, true, &script).await.is_err());
    script.done();
}

#[tokio::test]
#[ignore = "Live theRARBG JSON and metadata comparison with Ubuntu's official 24.04.1 archive"]
async fn live_rarbg_ubuntu_metadata() {
    let hash = "4a3f5e08bcef825718eda30637230585e3330599";
    let hits = TheRarbg.search("Ubuntu").await.unwrap();
    let hit = hits
        .iter()
        .find(|row| magnet_hash(&row.magnet).as_deref() == Some(hash))
        .expect("Ubuntu 24.04.1 unavailable");
    assert!(matches!(
        resolve(hit, false).await.unwrap(),
        Input::Magnet(_)
    ));
    let Input::File(file) = resolve(hit, true).await.unwrap() else {
        panic!("Expected verified metadata")
    };
    let meta = tv_time_engine::meta::parse(&file).unwrap();
    assert_eq!(meta.name, "ubuntu-24.04.1-desktop-amd64.iso");
    println!(
        "Verified {} bytes of Ubuntu metadata from {} entries.",
        file.len(),
        hits.len()
    );
}

#[test]
fn current_uindex_and_torrentdownloads_layouts() {
    let page = format!(
        r#"<table class="uk-table"><tr><td><a href="/details.php?id=7">{TITLE}</a><a href="magnet:?xt=urn:btih:{}">Link</a></td><td class="c-size">4 MiB</td><td class="c-seed">16</td><td class="c-leech">2</td></tr></table>"#,
        hash()
    );
    let rows = html::parse(Uindex, &Uindex.base().unwrap(), &page).unwrap();
    assert_eq!(
        (rows[0].seeds, rows[0].leeches, rows[0].bytes),
        (16, Some(2), 4194304)
    );
    let html = listing(TorrentDownloads).replace(
        "<div class='grey_bar3'>",
        "<div class='inner_container'><div>",
    ) + "</div>";
    let rows = html::parse(TorrentDownloads, &TorrentDownloads.base().unwrap(), &html).unwrap();
    assert_eq!(rows[0].seeds, 12);
    assert!(rows[0].detail.ends_with("/torrent/17/"));
}

#[test]
fn indexed_results_require_matching_source_and_hash() {
    let row = serde_json::json!({
        "trackerId":"1337x","title":TITLE,"hash":hash(),"magnetUrl":format!("magnet:?xt=urn:btih:{}",hash()),
        "liveSeeders":15,"seeders":0,"livePeers":4,"bytes":1234
    });
    let mut wrong = row.clone();
    wrong["trackerId"] = "other".into();
    let mut mismatch = row.clone();
    mismatch["hash"] = "A".repeat(40).into();
    let data = serde_json::to_vec(&serde_json::json!({"hits":[wrong,row,mismatch]})).unwrap();
    let rows = indexed_1337(&data).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].label(), "1337x via Knaben");
    assert_eq!(
        (rows[0].seeds, rows[0].leeches, rows[0].bytes),
        (15, Some(4), 1234)
    );
}
