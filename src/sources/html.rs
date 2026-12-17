//! Parse inert public result pages. Only known page structures may yield a
//! result. Never execute embedded scripts, accept forms or follow mirror lists.
use super::{Candidate, Engine, Outcome, Url, metainfo::Identity, transport};
use crate::indexer::words;
use scraper::{ElementRef, Html, Selector};

fn css(selector: &str) -> Selector {
    Selector::parse(selector).expect("source selector is constant")
}
fn one<'a>(row: ElementRef<'a>, selector: &str) -> Option<ElementRef<'a>> {
    row.select(&css(selector)).next()
}
fn text(el: ElementRef<'_>) -> String {
    el.text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}
fn field(el: ElementRef<'_>, selector: &str) -> String {
    one(el, selector).map(text).unwrap_or_default()
}

fn bytes(s: &str) -> u64 {
    let mut parts = s.split_whitespace();
    while let Some(token) = parts.next() {
        if !token.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let end = token
            .find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')
            .unwrap_or(token.len());
        let number = &token[..end];
        let unit = if end == token.len() {
            parts.clone().next().unwrap_or_default()
        } else {
            &token[end..]
        };
        let unit = unit.trim_end_matches([',', ';']).to_ascii_lowercase();
        let factor = match unit.as_str() {
            "b" | "bytes" => 1.0,
            "kb" => 1e3,
            "mb" => 1e6,
            "gb" => 1e9,
            "tb" => 1e12,
            "kib" => 1024.0,
            "mib" => 1048576.0,
            "gib" => 1073741824.0,
            "tib" => 1099511627776.0,
            _ => continue,
        };
        let normalized =
            if number.contains('.') || number.split_once(',').is_some_and(|(_, v)| v.len() == 3) {
                number.replace(',', "")
            } else {
                number.replace(',', ".")
            };
        if let Ok(n) = normalized.parse::<f64>()
            && n.is_finite()
        {
            return (n * factor).round() as u64;
        }
    }
    0
}
fn seeds(s: &str) -> u64 {
    s.trim()
        .split(['/', ' '])
        .next()
        .unwrap_or_default()
        .replace(',', "")
        .parse()
        .unwrap_or_default()
}

struct Layout {
    row: &'static str,
    name: &'static str,
    size: &'static str,
    seeds: &'static str,
}
impl Layout {
    fn of(engine: Engine) -> Outcome<Self> {
        use Engine::*;
        let (row, name, size, seeds) = match engine {
            Torznab | ShowRSS | FreeFilms => return Err("Expected an HTML index.".into()),
            ThePirateBay => (
                "#searchResult tr",
                "td a.detLink, td:nth-child(2) div a",
                ".detDesc",
                "td:nth-child(3)",
            ),
            X1337 => (
                "tr",
                "td.coll-1 a[href*='/torrent/']",
                "td.coll-4",
                "td.coll-2",
            ),
            ETag => (
                "tr[class^='tl']",
                "a[href*='/torrent/']",
                "td:nth-last-child(4)",
                ".sy, .sn",
            ),
            FileMood => ("table tr", "a[title][href]", ".dn-size", ".dn-status"),
            Idope => (
                ".resultdiv",
                ".resultdivtopname",
                ".resultdivbottonlength",
                ".resultdivbottonseed",
            ),
            KATws => return Err("KATws is retired.".into()),
            Knaben => (
                "tr[data-id]",
                "td:nth-child(2) a",
                "td:nth-child(3)",
                "td:nth-child(5)",
            ),
            LimeTorrents => (
                "tr[bgcolor], table.table2 tr",
                "div.tt-name a[href^='/'][href*='torrent-'], td div a:nth-of-type(2)",
                "td:nth-child(3)",
                "td:nth-child(4)",
            ),
            Nyaa => (
                "tr",
                "td:nth-child(2) a:last-of-type",
                "td:nth-child(4)",
                "td:nth-child(6)",
            ),
            TheRarbg => ("tr.list-entry", "a[href*='/post-detail/']", "td.s", "td.se"),
            TorrentDownloads => (
                "div[class*='grey_bar3'], div.inner_container > div",
                "p a[href*='/torrent/']",
                "span:nth-of-type(4)",
                "span:nth-of-type(3)",
            ),
            Uindex => (
                "table.sr-table tr, table.uk-table tr",
                "a[href*='/details.php?id=']",
                ".sr-col-size, td.c-size",
                ".sr-col-seeders, td.c-seed",
            ),
        };
        Ok(Self {
            row,
            name,
            size,
            seeds,
        })
    }
}

pub(crate) fn magnet_hash(s: &str) -> Option<String> {
    identity(s).map(|id| id.key())
}
fn identity(s: &str) -> Option<Identity> {
    if s.len() > 8192 || !s.starts_with("magnet:?") {
        return None;
    }
    Identity::from_magnet(s).ok()
}
fn hash_token(value: &str) -> Option<&str> {
    value
        .split(|c: char| !c.is_ascii_alphanumeric())
        .find(|part| part.len() == 40 && part.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn links(engine: Engine, url: &Url, row: ElementRef<'_>) -> Outcome<(String, String)> {
    let mut magnet = String::new();
    let mut torrent = String::new();
    let mut previous = None;
    for item in row.select(&css("a[href]")) {
        let raw = item.attr("href").unwrap_or_default().trim();
        if let Some(hash) = identity(raw) {
            if previous.as_ref().is_some_and(|prev| prev != &hash) {
                return Err("Ambiguous source result.".into());
            }
            previous = Some(hash);
            magnet = raw.to_owned();
        } else if let Some(link) = transport::link(engine, url, raw, true) {
            if !torrent.is_empty() && torrent != link {
                return Err("Ambiguous torrent links.".into());
            }
            torrent = link;
        }
    }
    if magnet.is_empty() {
        let token = match engine {
            Engine::Idope => field(row, ".hideinfohash"),
            Engine::FileMood => one(row, "a[title][href]")
                .and_then(|a| a.attr("href"))
                .unwrap_or_default()
                .to_owned(),
            _ => String::new(),
        };
        if let Some(hash) = hash_token(&token) {
            magnet = format!("magnet:?xt=urn:btih:{hash}")
        }
    }
    Ok((magnet, torrent))
}
fn row(engine: Engine, url: &Url, layout: &Layout, el: ElementRef<'_>) -> Option<Candidate> {
    let anchor = one(el, layout.name)?;
    let title = if engine == Engine::FileMood {
        anchor.attr("title")?.trim().to_string()
    } else {
        text(anchor)
    };
    if title.is_empty() || title.len() > 1024 {
        return None;
    }
    let (magnet, torrent) = links(engine, url, el).ok()?;
    let detail = if engine.needs_details() {
        anchor
            .attr("href")
            .and_then(|href| transport::link(engine, url, href, false))
            .filter(|link| link != url.as_str())
            .unwrap_or_default()
    } else {
        String::new()
    };
    if magnet.is_empty() && torrent.is_empty() && detail.is_empty() {
        return None;
    }
    let peer_cell = match engine {
        Engine::ThePirateBay => "td:nth-child(4)",
        Engine::Knaben => "td:nth-child(6)",
        Engine::Nyaa => "td:nth-child(7)",
        Engine::LimeTorrents => "td:nth-child(5)",
        Engine::X1337 => "td.coll-3",
        Engine::TheRarbg => "td.le",
        Engine::ETag => "td.ly, td.ln",
        Engine::Uindex => ".sr-col-leechers, td.c-leech",
        Engine::TorrentDownloads => "span:nth-of-type(2)",
        _ => "",
    };
    let leeches = if engine == Engine::FileMood {
        field(el, layout.seeds)
            .split_once('/')
            .and_then(|(_, n)| n.trim().replace(',', "").parse().ok())
    } else if peer_cell.is_empty() {
        None
    } else {
        field(el, peer_cell).replace(',', "").trim().parse().ok()
    };
    Some(Candidate {
        leeches,
        origin: Some(engine),
        title,
        seeds: seeds(&field(el, layout.seeds)),
        bytes: bytes(&field(el, layout.size)),
        magnet,
        torrent,
        detail,
        ..Default::default()
    })
}

fn has_no_results(doc: &Html) -> bool {
    let Some(body) = doc.select(&css("body")).next() else {
        return false;
    };
    let s = text(body).to_lowercase();
    [
        "no results",
        "no torrents found",
        "nothing found",
        "did not match",
        "no matches",
    ]
    .iter()
    .any(|msg| s.contains(msg))
}

pub(super) fn parse(engine: Engine, url: &Url, page: &str) -> Outcome<Vec<Candidate>> {
    let doc = Html::parse_document(page);
    let mut out = Vec::new();
    if engine == Engine::FreeFilms {
        // The catalog has no search endpoint. Filter its film entries locally.
        // Bind every link to the hash in the same list item and discard
        // unrelated links, including the separate audio collection.
        for el in doc.select(&css("li > p")).take(100) {
            let Some(title) = el
                .text()
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 256)
            else {
                continue;
            };
            let Ok((magnet, torrent)) = links(engine, url, el) else {
                continue;
            };
            if !torrent.starts_with("https://webtorrent.io/torrents/")
                || torrent.ends_with("/wired-cd.torrent")
                || magnet_hash(&magnet).is_none()
            {
                continue;
            }
            out.push(Candidate {
                origin: Some(engine),
                title: title.into(),
                magnet,
                torrent,
                ..Default::default()
            });
        }
    } else if engine == Engine::ShowRSS {
        for el in doc.select(&css("ul.user-timeline li a[href]")).take(500) {
            let magnet = el.attr("href").unwrap_or_default();
            let title = text(el);
            if !title.is_empty() && magnet_hash(magnet).is_some() {
                out.push(Candidate {
                    origin: Some(engine),
                    title,
                    magnet: magnet.into(),
                    ..Default::default()
                });
            }
        }
    } else {
        let layout = Layout::of(engine)?;
        out.extend(
            doc.select(&css(layout.row))
                .take(500)
                .filter_map(|el| row(engine, url, &layout, el)),
        );
    }
    if out.is_empty() {
        let title = doc
            .select(&css("title, noscript"))
            .map(text)
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();
        if title.contains("just a moment")
            || title.contains("enable javascript")
            || title.contains("checking your browser")
            || title.contains("one moment...")
        {
            return Err(format!(
                "{engine} needs a browser. Open the search in your browser or choose another source."
            ));
        }
    }
    if out.is_empty() && !has_no_results(&doc) {
        return Err(format!(
            "{engine} did not return a recognized results page. Try another source."
        ));
    }
    Ok(out)
}

pub(super) fn details(engine: Engine, url: &Url, page: &str) -> Outcome<(String, String)> {
    let scope = match engine {
        Engine::X1337 => ".no-top-radius",
        Engine::TorrentDownloads => ".inner_container",
        Engine::LimeTorrents => ".torrentinfo",
        Engine::TheRarbg => "div.dl",
        _ => return Err("This source does not use a detail page.".into()),
    };
    let doc = Html::parse_document(page);
    let scope = css(scope);
    let mut candidates = doc.select(&scope);
    let area = candidates
        .next()
        .ok_or("The download section is unavailable.")?;
    if candidates.next().is_some() {
        return Err("Multiple download sections found. Search again.".into());
    }
    let pair = links(engine, url, area)?;
    if pair.0.is_empty() && pair.1.is_empty() {
        return Err("This result has no supported link.".into());
    }
    Ok(pair)
}

// ShowRSS uses forms such as 1×02 in its timeline. Preserve the episode
// token from the request so the same filters work across providers.
pub(super) struct ShowQuery {
    name: Vec<String>,
    code: String,
    season: u16,
    episode: u16,
}
impl ShowQuery {
    pub(super) fn new(query: &str) -> Outcome<Self> {
        let tokens = words(query);
        let code = tokens
            .iter()
            .position(|s| {
                s.strip_prefix('s')
                    .and_then(|s| s.split_once('e'))
                    .is_some_and(|(s, e)| {
                        (1..=2).contains(&s.len())
                            && (1..=3).contains(&e.len())
                            && s.bytes().chain(e.bytes()).all(|v| v.is_ascii_digit())
                    })
            })
            .filter(|p| *p > 0)
            .ok_or("ShowRSS needs a show name and episode code such as S01E02.")?;
        let token = tokens[code].to_ascii_uppercase();
        let (s, e) = token[1..]
            .split_once('E')
            .ok_or("Expected an episode number.")?;
        let season = s.parse().map_err(|_| "Invalid season number.")?;
        let episode = e.parse().map_err(|_| "Invalid episode number.")?;
        Ok(Self {
            name: tokens[..code].to_owned(),
            code: token,
            season,
            episode,
        })
    }
    pub(super) fn normalize(&self, title: &mut String) -> bool {
        let mut pos = 0;
        for token in title.split(|c: char| !c.is_alphanumeric() && c != '×') {
            let relative = title[pos..].find(token).unwrap_or_default();
            let start = pos + relative;
            pos = start + token.len();
            if token.eq_ignore_ascii_case(&self.code) {
                return true;
            }
            if let Some((season, episode)) = token.split_once(['×', 'x', 'X'])
                && season.parse::<u16>().ok() == Some(self.season)
                && episode.parse::<u16>().ok() == Some(self.episode)
            {
                title.replace_range(start..pos, &self.code);
                return true;
            }
        }
        false
    }
    pub(super) fn show_id(&self, page: &str) -> Outcome<Option<u64>> {
        let doc = Html::parse_document(page);
        let options = css("select option[value]");
        let mut options = doc.select(&options).peekable();
        if options.peek().is_none() {
            return Err("ShowRSS series catalog unavailable.".into());
        }
        let mut found = None;
        for item in options {
            if words(&text(item)) == self.name {
                let id = item
                    .attr("value")
                    .and_then(|v| v.parse::<u64>().ok())
                    .filter(|v| *v != 0)
                    .ok_or("Invalid ShowRSS series identifier.")?;
                if found.is_some_and(|existing| existing != id) {
                    return Err("Several shows share that title. Include a year.".into());
                }
                found = Some(id)
            }
        }
        Ok(found)
    }
}
