//! Search settings that belong to a connection, never to a library export.
//! The same resolver is used by episode links, the dry run and the auto queue.
mod xem;
use crate::{
    App, Msg,
    indexer::{Source, words},
    integrations::{Event, msg},
    trakt::Outcome,
};
use chrono::{Local, Utc};
use iced::{
    Alignment::Center,
    Element, Fill,
    widget::{button, column, pick_list, row, space, text, text_input},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tv_time_core::{Episode, Library, Show};
pub use xem::{Xem, XemEvent};

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Feed {
    pub url: String,
    pub key: String,
}

#[derive(Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub enum Numbering {
    #[default]
    Standard,
    Date,
    Absolute,
}
impl std::fmt::Display for Numbering {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Standard => "Season & episode",
            Self::Date => "Local air date",
            Self::Absolute => "Absolute number",
        })
    }
}

#[derive(Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub enum Quality {
    #[default]
    Inherit,
    Hd,
    FullHd,
    UltraHd,
}
impl Quality {
    fn tag(self) -> Option<&'static str> {
        match self {
            Self::Inherit => None,
            Self::Hd => Some("720p"),
            Self::FullHd => Some("1080p"),
            Self::UltraHd => Some("2160p"),
        }
    }
}
impl std::fmt::Display for Quality {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.tag().unwrap_or("Default quality"))
    }
}

#[derive(Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Rule {
    #[serde(default)]
    pub destination: crate::transfers::Destination,
    alias: String,
    numbering: Numbering,
    // Explicit corrections take precedence over calculated episode numbers.
    codes: BTreeMap<u64, String>,
    quality: Quality,
    require: String,
    exclude: String,
    pub runtime: Option<u64>,
    pub delay: Option<u64>,
    seeds: Option<u64>,
    min: Option<u64>,
    max: Option<u64>,
}

fn episode_code(raw: &str) -> Option<String> {
    let value = raw.trim().to_ascii_uppercase();
    let (s, e) = value.strip_prefix('S')?.split_once('E')?;
    if ![s, e]
        .iter()
        .all(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some(format!(
        "S{:02}E{:02}",
        s.parse::<u32>().ok()?,
        e.parse::<u32>().ok()?
    ))
}

// Never guess a sequence across a gap. The catalog is sorted by season and
// episode, but may contain partial earlier seasons or specials.
fn absolute(show: &Show, ep: &Episode) -> Option<u32> {
    let mut prev = (1_u32, 0_u32);
    let mut count = 0u32;
    for item in show.episodes.iter().filter(|e| !e.special && e.season != 0) {
        let n = item.number?;
        if !(item.season == prev.0 && n == prev.1.checked_add(1)?
            || item.season == prev.0.checked_add(1)? && prev.1 > 0 && n == 1)
        {
            return None;
        }
        count += 1;
        if item.id == ep.id {
            return Some(count);
        }
        prev = (item.season, n);
    }
    None
}

impl Rule {
    pub fn name<'a>(&'a self, library: &'a Library, show: &'a Show) -> &'a str {
        if self.alias.trim().is_empty() {
            library
                .aliases
                .get(&show.id)
                .filter(|a| !words(a).is_empty())
                .unwrap_or(&show.name)
                .trim()
        } else {
            self.alias.trim()
        }
    }
    pub fn query(&self, library: &Library, show: &Show, ep: &Episode) -> Option<String> {
        let name = self.name(library, show);
        if words(name).is_empty() {
            return None;
        }
        let code = if let Some(value) = self.codes.get(&ep.id) {
            episode_code(value)?
        } else {
            match self.numbering {
                Numbering::Standard => {
                    ep.number?;
                    ep.code()
                }
                Numbering::Date => ep
                    .airs?
                    .with_timezone(&Local)
                    .format("%Y %m %d")
                    .to_string(),
                Numbering::Absolute => format!("{:03}", absolute(show, ep)?),
            }
        };
        Some(format!("{name} {code}"))
    }
    // A date may describe a double premiere and two user corrections may refer
    // to the same release. In both cases we require a manual choice.
    pub fn unique(&self, s: &Show, ep: &Episode) -> bool {
        let resolved = |e: &Episode| match self.codes.get(&e.id) {
            Some(raw) => episode_code(raw),
            None if self.numbering == Numbering::Standard => e.number.map(|_| e.code()),
            _ => None,
        };
        if let Some(code) = resolved(ep) {
            return s.episodes.iter().all(|other| {
                if other.id == ep.id {
                    return true;
                }
                if !self.codes.contains_key(&other.id) && !self.codes.contains_key(&ep.id) {
                    return ep.season != other.season || ep.number != other.number;
                }
                resolved(other).as_ref() != Some(&code)
            });
        }
        match self.numbering {
            Numbering::Absolute => true,
            Numbering::Date => {
                let local_day = |e: &Episode| e.airs.map(|t| t.with_timezone(&Local).date_naive());
                let date = local_day(ep);
                s.episodes.iter().all(|other| {
                    ep.id == other.id
                        || self.codes.contains_key(&other.id)
                        || date != local_day(other)
                })
            }
            Numbering::Standard => false,
        }
    }

    fn adjust(&self, source: &mut Source) -> Outcome<()> {
        if !self.require.trim().is_empty() {
            source.require = self.require.clone()
        }
        if let Some(tag) = self.quality.tag() {
            let mut required = words(&source.require);
            required
                .retain(|w| !matches!(w.as_str(), "480p" | "576p" | "720p" | "1080p" | "2160p"));
            required.push(tag.to_owned());
            source.require = required.join(" ");
        }
        if !self.exclude.trim().is_empty() {
            source.exclude = self.exclude.clone()
        }
        source.min_mb = self.min.unwrap_or(source.min_mb);
        source.max_mb = self.max.unwrap_or(source.max_mb);
        source.delay = self.delay.unwrap_or(source.delay);
        source.min_seeds = self.seeds.unwrap_or(source.min_seeds);
        if self.runtime.is_some_and(|v| !(1..=1440).contains(&v)) {
            return Err("Runtime must be between 1 and 1,440 minutes.".into());
        }
        let exclude = words(&source.exclude);
        if words(&source.require).iter().any(|w| exclude.contains(w)) {
            return Err("A required word is also excluded.".into());
        }
        Ok(())
    }
}

#[derive(Clone)]
pub enum Edit {
    AddFeed,
    RemoveFeed(usize),
    Url(usize, String),
    Key(usize, String),
    Reset(u64),
    Numbering(u64, Numbering),
    Quality(u64, Quality),
    Set(u64, &'static str, String),
    Code(u64, u64, String),
}
impl Source {
    pub fn for_target(&self, target: Option<(u64, u64)>) -> Outcome<Self> {
        // Keep unrelated episode overrides and show names out of the search task.
        let mut active = Self {
            engine: self.engine,
            url: self.url.clone(),
            key: self.key.clone(),
            require: self.require.clone(),
            exclude: self.exclude.clone(),
            min_seeds: self.min_seeds,
            min_mb: self.min_mb,
            max_mb: self.max_mb,
            delay: self.delay,
            extra: self.extra.clone(),
            routes: self.routes.clone(),
            rules: BTreeMap::new(),
        };
        if let Some(rule) = target.and_then(|(id, _)| self.rules.get(&id)) {
            rule.adjust(&mut active)?
        }
        Ok(active)
    }

    pub fn edit(&mut self, edit: Edit) -> Outcome<()> {
        match edit {
            Edit::AddFeed if self.extra.len() < 4 => self.extra.push(Feed::default()),
            Edit::RemoveFeed(i) if i < self.extra.len() => {
                self.extra.remove(i);
            }
            Edit::Url(i, url) if i < self.extra.len() => {
                let feed = &mut self.extra[i];
                feed.url = url;
                feed.key.clear();
            }
            Edit::Key(i, value) if i < self.extra.len() => self.extra[i].key = value,
            Edit::Reset(id) => {
                self.rules.remove(&id);
            }
            Edit::Numbering(id, n) => self.rules.entry(id).or_default().numbering = n,
            Edit::Quality(id, q) => self.rules.entry(id).or_default().quality = q,
            Edit::Code(id, eid, value) => {
                let map = &mut self.rules.entry(id).or_default().codes;
                if value.trim().is_empty() {
                    map.remove(&eid);
                } else {
                    map.insert(eid, value);
                }
            }
            Edit::Set(id, key, value) => {
                let rule = self.rules.entry(id).or_default();
                let number = || {
                    if value.is_empty() {
                        Ok(None)
                    } else {
                        value
                            .parse::<u64>()
                            .map(Some)
                            .map_err(|_| "Use a non-negative whole number.".to_owned())
                    }
                };
                match key {
                    "alias" => rule.alias = value,
                    "include" => rule.require = value,
                    "exclude" => rule.exclude = value,
                    "runtime" => rule.runtime = number()?,
                    "delay" => rule.delay = number()?,
                    "seeds" => rule.seeds = number()?,
                    "min" => rule.min = number()?,
                    "max" => rule.max = number()?,
                    _ => return Err("Unknown show preference.".into()),
                }
            }
            _ => return Err("This source is unavailable.".into()),
        };
        self.rules.retain(|_, r| r != &Rule::default());
        Ok(())
    }
}

fn change(edit: Edit) -> Msg {
    msg(Event::Rule(edit))
}

impl App {
    pub fn rule_editor(&self) -> Element<'_, Msg> {
        let p = self.colors();
        let s = &self.services;
        let mut body = column![].spacing(10).width(Fill);
        let menu = move |_: &iced::Theme, _| pick_list::Style {
            background: p.control.into(),
            border: iced::border::rounded(14),
            text_color: p.ink,
            placeholder_color: p.muted,
            handle_color: p.muted,
        };
        let field = |label: &str, value: &str| {
            text_input(label, value)
                .size(14)
                .padding([9, 12])
                .style(move |_, status| {
                    let mut border = iced::border::rounded(14);
                    if matches!(status, text_input::Status::Focused { .. }) {
                        border = border.width(1).color(p.ink)
                    }
                    text_input::Style {
                        background: p.control.into(),
                        border,
                        icon: p.muted,
                        value: p.ink,
                        placeholder: p.muted,
                        selection: p.muted.scale_alpha(0.3),
                    }
                })
        };
        if s.source.engine == crate::sources::Engine::Torznab {
            for (i, feed) in s.source.extra.iter().enumerate() {
                body = body.push(
                    row![
                        field("Additional Torznab URL", &feed.url)
                            .width(iced::Length::FillPortion(2))
                            .on_input(move |v| change(Edit::Url(i, v))),
                        field("API key", &feed.key)
                            .secure(true)
                            .on_input(move |v| change(Edit::Key(i, v))),
                        button("Remove")
                            .style(button::text)
                            .on_press(change(Edit::RemoveFeed(i))),
                    ]
                    .spacing(8)
                    .align_y(Center),
                );
            }
            if s.source.extra.len() < 4 {
                body = body.push(
                    button("Add indexer")
                        .style(button::text)
                        .on_press(change(Edit::AddFeed)),
                );
            }
        }
        let Some((show, id)) = s.target else {
            return body.push(text("Link an episode to customize its show and preview matching. Save the connection to keep changes.").size(13).color(p.muted)).into();
        };
        let Some(series) = self.library.show(show) else {
            return body.into();
        };
        let Some(ep) = series.episodes.iter().find(|e| e.id == id) else {
            return body.into();
        };
        let rule = s.source.rules.get(&show).cloned().unwrap_or_default();
        let custom = |key: &'static str, label: &str, value: &str| {
            field(label, value).on_input(move |v| change(Edit::Set(show, key, v)))
        };
        let number = |key: &'static str, label: &'static str, v: Option<u64>, base: u64| {
            column![
                text(label).size(13),
                custom(
                    key,
                    &base.to_string(),
                    &v.map(|v| v.to_string()).unwrap_or_default()
                )
            ]
            .spacing(5)
            .width(Fill)
        };
        let query = rule.query(&self.library, series, ep);
        let check = s
            .source
            .for_target(s.target)
            .and_then(|src| src.validate())
            .and_then(|_| {
                s.source.eligible(
                    &self.library,
                    series,
                    ep,
                    Utc::now(),
                    self.metadata.runtime(show),
                )
            });
        let tint = if check.is_ok() { p.lagoon } else { p.muted };
        let status = match check {
            Ok(()) if !s.connected => "Ready once the client connects".to_owned(),
            Ok(()) if !s.automatic.contains(&show) => "Eligible, automation off".to_owned(),
            Ok(()) => "Eligible for the next automatic search".to_owned(),
            Err(e) => e,
        };
        body.push(
            row![
                text("Show rules").size(16),
                space().width(Fill),
                button("Reset show")
                    .style(button::text)
                    .on_press(change(Edit::Reset(show)))
            ]
            .align_y(Center),
        )
        .push(
            text("Blank fields use the defaults above. Save the connection to keep your rules.")
                .size(13)
                .color(p.muted),
        )
        .push(
            row![
                custom("alias", "Alternate show name", &rule.alias),
                pick_list(
                    [Numbering::Standard, Numbering::Date, Numbering::Absolute],
                    Some(rule.numbering),
                    move |n| change(Edit::Numbering(show, n))
                )
                .padding([9, 12])
                .text_size(14)
                .style(menu),
                pick_list(
                    [
                        Quality::Inherit,
                        Quality::Hd,
                        Quality::FullHd,
                        Quality::UltraHd
                    ],
                    Some(rule.quality),
                    move |q| change(Edit::Quality(show, q))
                )
                .padding([9, 12])
                .text_size(14)
                .style(menu),
            ]
            .spacing(8),
        )
        .push(
            row![
                custom("include", "Require all words", &rule.require),
                custom("exclude", "Exclude any word", &rule.exclude),
            ]
            .spacing(8),
        )
        .push(
            row![
                number("seeds", "Seeders", rule.seeds, s.source.min_seeds),
                number("min", "Min MB", rule.min, s.source.min_mb),
                number("max", "Max MB", rule.max, s.source.max_mb),
                number(
                    "runtime",
                    "Runtime (min)",
                    rule.runtime,
                    self.metadata.runtime(show).unwrap_or(60)
                ),
                number("delay", "Delay (min)", rule.delay, s.source.delay),
            ]
            .spacing(8),
        )
        .push(
            field(
                "Override this episode only, e.g. S02E05",
                rule.codes.get(&id).map_or("", String::as_str),
            )
            .on_input(move |v| change(Edit::Code(show, id, v))),
        )
        .extend(self.xem_view())
        .push(
            text(format!(
                "Dry run  ·  {}\n{status}",
                query.unwrap_or_else(|| "No valid query".into())
            ))
            .size(14)
            .color(tint),
        )
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeDelta;
    use std::collections::HashSet;
    fn library(now: chrono::DateTime<Utc>) -> Library {
        let mut l = Library::default();
        let mut entries = Vec::new();
        for (id, season, n, minutes) in [
            (1, 1, 1, 4000),
            (2, 1, 2, 3500),
            (3, 2, 1, 45),
            (4, 0, 1, 80),
        ] {
            entries.push(Episode {
                id,
                title: format!("Chapter {id}"),
                season,
                number: Some(n),
                airs: Some(now - TimeDelta::minutes(minutes)),
                special: season == 0,
                marks: Default::default(),
            });
        }
        l.merge(Show {
            id: 22,
            name: "Northbound".into(),
            episodes: entries,
        });
        l.aliases.insert(22, "Imported name".into());
        l
    }

    #[test]
    fn episode_corrections_and_aliases_are_local_to_the_connection() {
        let mut l = library(Utc::now());
        let mut src = Source::default();
        assert_eq!(src.query(&l, 22, 3).unwrap(), "Imported name S02E01");
        src.edit(Edit::Set(22, "alias", "North".into())).unwrap();
        src.edit(Edit::Numbering(22, Numbering::Absolute)).unwrap();
        assert_eq!(src.query(&l, 22, 3).unwrap(), "North 003");
        assert_eq!(src.query(&l, 22, 4), None);
        l.shows[0].episodes.retain(|e| e.id != 1);
        assert_eq!(src.query(&l, 22, 3), None);
        src.edit(Edit::Code(22, 3, "s3e1".into())).unwrap();
        assert_eq!(src.query(&l, 22, 3).unwrap(), "North S03E01");
        src.edit(Edit::Code(22, 3, "S3E1 unrelated".into()))
            .unwrap();
        assert_eq!(src.query(&l, 22, 3), None);
        let saved: Source = serde_json::from_str(&serde_json::to_string(&src).unwrap()).unwrap();
        assert!(saved.rules == src.rules);
        src.edit(Edit::Reset(22)).unwrap();
        assert_eq!(src.query(&l, 22, 3).unwrap(), "Imported name S02E01");
    }

    #[test]
    fn remakes_need_distinct_aliases_before_automatic_matching() {
        let now = Utc::now();
        let mut l = library(now);
        let mut remake = l.shows[0].clone();
        remake.id = 23;
        remake.name = "Imported.Name".into();
        l.merge(remake);
        let mut src = Source::default();
        let active = HashSet::from([22]);
        assert!(src.due(&l, &active, now, |_| Some(30)).is_empty());
        src.edit(Edit::Set(22, "alias", "Imported Name 2026".into()))
            .unwrap();
        assert_eq!(src.due(&l, &active, now, |_| Some(30)).len(), 2);
    }

    #[test]
    fn air_date_needs_one_unambiguous_match_for_automation() {
        let now = Utc::now();
        let mut l = library(now);
        l.shows[0].episodes.retain(|e| e.id == 2 || e.id == 3);
        for e in &mut l.shows[0].episodes {
            e.airs = Some(now - TimeDelta::hours(2))
        }
        let mut src = Source::default();
        src.edit(Edit::Numbering(22, Numbering::Date)).unwrap();
        assert_eq!(
            src.query(&l, 22, 2).unwrap(),
            format!(
                "Imported name {}",
                (now - TimeDelta::hours(2))
                    .with_timezone(&Local)
                    .format("%Y %m %d")
            )
        );
        let active = HashSet::from([22]);
        assert!(src.due(&l, &active, now, |_| None).is_empty());
        src.edit(Edit::Code(22, 2, "S01E02".into())).unwrap();
        assert_eq!(src.due(&l, &active, now, |_| None).len(), 2);
        src.edit(Edit::Code(22, 3, "S01E02".into())).unwrap();
        assert!(src.due(&l, &active, now, |_| None).is_empty());
    }

    #[test]
    fn dry_run_respects_visibility_runtime_and_the_exact_boundary() {
        let now = Utc::now();
        let mut l = library(now);
        let mut src = Source {
            delay: 15,
            ..Default::default()
        };
        let active = HashSet::from([22]);
        l.specials_by_show.insert(22, false);
        assert!(src.due(&l, &active, now, |_| None).is_empty());
        assert_eq!(src.due(&l, &active, now, |_| Some(30)), vec![(22, 3)]);
        src.edit(Edit::Set(22, "runtime", "31".into())).unwrap();
        assert!(src.due(&l, &active, now, |_| Some(30)).is_empty());
        src.edit(Edit::Set(22, "delay", "14".into())).unwrap();
        assert_eq!(src.due(&l, &active, now, |_| Some(70)), vec![(22, 3)]);
        assert!(
            src.due(
                &l,
                &active,
                now + TimeDelta::days(1) + TimeDelta::seconds(1),
                |_| None
            )
            .is_empty()
        );
        l.specials_by_show.insert(22, true);
        assert_eq!(src.due(&l, &active, now, |_| None), vec![(22, 4), (22, 3)]);
        assert!(l.transfers.is_empty());
        assert!(l.shows[0].episodes.iter().all(|e| !e.marks.downloaded));
    }

    #[test]
    fn show_filters_override_defaults_without_changing_other_shows() {
        let mut src = Source {
            require: "720p h265".into(),
            exclude: "sample".into(),
            min_mb: 1,
            max_mb: 100,
            min_seeds: 5,
            ..Default::default()
        };
        src.edit(Edit::Quality(22, Quality::FullHd)).unwrap();
        src.edit(Edit::Set(22, "min", "20".into())).unwrap();
        src.edit(Edit::Set(22, "seeds", "0".into())).unwrap();
        let active = src.for_target(Some((22, 1))).unwrap();
        assert_eq!(active.require, "h265 1080p");
        assert_eq!(active.exclude, "sample");
        assert_eq!(active.min_mb, 20);
        assert_eq!(active.max_mb, 100);
        assert_eq!(active.min_seeds, 0);
        assert_eq!(src.for_target(Some((23, 1))).unwrap().require, "720p h265");
        src.edit(Edit::Set(22, "exclude", "1080p".into())).unwrap();
        assert!(src.for_target(Some((22, 1))).is_err());
    }
    #[tokio::test]
    async fn concurrent_indexers_keep_keys_separate_and_merge_even_during_outage() {
        use wiremock::{
            Mock, MockServer, ResponseTemplate,
            matchers::{method, query_param},
        };
        let a = MockServer::start().await;
        let b = MockServer::start().await;
        let c = MockServer::start().await;
        let mut src = Source {
            url: a.uri(),
            key: "alpha".into(),
            ..Default::default()
        };
        for (i, peer) in [&b, &c].into_iter().enumerate() {
            src.edit(Edit::AddFeed).unwrap();
            src.edit(Edit::Url(i, peer.uri())).unwrap();
            src.edit(Edit::Key(i, format!("beta{i}"))).unwrap();
        }
        for (server, key, items) in [
            (&a, "alpha", vec![(1, 5), (2, 1)]),
            (&b, "beta0", vec![(1, 20), (3, 10)]),
            (&c, "beta1", vec![]),
        ] {
            let response = if items.is_empty() {
                ResponseTemplate::new(503)
            } else {
                let xml=items.into_iter().map(|(hash,n)|format!(r#"<item><title>North S01E02</title><link>magnet:?xt=urn:btih:{hash:040x}</link><torznab:attr name="seeders" value="{n}"/></item>"#)).collect::<String>();
                ResponseTemplate::new(200)
                    .set_body_string(format!("<rss><channel>{xml}</channel></rss>"))
            };
            Mock::given(method("GET"))
                .and(query_param("apikey", key))
                .and(query_param("q", "North S01E02"))
                .respond_with(response)
                .expect(1)
                .mount(server)
                .await;
        }
        let hits = src.search("North S01E02").await.unwrap();
        assert_eq!(
            hits.iter().map(|c| c.seeds).collect::<Vec<_>>(),
            vec![20, 10, 1]
        );
        src.edit(Edit::Url(1, a.uri())).unwrap();
        assert!(src.extra[1].key.is_empty());
        assert!(src.validate().is_err());
        src.edit(Edit::RemoveFeed(1)).unwrap();
        assert!(src.validate().is_ok());
    }
    #[test]
    fn packs_and_episode_ranges_stay_manual() {
        for tail in ["E03", "S01E03", "Complete", "Pack", "03"] {
            assert!(!crate::indexer::exact_episode(
                &format!("Bay.S01E02.{tail}.1080p"),
                "Bay S01E02"
            ));
        }
        assert!(crate::indexer::exact_episode(
            "Bay.S01E02.1080p",
            "Bay S01E02"
        ));
    }

    #[tokio::test]
    async fn linked_episode_search_uses_overrides_and_invalidates_stale_results() {
        use iced::futures::StreamExt;
        use iced_test::runtime::{Action, task::into_stream};
        use wiremock::{
            Mock, MockServer, ResponseTemplate,
            matchers::{method, query_param},
        };
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(crate::Store::at(dir.path().to_owned()));
        app.library = library(Utc::now());
        let server = MockServer::start().await;
        let xml = format!(
            r#"<rss><channel>
            <item><title>North S05E04 1080p</title><link>magnet:?xt=urn:btih:{:040x}</link></item>
            <item><title>North S05E04 720p</title><link>magnet:?xt=urn:btih:{:040x}</link></item>
            </channel></rss>"#,
            1, 2
        );
        Mock::given(method("GET"))
            .and(query_param("q", "North S05E04"))
            .respond_with(ResponseTemplate::new(200).set_body_string(xml))
            .expect(1)
            .mount(&server)
            .await;

        app.services.connected = true;
        let _ = app.service(Event::SourceEdit("url", server.uri()));
        let _ = app.service(Event::Allow(22, true));
        let _ = app.service(Event::Link(22, 3));
        assert!(app.services.automatic.contains(&22));
        assert_eq!(app.services.term, "Imported name S02E01");
        let _ = app.service(Event::Filters);
        for edit in [
            Edit::Set(22, "alias", "North".into()),
            Edit::Code(22, 3, "S5E4".into()),
            Edit::Quality(22, Quality::FullHd),
        ] {
            let _ = app.update(change(edit));
        }
        assert!(app.services.automatic.is_empty());
        assert_eq!(app.services.term, "North S05E04");
        // Rendering the dry run must never enqueue a request or a download.
        drop(app.rule_editor());
        assert!(server.received_requests().await.unwrap().is_empty());
        let task = app.service(Event::Search);
        let mut stream = into_stream(task).unwrap();
        let Some(Action::Output(message)) = stream.next().await else {
            panic!("Expected search result")
        };
        let _ = app.update(message.clone());
        assert_eq!(app.services.results.len(), 1);
        assert_eq!(app.services.results[0].title, "North S05E04 1080p");
        let _ = app.update(change(Edit::Reset(22)));
        let _ = app.update(message);
        assert!(app.services.results.is_empty());
        assert_eq!(app.services.term, "Imported name S02E01");
        assert!(app.library.transfers.is_empty());
    }

    #[test]
    fn show_rules_respond_to_clicks_in_both_appearances() {
        use crate::appearance::Appearance;
        use iced_test::Simulator;
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(crate::Store::at(dir.path().to_owned()));
        app.library = library(Utc::now());
        app.services.source.url = "https://example.org/feed".into();
        let _ = app.service(Event::Link(22, 3));
        for appearance in [Appearance::Light, Appearance::Dark] {
            app.display.appearance = appearance;
            let _ = app.update(change(Edit::Set(22, "alias", "Snow".into())));
            let _ = app.update(change(Edit::Quality(22, Quality::FullHd)));
            let _ = app.update(change(Edit::Set(22, "runtime", "30".into())));
            assert_eq!(app.services.term, "Snow S02E01");
            let mut sim = Simulator::with_size(
                iced::Settings {
                    default_font: crate::view::BODY,
                    fonts: vec![crate::view::GEIST.into()],
                    ..Default::default()
                },
                iced::Size::new(632., 470.),
                iced::widget::container(app.rule_editor()).padding(20),
            );
            if let Some(folder) = std::env::var_os("TV_TIME_SCREENSHOTS") {
                let folder = std::path::PathBuf::from(folder);
                std::fs::create_dir_all(&folder).unwrap();
                assert!(
                    sim.snapshot(&app.colors().theme())
                        .unwrap()
                        .matches_image(folder.join(format!("rules-{appearance}")))
                        .unwrap()
                );
            }
            sim.click("Reset show").unwrap();
            let messages: Vec<_> = sim.into_messages().collect();
            for message in messages {
                let _ = app.update(message);
            }
            assert_eq!(app.services.term, "Imported name S02E01");
            assert!(app.services.source.rules.is_empty());
        }
    }
}
