//! Opt-in source selection, ranking, and Torznab indexers.
use crate::rules::{Feed, Rule};
use crate::sources::Engine;
use crate::{
    trakt::Outcome,
    transfers::{Input, endpoint},
};
use chrono::{DateTime, TimeDelta, Utc};
use quick_xml::{Reader, escape::unescape, events::Event};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    time::Duration,
};
use tv_time_core::{Episode, Library, Show};

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Source {
    #[serde(default)]
    pub engine: Engine,
    pub url: String,
    pub key: String,
    pub require: String,
    pub exclude: String,
    pub min_seeds: u64,
    pub min_mb: u64,
    pub max_mb: u64,
    #[serde(default)]
    pub delay: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra: Vec<Feed>,
    // Source feeds have their own keychain entries. Saving or replacing
    // an external client must not duplicate their keys.
    #[serde(skip)]
    pub routes: BTreeMap<Engine, Feed>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rules: BTreeMap<u64, Rule>,
}
#[derive(Clone, Default)]
pub struct Candidate {
    pub origin: Option<Engine>,
    pub via_knaben: bool,
    // A routed result remains private (origin == None) for every handoff.
    pub route: Option<Engine>,
    pub feed_peer: Option<std::net::SocketAddr>,
    pub detail: String,
    pub torrent: String,
    pub title: String,
    pub seeds: u64,
    pub leeches: Option<u64>,
    pub bytes: u64,
    pub magnet: String,
}
impl Candidate {
    pub fn engine(&self) -> Engine {
        self.origin.or(self.route).unwrap_or(Engine::Torznab)
    }
    pub fn label(&self) -> String {
        if let Some(route) = self.route {
            return format!("{route} via Torznab");
        }
        match self.origin {
            Some(Engine::X1337) if self.via_knaben => "1337x via Knaben".into(),
            Some(Engine::X1337) => "1337x".into(),
            origin => origin.unwrap_or(Engine::Torznab).to_string(),
        }
    }

    /// Only a direct Torznab enclosure can be downloaded without first
    /// asking whether a private result's info hash may leave the feed.
    pub fn private_magnet_only(&self) -> bool {
        self.origin.is_none() && self.torrent.is_empty() && !self.magnet.is_empty()
    }
}

pub(crate) fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|v| !v.is_empty())
        .map(str::to_lowercase)
        .collect()
}
impl Source {
    pub fn route(&self, engine: Engine) -> Option<&Feed> {
        self.routes.get(&engine).filter(|_| engine.supports_feed())
    }

    pub fn configured(&self) -> bool {
        self.engine != Engine::Torznab || !self.url.trim().is_empty()
    }
    pub fn validate(&self) -> Outcome<String> {
        if self.max_mb > 0 && self.min_mb > self.max_mb {
            return Err("Maximum size must be at least the minimum size.".into());
        }
        if self.delay > 1440 {
            return Err("Use a delay of up to 1,440 minutes.".into());
        }
        if let Some(feed) = self.route(self.engine) {
            return endpoint(&feed.url);
        }
        if self.engine != Engine::Torznab {
            return Ok(self.engine.to_string());
        }
        let main = endpoint(&self.url)?;
        if self.extra.len() > 4 {
            return Err("Choose at most five indexers.".into());
        }
        let mut urls = HashSet::from([main.clone()]);
        for feed in &self.extra {
            if !urls.insert(endpoint(&feed.url)?) {
                return Err("Each indexer needs a different URL.".into());
            }
        }
        Ok(main)
    }

    pub async fn search(&self, query: &str) -> Outcome<Vec<Candidate>> {
        let url = self.validate()?;
        let query = query.trim();
        if words(query).is_empty() {
            return Err("Enter a search term.".into());
        }
        let route = self.route(self.engine);
        if self.engine != Engine::Torznab && route.is_none() {
            // The public adapter receives no connection details, API keys or
            // credentials from a configured private feed.
            return Ok(self.rank(query, self.engine.search(query).await?));
        }
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| e.to_string())?;
        // Keep credentials paired with their own origin. No redirects, no shared
        // authorization headers, and a maximum of five simultaneous requests.
        // Explicit routes replace the direct request. Never fall back to a
        // public search if the configured private endpoint fails.
        if let Some(feed) = route {
            let mut hits = Self::fetch(&client, &url, &feed.key, query).await?;
            for hit in &mut hits {
                hit.route = Some(self.engine);
            }
            return Ok(self.rank(query, hits));
        }
        let mut requests = vec![Self::fetch(&client, &url, &self.key, query)];
        for feed in &self.extra {
            requests.push(Self::fetch(&client, feed.url.trim(), &feed.key, query));
        }
        let mut results = Vec::new();
        let mut successes = 0;
        let mut last_failure = None;
        for reply in iced::futures::future::join_all(requests).await {
            match reply {
                Ok(batch) => {
                    successes += 1;
                    results.extend(batch);
                }
                Err(reason) => last_failure = Some(reason),
            }
        }
        if successes == 0 {
            return Err(last_failure.unwrap_or_else(|| "No indexers available.".into()));
        }
        if results.is_empty()
            && let Some(reason) = last_failure
        {
            return Err(format!("No results from responding indexers. {reason}"));
        }
        Ok(self.rank(query, results))
    }

    fn owns(&self, hit: &Candidate) -> bool {
        if self.engine != hit.engine() {
            return false;
        }
        match (hit.origin, hit.route) {
            (Some(engine), None) => engine != Engine::Torznab && self.route(engine).is_none(),
            (None, Some(engine)) => self.route(engine).is_some(),
            (None, None) => self.engine == Engine::Torznab,
            _ => false,
        }
    }

    fn rank(&self, query: &str, mut results: Vec<Candidate>) -> Vec<Candidate> {
        let mut seen = HashSet::new();
        results.sort_by_key(|v| std::cmp::Reverse(v.seeds));
        results.retain_mut(|v| {
            if !self.accepts(v, query)
                || v.title.chars().any(char::is_control)
                || v.title.len() > 1024
            {
                return false;
            }
            if !self.owns(v) {
                return false;
            }
            if !v.magnet.is_empty() {
                if let Some(hash) = crate::sources::magnet_hash(&v.magnet) {
                    return seen.insert(format!("hash:{hash}"));
                }
                v.magnet.clear();
            }
            if !v.torrent.is_empty() {
                return seen.insert(format!("file:{}", v.torrent));
            }
            v.origin.is_some() && !v.detail.is_empty() && seen.insert(format!("page:{}", v.detail))
        });
        results.truncate(100);
        results
    }

    /// An opt-in indexer may link to its own file service. Never use a feed
    /// response to fetch arbitrary third-party URLs, even for manual adds.
    fn file_link(endpoint: &str, raw: &str) -> Option<url::Url> {
        if raw.trim().is_empty()
            || raw.len() > 8192
            || raw.contains('\\')
            || raw.chars().any(char::is_control)
        {
            return None;
        }
        let base = url::Url::parse(endpoint).ok()?;
        let link = base.join(raw.trim()).ok()?;
        if !matches!(link.scheme(), "https" | "http")
            || link.origin() != base.origin()
            || !link.username().is_empty()
            || link.password().is_some()
            || link.fragment().is_some()
        {
            return None;
        }
        Some(link)
    }

    pub async fn resolve(&self, hit: &Candidate, prefer_file: bool) -> Outcome<Input> {
        self.resolve_input(hit, prefer_file, false).await
    }
    pub async fn resolve_download(&self, hit: &Candidate) -> Outcome<Input> {
        self.resolve_input(hit, !hit.torrent.is_empty(), true).await
    }
    async fn resolve_input(
        &self,
        hit: &Candidate,
        prefer_file: bool,
        embedded: bool,
    ) -> Outcome<Input> {
        if !self.owns(hit) {
            return Err("Choose this source again.".into());
        }
        let input = if hit.origin.is_some() {
            if embedded && prefer_file && !hit.magnet.is_empty() {
                return crate::sources::direct_or_magnet(hit).await;
            }
            return crate::sources::resolve(hit, prefer_file).await;
        } else {
            if (!prefer_file || hit.torrent.is_empty()) && !hit.magnet.is_empty() {
                Input::Magnet(hit.magnet.clone())
            } else {
                let (main, extra) = match self.route(self.engine) {
                    Some(feed) => (feed.url.as_str(), &[][..]),
                    None => (self.url.as_str(), self.extra.as_slice()),
                };
                let url = std::iter::once(main)
                    .chain(extra.iter().map(|f| f.url.as_str()))
                    .filter_map(|base| endpoint(base).ok())
                    .find_map(|base| Self::file_link(&base, &hit.torrent))
                    .ok_or("The torrent link is outside this indexer.")?;
                // Resolve to the same peer that actually served this feed.
                // A changed DNS record cannot redirect a click into a LAN.
                let peer = hit.feed_peer.ok_or("Refresh this indexer before adding.")?;
                if url.port_or_known_default() != Some(peer.port()) {
                    return Err("Indexer port changed.".into());
                }
                let client = reqwest::Client::builder()
                    .no_proxy()
                    .resolve(url.host_str().ok_or("Invalid file link.")?, peer)
                    .timeout(Duration::from_secs(20))
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
                    .map_err(|_| "Unable to open torrent link.")?;
                let mut response = client
                    .get(url)
                    .send()
                    .await
                    .map_err(|_| "Could not fetch torrent file.")?;
                if embedded
                    && crate::sources::missing_file(response.status())
                    && crate::sources::magnet_hash(&hit.magnet).is_some()
                {
                    return Ok(Input::Magnet(hit.magnet.clone()));
                }
                if response.status() != reqwest::StatusCode::OK {
                    return Err(format!(
                        "Torrent file unavailable (HTTP {}).",
                        response.status()
                    ));
                }
                const MAX: usize = 16_000_000;
                if response.content_length().is_some_and(|s| s > MAX as u64) {
                    return Err("Torrent file exceeds 16 MB.".into());
                }
                let mut bytes = Vec::new();
                while let Some(chunk) = response
                    .chunk()
                    .await
                    .map_err(|_| "Incomplete torrent file.")?
                {
                    if bytes.len() + chunk.len() > MAX {
                        return Err("Torrent file exceeds 16 MB.".into());
                    }
                    bytes.extend_from_slice(&chunk);
                }
                Input::File(bytes)
            }
        };
        crate::sources::check_listing(&input, &hit.magnet)?;
        Ok(input)
    }

    async fn fetch(
        client: &reqwest::Client,
        url: &str,
        key: &str,
        query: &str,
    ) -> Outcome<Vec<Candidate>> {
        let mut req = client
            .get(url)
            .query(&[("t", "search"), ("q", query), ("limit", "100")]);
        if !key.is_empty() {
            req = req.query(&[("apikey", key)]);
        }
        let mut res = req.send().await.map_err(|_| "Could not reach indexer.")?;
        if !res.status().is_success() {
            return Err(format!("Indexer returned HTTP {}.", res.status()));
        }
        let mut body = vec![];
        while let Some(chunk) = res
            .chunk()
            .await
            .map_err(|_| "Incomplete index response.")?
        {
            if body.len() + chunk.len() > 4_000_000 {
                return Err("Indexer response too large.".into());
            }
            body.extend_from_slice(&chunk);
        }
        let peer = res.remote_addr();
        let mut items = parse(std::str::from_utf8(&body).map_err(|_| "Invalid feed encoding.")?)?;
        for hit in &mut items {
            hit.feed_peer = peer;
            hit.torrent = Self::file_link(url, &hit.torrent)
                .map(String::from)
                .unwrap_or_default();
        }
        Ok(items)
    }
    fn accepts(&self, item: &Candidate, query: &str) -> bool {
        let terms = words(&item.title);
        // Keep the provider title intact. The final filename matcher needs the
        // original tokens and runs its own stricter tests on automatic adds.
        words(query).iter().all(|w| {
            terms.contains(w)
                || episode_alias(w)
                    .is_some_and(|episode| terms.iter().any(|t| episode_alias(t) == Some(episode)))
        }) && words(&self.require).iter().all(|w| terms.contains(w))
            && !words(&self.exclude).iter().any(|w| terms.contains(w))
            && item.seeds >= self.min_seeds
            && item.bytes >= self.min_mb.saturating_mul(1_000_000)
            && (self.max_mb == 0
                || item.bytes > 0 && item.bytes <= self.max_mb.saturating_mul(1_000_000))
    }
}
fn episode_alias(token: &str) -> Option<(u32, u32)> {
    let (s, e) = token
        .strip_prefix('s')
        .and_then(|t| t.split_once('e'))
        .or_else(|| token.split_once('x'))?;
    if s.len() > 2 || e.len() > 4 || !s.bytes().chain(e.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((s.parse().ok()?, e.parse().ok()?))
}

// Manual results can have unrelated words before the show name. For automatic
// adds, only use a title that starts with the complete show and episode code.
pub fn exact_episode(title: &str, query: &str) -> bool {
    let query = words(query);
    let title = words(title);
    if query.len() < 2 || !title.starts_with(&query) {
        return false;
    }
    // Leave packs, ranges and ambiguous multi-episode results for manual review.
    !title.iter().skip(query.len()).enumerate().any(|(i, word)| {
        let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        matches!(word.as_str(), "pack" | "complete" | "batch")
            || word.strip_prefix('e').is_some_and(number)
            || word
                .strip_prefix('s')
                .and_then(|v| v.split_once('e'))
                .is_some_and(|(s, e)| number(s) && number(e))
            || (i == 0 && number(word))
    })
}

// For automatic file adds, the enclosed name must also match the query.
// A conflicting magnet display name must not override the checked listing.
pub fn automatic_input(input: &Input, query: &str) -> bool {
    match input {
        Input::Magnet(uri) => url::Url::parse(uri).is_ok_and(|uri| {
            uri.query_pairs()
                .filter(|(k, _)| k == "dn")
                .all(|(_, name)| exact_episode(&name, query))
        }),
        Input::File(bytes) => torrent_name(bytes).is_some_and(|name| exact_episode(name, query)),
    }
}
fn torrent_name(bytes: &[u8]) -> Option<&str> {
    let mut decoder = bendy::decoding::Decoder::new(bytes).with_max_depth(64);
    let mut root = decoder.next_object().ok()??.try_into_dictionary().ok()?;
    while let Some((key, value)) = root.next_pair().ok()? {
        if key != b"info" {
            continue;
        }
        let mut info = value.try_into_dictionary().ok()?;
        let mut name = None;
        while let Some((key, val)) = info.next_pair().ok()? {
            if key == b"name" || key == b"name.utf-8" {
                let v = std::str::from_utf8(val.try_into_bytes().ok()?).ok()?;
                if name.is_some_and(|previous| previous != v) {
                    return None;
                }
                name = Some(v);
            }
        }
        return name;
    }
    None
}

fn parse(body: &str) -> Outcome<Vec<Candidate>> {
    let mut r = Reader::from_str(body);
    r.config_mut().trim_text(true);
    let mut item = None::<Candidate>;
    let mut found = vec![];
    let mut feed = false;
    let mut depth = 0_u32;
    loop {
        let event = r.read_event().map_err(|_| "Malformed Torznab feed.")?;
        match &event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
        match event {
            Event::Start(ref tag) | Event::Empty(ref tag) => {
                let name = tag.local_name();
                if name.as_ref() == b"error" {
                    return Err("Indexer rejected the request. Check the endpoint and key.".into());
                }
                if name.as_ref() == b"channel" {
                    feed = true
                }
                if name.as_ref() == b"item" {
                    if item.is_some() {
                        return Err("Malformed Torznab item.".into());
                    }
                    if matches!(event, Event::Start(_)) {
                        item = Some(Candidate::default());
                    }
                    continue;
                }
                let Some(current) = &mut item else { continue };
                let attr = |key: &[u8]| {
                    tag.attributes()
                        .flatten()
                        .find(|a| a.key.as_ref() == key)
                        .and_then(|a| {
                            a.decode_and_unescape_value(r.decoder())
                                .ok()
                                .map(|v| v.into_owned())
                        })
                        .unwrap_or_default()
                };
                match name.as_ref() {
                    b"attr" => match attr(b"name").as_str() {
                        "magneturl" => current.magnet = attr(b"value"),
                        "leechers" => current.leeches = attr(b"value").parse().ok(),
                        "seeders" => current.seeds = attr(b"value").parse().unwrap_or(0),
                        "size" => current.bytes = attr(b"value").parse().unwrap_or(0),
                        _ => {}
                    },
                    b"enclosure" => {
                        if let Ok(n) = attr(b"length").parse() {
                            current.bytes = n
                        }
                        let link = attr(b"url");
                        if link.starts_with("magnet:") {
                            current.magnet = link;
                        } else if attr(b"type").eq_ignore_ascii_case("application/x-bittorrent")
                            || link
                                .split('?')
                                .next()
                                .is_some_and(|path| path.ends_with(".torrent"))
                        {
                            current.torrent = link;
                        }
                    }
                    b"title" | b"link" | b"size" if matches!(event, Event::Start(_)) => {
                        let raw = r
                            .read_text(tag.name())
                            .map_err(|_| "Invalid Torznab entry.")?;
                        depth -= 1;
                        let raw = raw.trim();
                        let v = if let Some(cdata) = raw
                            .strip_prefix("<![CDATA[")
                            .and_then(|s| s.strip_suffix("]]>"))
                        {
                            cdata.into()
                        } else {
                            unescape(raw)
                                .map_err(|_| "Invalid feed text.")?
                                .into_owned()
                        };
                        match name.as_ref() {
                            b"title" => current.title = v,
                            b"link" if v.starts_with("magnet:") => current.magnet = v,
                            b"link"
                                if current.torrent.is_empty()
                                    && (v.contains(".torrent")
                                        || v.contains("/dl/")
                                        || v.contains("/download/")
                                        || v.contains("t=get&")) =>
                            {
                                current.torrent = v
                            }
                            b"size" => current.bytes = v.parse().unwrap_or(0),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            Event::End(tag) if tag.local_name().as_ref() == b"item" => {
                if let Some(i) = item.take() {
                    found.push(i)
                }
            }
            Event::DocType(_) => return Err("Unsupported document type.".into()),
            Event::Eof => break,
            _ => {}
        }
    }
    if !feed || item.is_some() || depth != 0 {
        return Err("Expected a complete Torznab RSS feed.".into());
    }
    Ok(found)
}

impl Source {
    pub fn query(&self, l: &Library, show: u64, id: u64) -> Option<String> {
        let s = l.show(show)?;
        let e = s.episodes.iter().find(|e| e.id == id)?;
        self.rules
            .get(&show)
            .unwrap_or(&Rule::default())
            .query(l, s, e)
    }

    /// Returns the same reason shown in the editor's dry run. No network calls.
    pub fn eligible(
        &self,
        l: &Library,
        s: &Show,
        e: &Episode,
        now: DateTime<Utc>,
        catalog_runtime: Option<u64>,
    ) -> Outcome<()> {
        if l.hidden.contains(&s.id) {
            return Err("Hidden from the calendar".into());
        }
        if e.special && !l.includes_specials(s.id) {
            return Err("Specials are off".into());
        }
        if e.marks.watched_at.is_some() {
            return Err("Already watched".into());
        }
        if e.marks.downloaded {
            return Err("Already downloaded".into());
        }
        if l.transfers.values().any(|v| *v == (s.id, e.id)) {
            return Err("Transfer already linked".into());
        }
        let t = e.airs.ok_or("Air time unavailable")?;
        let rule = self.rules.get(&s.id);
        let runtime = rule
            .and_then(|r| r.runtime)
            .or(catalog_runtime.filter(|n| (1..=1440).contains(n)))
            .unwrap_or(60);
        let delay = rule.and_then(|r| r.delay).unwrap_or(self.delay);
        if !(1..=1440).contains(&runtime) || delay > 1440 {
            return Err("Check runtime and delay".into());
        }
        let eligible_at = t
            .checked_add_signed(TimeDelta::minutes((runtime + delay) as i64))
            .ok_or("Invalid air time")?;
        if now < eligible_at {
            return Err(format!(
                "Wait until {}",
                eligible_at
                    .with_timezone(&chrono::Local)
                    .format("%b %-d, %H:%M")
            ));
        }
        if now.signed_duration_since(eligible_at) > TimeDelta::days(1) {
            return Err("Outside the 24-hour search window".into());
        }
        let default = Rule::default();
        let rule = rule.unwrap_or(&default);
        rule.query(l, s, e)
            .ok_or("No safe episode number or alias")?;
        // Different series and remakes can have identical release names.
        // A link chosen manually is still permitted for either series.
        let name = words(rule.name(l, s));
        if l.shows.iter().any(|other| {
            other.id != s.id
                && words(self.rules.get(&other.id).unwrap_or(&default).name(l, other)) == name
        }) {
            return Err("Two shows share a search name. Set a distinct alias.".into());
        }
        if !rule.unique(s, e) {
            return Err("More than one episode matches. Search manually.".into());
        }
        Ok(())
    }

    pub fn due(
        &self,
        l: &Library,
        active: &HashSet<u64>,
        now: DateTime<Utc>,
        runtime: impl Fn(u64) -> Option<u64>,
    ) -> Vec<(u64, u64)> {
        let mut result = vec![];
        for s in &l.shows {
            if !active.contains(&s.id) || l.hidden.contains(&s.id) {
                continue;
            }
            for e in &s.episodes {
                let Some(t) = e.airs else { continue };
                if t > now || now.signed_duration_since(t) > TimeDelta::days(3) {
                    continue;
                }
                if self.eligible(l, s, e, now, runtime(s.id)).is_ok() {
                    result.push((t, (s.id, e.id)))
                }
            }
        }
        result.sort_unstable();
        result.into_iter().map(|(_, target)| target).collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{method, query_param},
    };
    #[tokio::test]
    async fn rules_enforce_episode_boundary_quality_size_and_hash() {
        let server = MockServer::start().await;
        let mut body = String::from("<rss><channel>");
        for (i, title, seeds) in [
            (1, "Bay.S01E01.1080p", 5),
            (1, "Bay S01E01 1080p", 20),
            (2, "Bay S01E010 1080p", 50),
            (3, "Bay S01E01 720p", 25),
            (4, "Bay S01E01 1080p sample", 40),
        ] {
            body += &format!(
                r#"<item><title>{title}</title><size>2000000</size><torznab:attr name="seeders" value="{seeds}"/><torznab:attr name="magneturl" value="magnet:?xt=urn:btih:{i:040x}&amp;dn=Bay"/></item>"#
            );
        }
        body += "</channel></rss>";
        Mock::given(method("GET"))
            .and(query_param("q", "Bay S01E01"))
            .respond_with(ResponseTemplate::new(200).set_body_string(body))
            .mount(&server)
            .await;
        let source = Source {
            url: server.uri(),
            require: "1080p".into(),
            exclude: "sample".into(),
            min_mb: 2,
            max_mb: 2,
            ..Default::default()
        };
        let r = source.search("Bay S01E01").await.unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].seeds, 20);
    }

    #[test]
    fn automatic_matches_cannot_substitute_similarly_named_shows() {
        assert!(exact_episode("Bay.S01E02.Beach", "Bay S01E02"));
        assert!(!exact_episode("The Bay S01E02", "Bay S01E02"));
        assert!(!exact_episode("Bay S01E020", "Bay S01E02"));
        assert!(!exact_episode("Bay S01E02", ""));
    }

    #[test]
    fn rejects_broken_feeds_and_decodes_cdata() {
        assert!(parse("<rss><channel><item/></channel>").is_err());
        assert!(parse("<error code='400'/>").is_err());
        assert!(parse("<!DOCTYPE rss><rss><channel/></rss>").is_err());
        let items = parse(
            r#"<rss><channel><item>
            <title> <![CDATA[Me & You]]> </title>
            <enclosure length="4200" url="magnet:?a=b&amp;c=d"/>
        </item></channel></rss>"#,
        )
        .unwrap();
        assert_eq!(items[0].title, "Me & You");
        assert_eq!(items[0].bytes, 4200);
        assert_eq!(items[0].magnet, "magnet:?a=b&c=d");
    }

    #[test]
    fn auto_queue_respects_delay_and_only_includes_eligible_episodes() {
        use tv_time_core::{Episode, Show};
        let now = Utc::now();
        let mut library = Library::default();
        let mut episodes: Vec<_> = [60, 75, 1440, 1600, 90, 90, 90, 90, 90]
            .into_iter()
            .enumerate()
            .map(|(i, minutes)| Episode {
                id: i as u64,
                title: format!("Episode {i}"),
                season: 3,
                number: Some(i as u32),
                airs: Some(now - TimeDelta::minutes(minutes)),
                special: false,
                marks: Default::default(),
            })
            .collect();
        episodes[4].special = true;
        episodes[5].marks.watched_at = Some(now);
        episodes[6].marks.downloaded = true;
        episodes[7].number = None;
        library.transfers.insert("job".to_owned(), (5, 8));
        library.specials = false;
        library.merge(Show {
            id: 5,
            name: "Bay".into(),
            episodes,
        });
        library.aliases.insert(5, "The Bay".into());
        let active = HashSet::from([5]);
        assert_eq!(
            Source::default().query(&library, 5, 1).as_deref(),
            Some("The Bay S03E01")
        );
        assert!(Source::default().query(&library, 5, 7).is_none());
        assert!(
            Source {
                delay: 15,
                ..Default::default()
            }
            .due(&library, &HashSet::new(), now, |_| None)
            .is_empty()
        );
        assert_eq!(
            Source {
                delay: 15,
                ..Default::default()
            }
            .due(&library, &active, now, |_| None),
            vec![(5, 2), (5, 1)]
        );
        assert_eq!(
            Source {
                delay: 1440,
                ..Default::default()
            }
            .due(&library, &active, now, |_| None),
            vec![(5, 3)]
        );
        library.hidden.insert(5);
        assert!(
            Source {
                delay: 15,
                ..Default::default()
            }
            .due(&library, &active, now, |_| None)
            .is_empty()
        );
    }

    #[test]
    fn source_defaults_preserve_existing_installations_and_isolate_results() {
        let source: Source = serde_json::from_str(
            r#"{"url":"","key":"","require":"","exclude":"","min_seeds":0,"min_mb":0,"max_mb":0}"#,
        )
        .unwrap();
        assert_eq!(source.engine, Engine::Torznab);
        assert!(!source.configured());
        let mut source = Source {
            engine: Engine::Nyaa,
            ..source
        };
        assert!(source.configured());
        let hit = Candidate {
            origin: Some(Engine::Nyaa),
            title: "Bay.S01E02".into(),
            torrent: "https://example.org/test.torrent".into(),
            ..Default::default()
        };
        assert_eq!(
            source
                .rank("Bay S01E02", vec![hit.clone(), hit.clone()])
                .len(),
            1
        );
        source.engine = Engine::Torznab;
        assert!(source.rank("Bay S01E02", vec![hit]).is_empty());
    }

    #[test]
    fn indexer_files_never_cross_the_configured_origin() {
        let base = "https://index.example/api";
        for link in [
            "http://index.example/x",
            "https://evil.example/x",
            "//127.0.0.1/x",
            "https://index.example:123/x",
            "https://me:index@index.example/",
            "data:text/plain,test",
            "file:///tmp/x",
        ] {
            assert!(Source::file_link(base, link).is_none(), "{link}");
        }
        assert_eq!(
            Source::file_link(base, "/get/42.torrent").unwrap().as_str(),
            "https://index.example/get/42.torrent"
        );
    }

    #[tokio::test]
    async fn mismatched_files_and_redirects_never_reach_the_client() {
        use wiremock::matchers::path;
        let server = MockServer::start().await;
        let other = MockServer::start().await;
        Mock::given(path("/feed")).respond_with(ResponseTemplate::new(200).set_body_string(
            format!(r#"<rss><channel>
                <item><title>Bay S01E02</title><link>/wrong.torrent</link><torznab:attr name="magneturl" value="magnet:?xt=urn:btih:{:040x}"/></item>
                <item><title>Bay S01E02</title><enclosure type="application/x-bittorrent" url="/redirect"/></item>
                <item><title>Bay S01E02</title><link>{}/malicious.torrent</link></item>
            </channel></rss>"#,5,other.uri())
        )).mount(&server).await;
        Mock::given(path("/wrong.torrent")).respond_with(ResponseTemplate::new(200).set_body_string("d4:infod6:lengthi1e4:name1:x12:piece lengthi16384e6:pieces20:01234567890123456789ee")).mount(&server).await;
        Mock::given(path("/redirect"))
            .respond_with(ResponseTemplate::new(302).insert_header("location", other.uri()))
            .mount(&server)
            .await;
        let src = Source {
            url: format!("{}/feed", server.uri()),
            ..Default::default()
        };
        let hits = src.search("Bay S01E02").await.unwrap();
        assert_eq!(hits.len(), 2);
        assert!(
            src.resolve(&hits[0], true)
                .await
                .unwrap_err()
                .contains("advertised")
        );
        assert!(
            src.resolve(&hits[1], true)
                .await
                .unwrap_err()
                .contains("302")
        );
        assert!(other.received_requests().await.unwrap().is_empty());
    }
}

impl Source {
    pub async fn search_all(&self, query: &str) -> Outcome<Vec<Candidate>> {
        let searches = Engine::ALL
            .into_iter()
            .filter(|e| *e != Engine::Torznab || !self.url.trim().is_empty())
            .filter(|e| {
                *e != Engine::ShowRSS
                    || words(query)
                        .iter()
                        .any(|w| w.starts_with('s') && episode_alias(w).is_some())
            })
            .map(|engine| async move {
                let mut source = self.clone();
                source.engine = engine;
                source.routes.retain(|e, _| *e == engine);
                if engine != Engine::Torznab {
                    source.url.clear();
                    source.key.clear();
                    source.extra.clear();
                }
                tokio::time::timeout(std::time::Duration::from_secs(9), source.search(query))
                    .await
                    .ok()
                    .and_then(Result::ok)
            });
        let batches = iced::futures::future::join_all(searches).await;
        combine_batches(batches)
    }
}

// Do not confuse a partial outage with a genuine zero-result search. Keep
// provider details (including private feed errors) out of a combined message.
fn combine_batches(batches: Vec<Option<Vec<Candidate>>>) -> Outcome<Vec<Candidate>> {
    let unavailable = batches.iter().filter(|batch| batch.is_none()).count();
    if unavailable == batches.len() {
        return Err("No sources responded. Try again or choose a source.".into());
    }
    let available = batches.len() - unavailable;
    let hits = merge_results(batches.into_iter().flatten().flatten().collect());
    if hits.is_empty() && unavailable > 0 {
        return Err(format!(
            "No matches from {available} responding sources ({unavailable} unavailable). Try another search or choose one source."
        ));
    }
    Ok(hits)
}

fn merge_results(mut hits: Vec<Candidate>) -> Vec<Candidate> {
    // Preserve the publisher's hash-bound enclosure over duplicate magnets.
    hits.sort_by_key(|hit| std::cmp::Reverse((hit.origin == Some(Engine::FreeFilms), hit.seeds)));
    let mut seen = HashSet::new();
    hits.retain(|hit| {
        let key = if let Some(hash) = crate::sources::magnet_hash(&hit.magnet) {
            format!("hash:{hash}")
        } else if !hit.torrent.is_empty() {
            format!("url:{}", hit.torrent)
        } else {
            format!("page:{:?}:{}", hit.origin, hit.detail)
        };
        seen.insert(key)
    });
    hits.sort_by_key(|hit| std::cmp::Reverse(hit.seeds));
    hits
}
#[test]
fn merged_sources_keep_the_best_seeded_copy_and_origin() {
    let row = |origin, seeds, hash| Candidate {
        origin: Some(origin),
        seeds,
        magnet: format!("magnet:?xt=urn:btih:{hash:040x}"),
        ..Default::default()
    };
    let hits = merge_results(vec![
        row(Engine::Knaben, 2, 1),
        row(Engine::Nyaa, 15, 2),
        row(Engine::LimeTorrents, 20, 1),
    ]);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].origin, Some(Engine::LimeTorrents));
    assert_eq!(hits[1].seeds, 15);
}

#[test]
fn partial_outage_keeps_useful_hits_and_explains_empty_results() {
    assert!(combine_batches(vec![None, None]).is_err());
    assert!(
        combine_batches(vec![Some(vec![]), Some(vec![])])
            .unwrap()
            .is_empty()
    );
    assert!(
        combine_batches(vec![Some(vec![]), None])
            .err()
            .unwrap()
            .contains("1 unavailable")
    );
    let row = Candidate {
        title: "Ubuntu".into(),
        ..Default::default()
    };
    assert_eq!(
        combine_batches(vec![None, Some(vec![row])]).unwrap().len(),
        1
    );
}

#[test]
fn alternative_episode_spellings_survive_query_filtering() {
    let source = Source::default();
    let hit = Candidate {
        title: "Sample 1x02 WEB".into(),
        ..Default::default()
    };
    assert!(source.accepts(&hit, "Sample S01E02"));
    assert!(!source.accepts(&hit, "Sample S01E20"));
    assert!(!source.accepts(&hit, "Sample S01E020"));
    assert!(!source.accepts(&hit, "Sample S02E02"));
    assert!(episode_alias("1920x1080").is_none());
}

#[tokio::test]
async fn embedded_fallback_requires_same_result_and_a_missing_enclosure() {
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    let source = Source {
        url: server.uri(),
        ..Default::default()
    };
    let magnet = format!("magnet:?xt=urn:btih:{:040x}&tr=https://tracker.invalid", 1);
    for status in [404, 410, 500, 502, 503, 504, 302, 401, 403, 429, 200] {
        let suffix = format!("/{status}");
        Mock::given(path(&suffix))
            .respond_with(ResponseTemplate::new(status).set_body_string("invalid"))
            .mount(&server)
            .await;
        let hit = Candidate {
            title: "Fixture".into(),
            magnet: magnet.clone(),
            torrent: format!("{}{suffix}", server.uri()),
            feed_peer: Some(*server.address()),
            ..Default::default()
        };
        if matches!(status, 404 | 410 | 500 | 502..=504) {
            assert!(
                matches!(source.resolve_download(&hit).await,Ok(Input::Magnet(uri)) if uri==magnet)
            );
        } else {
            assert!(source.resolve_download(&hit).await.is_err());
        }
        assert!(source.resolve(&hit, true).await.is_err());
    }
}
