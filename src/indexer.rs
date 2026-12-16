//! Search a user-configured Torznab endpoint. No bundled search services.
use crate::{
    trakt::Outcome,
    transfers::{Input, endpoint},
};
use airlume_core::Library;
use chrono::{DateTime, TimeDelta, Utc};
use quick_xml::{Reader, escape::unescape, events::Event};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, time::Duration};

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Source {
    pub url: String,
    pub key: String,
    pub require: String,
    pub exclude: String,
    pub min_seeds: u64,
    pub min_mb: u64,
    pub max_mb: u64,
    #[serde(default)]
    pub delay: u64,
}
#[derive(Clone, Default)]
pub struct Candidate {
    pub title: String,
    pub seeds: u64,
    pub bytes: u64,
    pub magnet: String,
}
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|v| !v.is_empty())
        .map(str::to_lowercase)
        .collect()
}
impl Source {
    pub fn validate(&self) -> Outcome<String> {
        if self.max_mb > 0 && self.min_mb > self.max_mb {
            return Err("Maximum size must be at least the minimum size.".into());
        }
        if self.delay > 1440 {
            return Err("Use a delay of up to 1,440 minutes.".into());
        }
        endpoint(&self.url)
    }

    pub async fn search(&self, query: &str) -> Outcome<Vec<Candidate>> {
        let url = self.validate()?;
        let query = query.trim();
        if words(query).is_empty() {
            return Err("Enter a search term.".into());
        }
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| e.to_string())?;
        let mut req = client
            .get(url)
            .query(&[("t", "search"), ("q", query), ("limit", "100")]);
        if !self.key.is_empty() {
            req = req.query(&[("apikey", &self.key)]);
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
        let mut results = parse(std::str::from_utf8(&body).map_err(|_| "Invalid feed encoding.")?)?;
        let mut seen = HashSet::new();
        results.sort_by_key(|v| std::cmp::Reverse(v.seeds));
        results.retain(|v| {
            self.accepts(v, query)
                && Input::Magnet(v.magnet.clone())
                    .hash()
                    .is_ok_and(|h| seen.insert(h))
        });
        results.truncate(100);
        Ok(results)
    }
    fn accepts(&self, item: &Candidate, query: &str) -> bool {
        let terms = words(&item.title);
        words(query)
            .iter()
            .chain(words(&self.require).iter())
            .all(|w| terms.contains(w))
            && !words(&self.exclude).iter().any(|w| terms.contains(w))
            && item.seeds >= self.min_seeds
            && item.bytes >= self.min_mb.saturating_mul(1_000_000)
            && (self.max_mb == 0
                || item.bytes > 0 && item.bytes <= self.max_mb.saturating_mul(1_000_000))
    }
}
// Manual results can have unrelated words before the show name. For automatic
// adds, only use a title that starts with the complete show and episode code.
pub fn exact_episode(title: &str, query: &str) -> bool {
    let query = words(query);
    query.len() > 1 && words(title).starts_with(&query)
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
                        "seeders" => current.seeds = attr(b"value").parse().unwrap_or(0),
                        "size" => current.bytes = attr(b"value").parse().unwrap_or(0),
                        _ => {}
                    },
                    b"enclosure" => {
                        if let Ok(n) = attr(b"length").parse() {
                            current.bytes = n
                        }
                        if attr(b"url").starts_with("magnet:") {
                            current.magnet = attr(b"url");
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

pub fn query(l: &Library, show: u64, id: u64) -> Option<String> {
    let s = l.show(show)?;
    let ep = s.episodes.iter().find(|e| e.id == id)?;
    ep.number?;
    let name = l
        .aliases
        .get(&show)
        .filter(|name| !words(name).is_empty())
        .unwrap_or(&s.name);
    if words(name).is_empty() {
        return None;
    }
    Some(format!("{name} {}", ep.code()))
}
pub fn due(l: &Library, active: &HashSet<u64>, now: DateTime<Utc>, delay: u64) -> Vec<(u64, u64)> {
    // Episode metadata has no runtime. Wait one hour plus the configured
    // delay, then give each episode 24 hours to find a suitable source.
    let latest = now - TimeDelta::minutes(60 + delay.min(1440) as i64);
    let earliest = latest - TimeDelta::days(1);
    let mut result = vec![];
    for s in &l.shows {
        if !active.contains(&s.id) || l.hidden.contains(&s.id) {
            continue;
        }
        for e in &s.episodes {
            let Some(t) = e.airs else { continue };
            let target = (s.id, e.id);
            if t > latest
                || t < earliest
                || e.number.is_none()
                || e.special && !l.specials
                || e.marks.watched_at.is_some()
                || e.marks.downloaded
                || l.transfers.values().any(|v| *v == target)
            {
                continue;
            }
            result.push((t, target))
        }
    }
    result.sort_unstable();
    result.into_iter().map(|(_, target)| target).collect()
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
        use airlume_core::{Episode, Show};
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
        assert_eq!(query(&library, 5, 1).as_deref(), Some("The Bay S03E01"));
        assert!(query(&library, 5, 7).is_none());
        assert!(due(&library, &HashSet::new(), now, 15).is_empty());
        assert_eq!(due(&library, &active, now, 15), vec![(5, 2), (5, 1)]);
        assert_eq!(due(&library, &active, now, 1440), vec![(5, 3)]);
        library.hidden.insert(5);
        assert!(due(&library, &active, now, 15).is_empty());
    }
}
