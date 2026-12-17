//! No shared client, cookies, tracker credentials, provider scripts, redirects
//! or mirror rotation. A page can reference only its own origin, except for
//! the legacy external cache where the path itself must bind an info hash.
use super::{Engine, Input, Outcome, Url};
use reqwest::{Client, Response, redirect::Policy};
use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

const HTML_LIMIT: usize = 4 * 1024 * 1024;
const FILE_LIMIT: usize = 16 * 1024 * 1024;
const BAD_LINK: &str = "The source returned an unsupported or unsafe link.";
const BAD_HASH: &str = "Torrent metadata does not match the selected result.";

fn permitted_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_documentation()
                && !matches!(
                    ip.octets(),
                    [0 | 224..=255, ..]
                        | [100, 64..=127, ..]
                        | [192, 0, 0, _]
                        | [192, 88, 99, _]
                        | [198, 18..=19, ..]
                )
        }
        // Only globally routable unicast. Exclude special-use, documentation,
        // transition and IPv4-mapped networks rather than trusting a hostname.
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            (0x2000..0x4000).contains(&a)
                && !matches!(
                    (a, b),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0xfff)
                )
        }
    }
}

fn cache_hash(url: &Url) -> Option<&str> {
    if !matches!(url.host_str(), Some("itorrents.org" | "itorrents.net")) {
        return None;
    }
    let hash = url
        .path()
        .strip_prefix("/torrent/")?
        .strip_suffix(".torrent")?;
    (hash.len() == 40 && hash.bytes().all(|c| c.is_ascii_hexdigit())).then_some(hash)
}
pub(super) fn allowed(engine: Engine, url: &Url, file: bool) -> bool {
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.as_str().len() > 4096
        || engine == Engine::Torznab
    {
        return false;
    }
    if file && cache_hash(url).is_some() {
        return url.query().is_none() && url.host_str() == Some("itorrents.net");
    }
    engine
        .base()
        .is_ok_and(|base| base.origin() == url.origin())
        && (!file || url.path().to_ascii_lowercase().ends_with(".torrent"))
}

/// Resolve relative HTML links without trusting a provider-supplied <base>.
/// Only the historical HTTP cache link may be upgraded, never requested over HTTP.
pub(super) fn link(engine: Engine, base: &Url, raw: &str, file: bool) -> Option<String> {
    if raw.trim().is_empty() || raw.contains('\\') || raw.chars().any(char::is_control) {
        return None;
    }
    let url = base.join(raw.trim()).ok()?;
    if file && let Some(hash) = cache_hash(&url) {
        // Some HTML still publishes plain HTTP or a retired .org URL.
        // Construct the final HTTPS endpoint from the hash only. Never
        // request the old URL or follow any of its redirects.
        if !matches!(url.scheme(), "https" | "http")
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return None;
        }
        return Some(super::cache_url(hash));
    }
    allowed(engine, &url, file).then(|| url.to_string())
}

pub(super) async fn indexed_1337(query: &str) -> Outcome<Vec<u8>> {
    let mut url = Url::parse("https://api.knaben.org/v2/search").map_err(|_| BAD_LINK)?;
    url.query_pairs_mut()
        .append_pair("q", query.trim())
        .append_pair("t", "1337x")
        .append_key_only("dead")
        .append_pair("s", "100")
        .append_pair("o", "seeders");
    read(request(&url, false).await?, HTML_LIMIT).await
}

async fn request(url: &Url, file: bool) -> Outcome<Response> {
    request_at(url, file, false).await
}
async fn request_at(url: &Url, file: bool, retry: bool) -> Outcome<Response> {
    let host = url.domain().ok_or(BAD_LINK)?;
    let mut addrs: Vec<SocketAddr> =
        tokio::time::timeout(Duration::from_secs(6), tokio::net::lookup_host((host, 443)))
            .await
            .map_err(|_| "Source address lookup timed out.")?
            .map_err(|_| format!("{host} is unavailable. Try another source."))?
            .collect();
    if addrs.is_empty() || addrs.iter().any(|a| !permitted_ip(a.ip())) {
        return Err(BAD_LINK.into());
    }
    if retry {
        addrs.reverse();
    }
    let client = Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(Policy::none())
        .resolve_to_addrs(host, &addrs)
        .user_agent(concat!(
            env!("CARGO_PKG_NAME"),
            "/",
            env!("CARGO_PKG_VERSION")
        ))
        .timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| "Could not start secure search.")?;
    client
        .get(url.clone())
        .header(
            reqwest::header::ACCEPT,
            if file {
                "application/x-bittorrent, application/octet-stream"
            } else if url.host_str() == Some("api.knaben.org")
                || url.host_str() == Some("therarbg.to") && url.path().ends_with(":format:json/")
            {
                "application/json"
            } else {
                "text/html"
            },
        )
        .send()
        .await
        .map_err(|_| {
            format!("Could not contact {host}. Open it in your browser or try another source.")
        })
}

async fn read(mut res: Response, limit: usize) -> Outcome<Vec<u8>> {
    match res.status().as_u16() {
        200 => {}
        429 => {
            return Err(
                "Source rate limit reached (HTTP 429). Wait before trying again or choose another source.".into(),
            );
        }
        status @ (401 | 403) => {
            return Err(format!(
                "Source refused app access (HTTP {status}). Open the search in a browser or choose another source."
            ));
        }
        300..=399 => {
            return Err(
                "This source redirected its request. Open the search in your browser or choose another source.".into(),
            );
        }
        404 if res.url().host_str() == Some("itorrents.net") => {
            return Err("No cached .torrent for this hash. Use the magnet instead.".into());
        }
        _ => {
            return Err(format!(
                "Source returned HTTP {}. Try another source.",
                res.status()
            ));
        }
    }
    if res.content_length().is_some_and(|n| n > limit as u64) {
        return Err("Source response too large.".into());
    }
    let mut buf = Vec::new();
    while let Some(chunk) = res
        .chunk()
        .await
        .map_err(|_| "Incomplete source response.")?
    {
        if chunk.len() > limit - buf.len() {
            return Err("Source response too large.".into());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

/// Tests supply synthetic pages and metainfo at this boundary. Link
/// validation and file verification run identically for both transports.
pub(super) trait Fetch {
    async fn get(&self, engine: Engine, url: &Url, file: bool) -> Outcome<Vec<u8>>;
}
pub(super) struct Public;
impl Fetch for Public {
    async fn get(&self, engine: Engine, url: &Url, file: bool) -> Outcome<Vec<u8>> {
        if engine == Engine::KATws {
            return Err("KATws is retired. Select another source.".into());
        }
        // A stalled connection should not consume the entire all-source
        // deadline. Retry a slow GET once at the same validated origin.
        // Any HTTP response, including a refusal, is final.
        let res = if !file && engine == Engine::LimeTorrents {
            match tokio::time::timeout(Duration::from_secs(4), request(url, false)).await {
                Ok(response) => response?,
                Err(_) => request_at(url, false, true).await?,
            }
        } else {
            request(url, file).await?
        };
        read(res, if file { FILE_LIMIT } else { HTML_LIMIT }).await
    }
}
pub(super) async fn html(fetch: &impl Fetch, engine: Engine, url: &Url) -> Outcome<String> {
    if !allowed(engine, url, false) {
        return Err(BAD_LINK.into());
    }
    String::from_utf8(fetch.get(engine, url, false).await?)
        .map_err(|_| "Unsupported source encoding.".into())
}

fn verify(data: Vec<u8>, expected: Option<&str>) -> Outcome<Input> {
    if data.len() > FILE_LIMIT {
        return Err("Torrent metadata exceeds 16 MiB.".into());
    }
    let input = Input::File(data);
    let identity = super::metainfo::Identity::from_input(&input)?;
    if expected.is_some_and(|e| !identity.has_digest(e)) {
        return Err(BAD_HASH.into());
    }
    Ok(input)
}
pub(super) async fn cached_file(hash: &str) -> Outcome<Input> {
    let url = Url::parse(&super::cache_url(hash)).map_err(|_| BAD_LINK)?;
    if !cache_hash(&url).is_some_and(|h| h.eq_ignore_ascii_case(hash)) {
        return Err(BAD_LINK.into());
    }
    let bytes = read(request(&url, true).await?, FILE_LIMIT).await?;
    verify(bytes, Some(hash))
}

/// A fallback must be the magnet from this same result. Denials, redirects,
/// untrusted URLs and failed integrity checks must never trigger fallback.
pub(crate) fn missing_file(status: reqwest::StatusCode) -> bool {
    matches!(status.as_u16(), 404 | 410 | 500 | 502..=504)
}

fn validated_file(engine: Engine, url: &Url, expected: Option<&str>) -> Outcome<Url> {
    // Normalize legacy links again in case a result predates this version.
    let normalized;
    let url = if cache_hash(url).is_some() {
        if url.query().is_some() {
            return Err(BAD_LINK.into());
        }
        let value = link(engine, url, url.as_str(), true).ok_or(BAD_LINK)?;
        normalized = Url::parse(&value).map_err(|_| BAD_LINK)?;
        &normalized
    } else {
        url
    };
    if !allowed(engine, url, true) {
        return Err(BAD_LINK.into());
    }
    let cached = cache_hash(url);
    if let (Some(c), Some(e)) = (cached, expected)
        && !e.eq_ignore_ascii_case(c)
    {
        return Err(BAD_HASH.into());
    }
    Ok(url.clone())
}
pub(super) async fn direct_or_magnet(engine: Engine, url: &Url, magnet: &str) -> Outcome<Input> {
    let hash = super::magnet_hash(magnet).ok_or(BAD_HASH)?;
    let url = validated_file(engine, url, Some(&hash))?;
    let res = request(&url, true).await?;
    if missing_file(res.status()) {
        return Ok(Input::Magnet(magnet.into()));
    }
    let input = Input::File(read(res, FILE_LIMIT).await?);
    super::check_listing(&input, magnet)?;
    Ok(input)
}
pub(super) async fn file(
    fetch: &impl Fetch,
    engine: Engine,
    url: &Url,
    expected: Option<&str>,
) -> Outcome<Input> {
    let url = validated_file(engine, url, expected)?;
    verify(
        fetch.get(engine, &url, true).await?,
        expected.or_else(|| cache_hash(&url)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_networks_and_unsafe_links_fail_closed() {
        for addr in [
            "127.0.0.1",
            "192.168.1.2",
            "169.254.169.254",
            "0.0.0.0",
            "198.19.0.1",
            "100.65.0.1",
            "203.0.113.1",
            "239.1.2.3",
            "::1",
            "::ffff:127.0.0.1",
            "fc00::1",
            "fe80::1",
            "2002:7f00:1::",
            "2001:db8::7",
        ] {
            assert!(!permitted_ip(addr.parse().unwrap()), "{addr}");
        }
        for addr in ["1.1.1.1", "2606:4700:4700::1111"] {
            assert!(permitted_ip(addr.parse().unwrap()))
        }
        let base = Engine::Nyaa.base().unwrap();
        for link_url in [
            "file:///bad.torrent",
            "http://nyaa.si/x.torrent",
            "//127.0.0.1/y.torrent",
            "//nyaa.si@localhost/x.torrent",
            "//a:b@nyaa.si/f.torrent",
            "https://nyaa.si:9090/u.torrent",
            "/a.torrent#x",
            "/a.exe",
            "//itorrents.org/torrent/bad.torrent",
        ] {
            assert!(
                link(Engine::Nyaa, &base, link_url, true).is_none(),
                "{link_url}"
            );
        }
    }

    #[test]
    fn only_valid_bencoded_data_with_matching_info_hash_is_accepted() {
        let bytes =
            b"d4:infod6:lengthi1e4:name1:x12:piece lengthi16384e6:pieces20:01234567890123456789ee"
                .to_vec();
        let hash = Input::File(bytes.clone()).hash().unwrap();
        assert!(verify(bytes.clone(), Some(&hash)).is_ok());
        assert!(verify(bytes, Some(&"a".repeat(40))).is_err());
        assert!(verify(b"<html>unavailable</html>".to_vec(), None).is_err());
        assert!(verify(vec![0; FILE_LIMIT + 1], None).is_err());
    }

    #[tokio::test]
    async fn http_reader_refuses_redirects_incomplete_and_oversized_payloads() {
        use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};
        let server = MockServer::start().await;
        for (route, reply) in [
            (
                "/good",
                ResponseTemplate::new(200).set_body_bytes(b"data".to_vec()),
            ),
            (
                "/overflow",
                ResponseTemplate::new(200).set_body_bytes(b"oversized".to_vec()),
            ),
            (
                "/redirect",
                ResponseTemplate::new(302).insert_header("location", "/good"),
            ),
            (
                "/partial",
                ResponseTemplate::new(206).set_body_bytes(b"part".to_vec()),
            ),
            ("/missing", ResponseTemplate::new(404)),
            ("/browser", ResponseTemplate::new(403)),
            ("/limited", ResponseTemplate::new(429)),
        ] {
            Mock::given(path(route))
                .respond_with(reply)
                .expect(1)
                .mount(&server)
                .await;
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .build()
            .unwrap();
        let get = |path: &str| client.get(format!("{}{path}", server.uri())).send();
        assert_eq!(read(get("/good").await.unwrap(), 4).await.unwrap(), b"data");
        for route in ["/overflow", "/redirect", "/partial", "/missing"] {
            assert!(read(get(route).await.unwrap(), 4).await.is_err());
        }
        for (route, hint) in [("/browser", "browser"), ("/limited", "rate limit")] {
            let message = read(get(route).await.unwrap(), 4).await.unwrap_err();
            assert!(message.contains(hint), "{message}");
        }
    }
}
