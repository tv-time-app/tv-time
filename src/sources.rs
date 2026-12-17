//! Opt-in compatibility with the public search profiles from the desktop app.
//! These are fixed HTTPS origins. Do not rotate mirrors, sign in, forward
//! indexer credentials, or execute scripts from provider pages.
use crate::{indexer::Candidate, trakt::Outcome, transfers::Input};
use serde::{Deserialize, Serialize};
use url::Url;

mod html;
pub(crate) use html::magnet_hash;
mod metainfo;
#[cfg(test)]
mod tests;
mod transport;
pub(crate) use transport::missing_file;

pub(crate) fn content_id(input: &Input) -> Outcome<String> {
    metainfo::Identity::from_input(input).map(|id| id.key())
}
pub(crate) fn check_listing(input: &Input, magnet: &str) -> Outcome<()> {
    let actual = metainfo::Identity::from_input(input)?;
    if !magnet.is_empty() && !actual.matches(&metainfo::Identity::from_magnet(magnet)?) {
        return Err("File did not match the advertised info hash.".into());
    }
    Ok(())
}
pub(crate) async fn direct_or_magnet(hit: &Candidate) -> Outcome<Input> {
    let engine = hit
        .origin
        .filter(|s| !matches!(s, Engine::Torznab | Engine::KATws))
        .ok_or("Unavailable source.")?;
    let url = Url::parse(&hit.torrent).map_err(|_| "Invalid torrent link.")?;
    transport::direct_or_magnet(engine, &url, &hit.magnet).await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub enum Engine {
    #[default]
    Torznab,
    ThePirateBay,
    #[serde(rename = "1337x")]
    X1337,
    ETag,
    FileMood,
    Idope,
    KATws,
    Knaben,
    LimeTorrents,
    Nyaa,
    ShowRSS,
    #[serde(rename = "theRARBG")]
    TheRarbg,
    TorrentDownloads,
    Uindex,
    FreeFilms,
}
impl std::fmt::Display for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Torznab => "Torznab / Jackett",
            Self::ThePirateBay => "The Pirate Bay",
            Self::X1337 => "1337x + Knaben",
            Self::ETag => "ETag",
            Self::FileMood => "FileMood",
            Self::Idope => "iDope",
            Self::KATws => "KATws",
            Self::Knaben => "Knaben",
            Self::LimeTorrents => "LimeTorrents",
            Self::Nyaa => "Nyaa",
            Self::ShowRSS => "ShowRSS",
            Self::TheRarbg => "theRARBG",
            Self::TorrentDownloads => "TorrentDownloads",
            Self::Uindex => "Uindex",
            Self::FreeFilms => "WebTorrent · Free films",
        })
    }
}

impl Engine {
    pub const ALL: [Self; 14] = [
        Self::Torznab,
        Self::FreeFilms,
        Self::ThePirateBay,
        Self::X1337,
        Self::ETag,
        Self::FileMood,
        Self::Idope,
        Self::Knaben,
        Self::LimeTorrents,
        Self::Nyaa,
        Self::ShowRSS,
        Self::TheRarbg,
        Self::TorrentDownloads,
        Self::Uindex,
    ];

    pub(crate) fn supports_feed(self) -> bool {
        matches!(
            self,
            Self::ETag | Self::TorrentDownloads | Self::Uindex | Self::Idope | Self::X1337
        )
    }

    fn base(self) -> Outcome<Url> {
        let host = match self {
            Self::Torznab => return Err("Choose a configured Torznab feed.".into()),
            Self::ThePirateBay => "thepiratebay0.org",
            Self::X1337 => "1337x.to",
            Self::ETag => "extratorrent.st",
            Self::FileMood => "filemood.com",
            Self::Idope => "idope.me",
            Self::KATws => return Err("KATws is retired. Select another source.".into()),
            Self::Knaben => "knaben.org",
            Self::LimeTorrents => "www.limetorrents.fun",
            Self::Nyaa => "nyaa.si",
            Self::ShowRSS => "showrss.info",
            Self::TheRarbg => "therarbg.to",
            Self::TorrentDownloads => "www.torrentdownloads.pro",
            Self::Uindex => "uindex.org",
            Self::FreeFilms => "webtorrent.io",
        };
        Url::parse(&format!("https://{host}/")).map_err(|_| "Invalid source origin.".into())
    }

    /// Public search URLs are separate from configured indexer URLs. Never
    /// launch a parked domain, nor expose an indexer's URL or key.
    pub(crate) fn browser_url(self, query: &str) -> Outcome<Url> {
        match self {
            Self::Torznab => Err("Use your configured Torznab indexer.".into()),
            Self::KATws => Err("KATws is retired. Select another source.".into()),
            Self::TheRarbg => self
                .base()?
                .join(&format!(
                    "get-posts/keywords:{}:order:-se/",
                    Self::keywords(query)?
                ))
                .map_err(|_| "Invalid search query.".into()),
            _ => self.search_url(query),
        }
    }
    fn keywords(query: &str) -> Outcome<String> {
        let query = query.trim();
        if !query.chars().any(char::is_alphanumeric)
            || query.len() > 512
            || query.chars().any(char::is_control)
        {
            return Err("Enter a show or episode to search for.".into());
        }
        Ok(url::form_urlencoded::byte_serialize(query.as_bytes())
            .collect::<String>()
            .replace('+', "%20"))
    }
    fn search_url(self, query: &str) -> Outcome<Url> {
        let query = query.trim();
        let q = Self::keywords(query)?;
        let path = match self {
            Self::Torznab => return Err("Choose a configured Torznab feed.".into()),
            Self::ThePirateBay => format!("search/{q}/0/7/0"),
            Self::X1337 => format!("sort-search/{q}/seeders/desc/1/"),
            Self::ETag => format!("search/?search={q}&srt=seeds&order=desc&new=1&x=0&y=0"),
            Self::FileMood => {
                let lower = query.to_lowercase();
                let value =
                    url::form_urlencoded::byte_serialize(lower.as_bytes()).collect::<String>();
                format!("result?q={value}+in:title")
            }
            Self::Idope => format!("torrent-list/{q}/?o=-1"),
            Self::KATws => return Err("KATws is retired. Select another source.".into()),
            Self::Knaben => format!("search/{q}/0/1/seeders"),
            Self::LimeTorrents => format!("search/all/{q}/seeds/1/"),
            Self::Nyaa => format!("?q={q}&f=0&c=0_0&s=seeders&o=desc"),
            Self::ShowRSS => "browse".into(),
            Self::FreeFilms => "free-torrents".into(),
            Self::TheRarbg => {
                format!("get-posts/order:-se:keywords:{q}:paginate_by:100:format:json/")
            }
            Self::TorrentDownloads => format!("search/?search={q}"),
            Self::Uindex => format!("search.php?search={q}"),
        };
        self.base()?
            .join(&path)
            .map_err(|_| "Invalid search query.".into())
    }
    fn needs_details(self) -> bool {
        matches!(
            self,
            Self::X1337 | Self::LimeTorrents | Self::TheRarbg | Self::TorrentDownloads
        )
    }

    pub async fn search(self, query: &str) -> Outcome<Vec<Candidate>> {
        // The former KATws domain has changed hands. Keep the profile
        // readable for old saved settings, without sending any query.
        self.browser_url(query)?;
        let direct = self.search_with(query, &transport::Public);
        if self != Self::X1337 {
            return direct.await;
        }
        // Leave time within the combined deadline for the independent index.
        match tokio::time::timeout(std::time::Duration::from_secs(4), direct).await {
            Ok(Ok(rows)) => Ok(rows),
            _ => indexed_1337(&transport::indexed_1337(query).await?),
        }
    }
    async fn search_with(
        self,
        query: &str,
        fetch: &impl transport::Fetch,
    ) -> Outcome<Vec<Candidate>> {
        let mut url = self.search_url(query)?;
        if self == Self::TheRarbg {
            return rarbg(&transport::html(fetch, self, &url).await?);
        }
        let show = (self == Self::ShowRSS)
            .then(|| html::ShowQuery::new(query))
            .transpose()?;
        let mut page = transport::html(fetch, self, &url).await?;
        if let Some(show) = &show {
            let Some(id) = show.show_id(&page)? else {
                return Ok(vec![]);
            };
            url = self
                .base()?
                .join(&format!("browse/{id}"))
                .map_err(|_| "Invalid ShowRSS series.")?;
            page = transport::html(fetch, self, &url).await?;
        }
        let mut hits = html::parse(self, &url, &page)?;
        if self == Self::FreeFilms {
            let terms = crate::indexer::words(query);
            hits.retain(|item| {
                let title = crate::indexer::words(&item.title);
                terms.iter().all(|t| title.contains(t))
            });
        }
        if let Some(show) = show {
            hits.retain_mut(|item| show.normalize(&mut item.title));
        }
        Ok(hits)
    }
}

fn indexed_1337(body: &[u8]) -> Outcome<Vec<Candidate>> {
    #[derive(Deserialize)]
    struct Page {
        hits: Vec<serde_json::Value>,
    }
    let page: Page = serde_json::from_slice(body).map_err(|_| "Invalid Knaben response.")?;
    let empty = page.hits.is_empty();
    let hits: Vec<_> = page
        .hits
        .into_iter()
        .take(100)
        .filter_map(|row| {
            let title = row["title"].as_str()?.trim();
            let magnet = row["magnetUrl"].as_str()?;
            let hash = row["hash"].as_str()?;
            if row["trackerId"].as_str()? != "1337x"
                || title.is_empty()
                || title.len() > 1024
                || title.chars().any(char::is_control)
                || hash.len() != 40
                || !magnet_hash(magnet)?.eq_ignore_ascii_case(hash)
            {
                return None;
            }
            Some(Candidate {
                origin: Some(Engine::X1337),
                via_knaben: true,
                title: title.to_owned(),
                magnet: magnet.to_owned(),
                seeds: row["liveSeeders"]
                    .as_u64()
                    .or_else(|| row["seeders"].as_u64())
                    .unwrap_or_default(),
                leeches: row["livePeers"].as_u64().or_else(|| row["peers"].as_u64()),
                bytes: row["bytes"].as_u64().unwrap_or_default(),
                ..Default::default()
            })
        })
        .collect();
    if !empty && hits.is_empty() {
        return Err("No verified 1337x listings in the index.".into());
    }
    Ok(hits)
}

fn rarbg(body: &str) -> Outcome<Vec<Candidate>> {
    #[derive(Deserialize)]
    struct Page {
        results: Vec<serde_json::Value>,
    }
    let page: Page = serde_json::from_str(body)
        .map_err(|_| "theRARBG did not return a search feed. Try the browser or another source.")?;
    let empty = page.results.is_empty();
    let hits: Vec<_> = page
        .results
        .into_iter()
        .take(500)
        .filter_map(|row| {
            let hash = row["h"].as_str()?;
            let title = row["n"].as_str()?.trim();
            if hash.len() != 40
                || !hash.bytes().all(|b| b.is_ascii_hexdigit())
                || title.is_empty()
                || title.len() > 1024
                || title.chars().any(char::is_control)
            {
                return None;
            }
            Some(Candidate {
                origin: Some(Engine::TheRarbg),
                title: title.to_owned(),
                magnet: format!("magnet:?xt=urn:btih:{hash}"),
                seeds: row["se"].as_u64().unwrap_or_default(),
                leeches: row["le"].as_u64(),
                bytes: row["s"].as_u64().unwrap_or_default(),
                ..Default::default()
            })
        })
        .collect();
    if hits.is_empty() && !empty {
        return Err("theRARBG returned no valid listings.".into());
    }
    Ok(hits)
}

fn cache_url(hash: &str) -> String {
    format!(
        "https://itorrents.net/torrent/{}.torrent",
        hash.to_ascii_uppercase()
    )
}

/// Explicit conversion sends just the selected hash. Never send the
/// display name, source, web seeds, or tracker list to the cache.
pub(crate) async fn magnet_file(magnet: &str) -> Outcome<Input> {
    let hash = magnet_hash(magnet.trim()).ok_or("Paste one magnet with a valid v1 info hash.")?;
    if hash.len() != 40 {
        return Err("Choose a direct file for v2 metadata.".into());
    }
    let input = transport::cached_file(&hash).await?;
    check_listing(&input, magnet)?;
    Ok(input)
}

/// Keep detail and metadata requests out of search. Only resolve a selected
/// entry. A failed file verification must never fall through to another job.
pub async fn resolve(hit: &Candidate, prefer_file: bool) -> Outcome<Input> {
    if hit.origin == Some(Engine::KATws) {
        return Err("KATws is retired. Select another source.".into());
    }
    resolve_with(hit, prefer_file, &transport::Public).await
}
async fn resolve_with(
    hit: &Candidate,
    prefer_file: bool,
    fetch: &impl transport::Fetch,
) -> Outcome<Input> {
    let engine = hit
        .origin
        .filter(|e| *e != Engine::Torznab)
        .ok_or("Not a public source result.")?;
    let mut magnet = hit.magnet.clone();
    let mut torrent = hit.torrent.clone();
    if engine.needs_details()
        && !hit.detail.is_empty()
        && torrent.is_empty()
        && (prefer_file || magnet.is_empty())
    {
        let url = Url::parse(&hit.detail).map_err(|_| "Invalid result link.")?;
        let page = transport::html(fetch, engine, &url).await?;
        let (detail_magnet, detail_file) = html::details(engine, &url, &page)?;
        if !detail_magnet.is_empty() {
            if !magnet.is_empty()
                && metainfo::Identity::from_magnet(&magnet)?
                    != metainfo::Identity::from_magnet(&detail_magnet)?
            {
                return Err("The selected result changed. Search again.".into());
            }
            magnet = detail_magnet;
        }
        if torrent.is_empty() {
            torrent = detail_file;
        }
    }
    let expected = if magnet.is_empty() {
        None
    } else {
        Some(Input::Magnet(magnet.clone()).hash()?)
    };
    if !prefer_file && expected.is_some() {
        return Ok(Input::Magnet(magnet));
    }
    if torrent.is_empty()
        && let Some(hash) = &expected
    {
        if hash.len() != 40 {
            return Err(
                "This source has a v2 magnet only. Select a direct file or use the magnet.".into(),
            );
        }
        torrent = cache_url(hash);
    }
    if torrent.is_empty() {
        return Err("This source did not offer a usable file or magnet.".into());
    }
    let url = Url::parse(&torrent).map_err(|_| "Invalid torrent link.")?;
    let file = transport::file(fetch, engine, &url, expected.as_deref()).await?;
    if !magnet.is_empty() {
        check_listing(&file, &magnet)?;
    }
    Ok(file)
}

/// An optional diagnostic that never sends the user's search, follows a
/// result, resolves a file, or connects to peers. Only counts are printed.
#[cfg(test)]
#[tokio::test]
#[ignore = "Read-only public search on the public sources, using a fixed query."]
async fn live_source_availability() {
    let mut checks = tokio::task::JoinSet::new();
    for engine in Engine::ALL.into_iter().filter(|e| *e != Engine::Torznab) {
        checks.spawn(async move {
            let query = if engine == Engine::ShowRSS {
                "Ubuntu S01E01"
            } else {
                "Ubuntu"
            };
            let result = engine.search(query).await;
            (engine, result.map(|hits| hits.len()))
        });
    }
    let mut reachable = 0;
    while let Some(check) = checks.join_next().await {
        let (engine, result) = check.unwrap();
        match result {
            Ok(n) => {
                reachable += 1;
                println!("{engine} returned {n} entries");
            }
            Err(reason) => println!("{engine} unavailable: {reason}"),
        }
    }
    assert!(reachable > 0, "No engine returned a recognizable response.");
}
