//! Local calendar rules. Trakt series use a reserved key range.
use chrono::{DateTime, Datelike, Days, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marks {
    pub watched_at: Option<DateTime<Utc>>,
    pub downloaded: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Toggle {
    Watched,
    Downloaded,
}

impl Marks {
    pub fn toggle(&mut self, action: Toggle, paired: bool, now: DateTime<Utc>) {
        match action {
            Toggle::Watched => {
                if self.watched_at.take().is_none() {
                    self.watched_at = Some(now);
                    self.downloaded |= paired;
                }
            }
            Toggle::Downloaded => {
                self.downloaded = !self.downloaded;
                if paired && !self.downloaded {
                    self.watched_at = None;
                }
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Episode {
    pub id: u64,
    pub title: String,
    pub season: u32,
    pub number: Option<u32>,
    pub airs: Option<DateTime<Utc>>,
    pub special: bool,
    #[serde(default)]
    pub marks: Marks,
}

impl Episode {
    pub fn code(&self) -> String {
        match self.number {
            Some(n) => format!("S{:02}E{n:02}", self.season),
            None => format!("S{:02} Special", self.season),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Show {
    pub id: u64,
    pub name: String,
    pub episodes: Vec<Episode>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Library {
    pub shows: Vec<Show>,
    #[serde(default)]
    pub tvdb: BTreeMap<u64, u64>,
    #[serde(default)]
    pub artwork: BTreeMap<u64, (String, String)>,
    #[serde(default)]
    pub hidden: BTreeSet<u64>,
    #[serde(default)]
    pub transfers: BTreeMap<String, (u64, u64)>,
    #[serde(default)]
    pub aliases: BTreeMap<u64, String>,
    pub paired: bool,
    pub specials: bool,
    #[serde(default)]
    pub specials_by_show: BTreeMap<u64, bool>,
    #[serde(default)]
    pub monday_first: bool,
    #[serde(default)]
    pub hide_art: bool,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            shows: vec![],
            tvdb: Default::default(),
            artwork: Default::default(),
            hidden: Default::default(),
            transfers: Default::default(),
            aliases: Default::default(),
            paired: true,
            specials: true,
            specials_by_show: Default::default(),
            monday_first: false,
            hide_art: false,
        }
    }
}

pub fn calendar_origin(day: NaiveDate, monday_first: bool) -> NaiveDate {
    let first = day.with_day(1).unwrap();
    let skip = if monday_first {
        first.weekday().num_days_from_monday()
    } else {
        first.weekday().num_days_from_sunday()
    };
    first - Days::new(skip.into())
}

impl Library {
    pub fn includes_specials(&self, id: u64) -> bool {
        self.specials_by_show
            .get(&id)
            .copied()
            .unwrap_or(self.specials)
    }
    pub fn show(&self, id: u64) -> Option<&Show> {
        self.shows.iter().find(|s| s.id == id)
    }

    pub fn merge(&mut self, mut incoming: Show) {
        use std::collections::{HashMap, HashSet};
        let mut seen = HashSet::new();
        let changed = incoming.id;
        incoming.episodes.retain(|e| seen.insert(e.id));
        // A partial provider response must not erase history.
        if let Some(old) = self.shows.iter_mut().find(|s| s.id == incoming.id) {
            let mut previous: HashMap<_, _> = old.episodes.drain(..).map(|e| (e.id, e)).collect();
            for episode in &mut incoming.episodes {
                if let Some(saved) = previous.remove(&episode.id) {
                    episode.marks = saved.marks;
                }
            }
            incoming.episodes.extend(previous.into_values());
            *old = incoming;
        } else {
            self.shows.push(incoming);
        }
        if let Some(show) = self.shows.iter_mut().find(|s| s.id == changed) {
            show.episodes
                .sort_by_key(|e| (e.season, e.number, e.airs, e.id));
        }
        self.shows.sort_by_cached_key(|s| s.name.to_lowercase());
    }

    pub fn days<const N: usize, T: TimeZone>(
        &self,
        start: NaiveDate,
        zone: &T,
    ) -> [Vec<(&Show, &Episode)>; N] {
        let mut days: [Vec<_>; N] = std::array::from_fn(|_| Vec::new());
        // Discard distant UTC dates before computing a local offset for every episode.
        let lower = (start - Days::new(1))
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc();
        let upper = (start + Days::new(N as u64 + 1))
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc();
        for show in &self.shows {
            if self.hidden.contains(&show.id) {
                continue;
            }
            for ep in &show.episodes {
                if ep.special && !self.includes_specials(show.id) {
                    continue;
                }
                let Some(instant) = ep.airs else { continue };
                if instant < lower || instant >= upper {
                    continue;
                }
                let offset = (instant.with_timezone(zone).date_naive() - start).num_days();
                if (0..N as i64).contains(&offset) {
                    days[offset as usize].push((show, ep));
                }
            }
        }
        for day in &mut days {
            day.sort_by_key(|(s, e)| (e.airs, &s.name, e.season, e.number, e.id));
        }
        days
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn show() -> Show {
        let episode = Episode {
            id: 1,
            title: "First".into(),
            season: 1,
            number: Some(1),
            airs: Some("2026-12-31T22:30:00Z".parse().unwrap()),
            special: false,
            marks: Marks::default(),
        };
        Show {
            id: 10,
            name: "Tides".into(),
            episodes: vec![episode],
        }
    }

    #[test]
    fn paired_transitions_are_asymmetric() {
        let mut m = Marks::default();
        let time = Utc::now();
        m.toggle(Toggle::Watched, true, time);
        assert_eq!(m.watched_at, Some(time));
        assert!(m.downloaded);
        m.toggle(Toggle::Watched, true, time);
        assert!(m.downloaded && m.watched_at.is_none());
        m.toggle(Toggle::Watched, true, time);
        m.toggle(Toggle::Downloaded, true, time);
        assert_eq!(m, Marks::default());
    }
    #[test]
    fn independent_marks() {
        let mut m = Marks::default();
        let time = Utc::now();
        m.toggle(Toggle::Watched, false, time);
        assert!(!m.downloaded);
        m.toggle(Toggle::Downloaded, false, time);
        m.toggle(Toggle::Downloaded, false, time);
        assert_eq!(m.watched_at, Some(time));
    }
    #[test]
    fn local_new_year_and_visibility() {
        let mut l = Library::default();
        let mut s = show();
        s.episodes.push(Episode {
            id: 2,
            airs: None,
            ..s.episodes[0].clone()
        });
        l.merge(s);
        let start = calendar_origin("2027-01-01".parse().unwrap(), true);
        assert_eq!(start.to_string(), "2026-12-28");
        let zone = FixedOffset::east_opt(4 * 3600).unwrap();
        assert_eq!(l.days::<7, _>(start, &Utc)[3].len(), 1);
        assert_eq!(l.days::<7, _>(start, &zone)[4].len(), 1);
        l.shows[0]
            .episodes
            .iter_mut()
            .find(|e| e.id == 1)
            .unwrap()
            .special = true;
        l.specials = false;
        assert!(l.days::<7, _>(start, &zone).iter().all(Vec::is_empty));
    }
    #[test]
    fn refresh_moves_episode_once_and_preserves_marks() {
        let mut l = Library::default();
        l.merge(show());
        l.shows[0].episodes[0].marks.downloaded = true;
        let mut s = show();
        s.episodes[0].airs = Some("2027-01-01T12:00:00Z".parse().unwrap());
        s.episodes.push(s.episodes[0].clone());
        l.merge(s);
        l.merge(Show {
            episodes: vec![],
            ..show()
        });
        assert_eq!(l.shows.len(), 1);
        let days = l.days::<7, _>("2026-12-28".parse().unwrap(), &Utc);
        assert!(days[3].is_empty());
        assert_eq!(days[4].len(), 1);
        assert!(days[4][0].1.marks.downloaded);
    }
}

#[cfg(test)]
mod calendar_tests {
    use super::*;
    #[test]
    fn every_month_in_gregorian_cycle_fits_six_rows() {
        for year in 2000..2400 {
            for month in 1..=12 {
                let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
                for monday_first in [true, false] {
                    let start = calendar_origin(first, monday_first);
                    assert_eq!(start.weekday().num_days_from_sunday(), monday_first as u32);
                    assert!((0..7).contains(&(first - start).num_days()));
                    assert!(first + chrono::Months::new(1) <= start + Days::new(42));
                }
            }
        }
    }
    #[test]
    fn dense_library_sorts_ties_and_excludes_out_of_range() {
        let mut l = Library::default();
        let day = NaiveDate::from_ymd_opt(2028, 2, 29).unwrap();
        let stamp = day.and_hms_opt(19, 30, 0).unwrap().and_utc();
        for i in 0..50 {
            let episodes = (0..1000)
                .map(|j| Episode {
                    id: i * 1000 + j,
                    title: format!("Episode {j}"),
                    season: 1,
                    number: Some(j as u32),
                    airs: Some(stamp + Days::new(j / 2)),
                    special: false,
                    marks: Marks::default(),
                })
                .collect();
            l.merge(Show {
                id: i,
                name: format!("Show {:02}", 49 - i),
                episodes,
            });
        }
        let range = l.days::<42, _>(day, &Utc);
        assert_eq!(range.iter().map(Vec::len).sum::<usize>(), 4200);
        assert_eq!(range[0][0].0.name, "Show 00");
        assert_eq!(range[0][1].1.number, Some(1));
        assert_eq!(range[41].last().unwrap().1.number, Some(83));
    }
}
