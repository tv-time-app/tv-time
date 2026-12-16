//! The optional weekly chart shows rankings only. Never interpret source HTML
//! as navigation, commands or a transfer. Rebuild external links from IDs.
use super::*;
use scraper::{ElementRef, Html, Selector};

#[derive(Default)]
pub struct Charts {
    pub saved_view: bool,
    saved: Week,
    watched: std::collections::BTreeSet<String>,
    load_error: bool,
    pub visible: bool,
    pub loading: bool,
    pub filter: String,
    archive: Vec<Week>,
    posters: std::collections::HashMap<u64, iced::widget::image::Handle>,
    pub current: usize,
    pub(crate) error: Option<String>,
}
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Week {
    pub(crate) date: NaiveDate,
    pub(crate) entries: Vec<Movie>,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Movie {
    pub(crate) rank: u8,
    pub(crate) previous: String,
    pub(crate) title: String,
    pub(crate) imdb: Option<u64>,
    pub(crate) rating: String,
    pub(crate) trailer: Option<String>,
}
#[derive(Clone, Debug)]
pub enum Event {
    ToggleSaved,
    Save(usize),
    Watch(usize),
    Search(usize),
    Open,
    Back,
    Filter(String),
    Poster(u64, Option<Vec<u8>>),
    Load,
    Loaded(Result<Vec<Week>, String>),
    Movie(usize, bool),
}
fn plain(el: ElementRef<'_>) -> String {
    el.text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}
fn parse(html: &str, year: i32) -> Vec<Week> {
    let doc = Html::parse_document(html);
    let blocks = Selector::parse("h2,table.css.hover").unwrap();
    let row = Selector::parse("tr").unwrap();
    let td = Selector::parse("td").unwrap();
    let links = Selector::parse("a[href]").unwrap();
    let mut date = None;
    let mut archive = vec![];
    for block in doc.select(&blocks) {
        if block.value().name() == "h2" {
            let heading = plain(block);
            date = heading
                .split_once("ending on ")
                .and_then(|(_, s)| s.split_once(" are"))
                .and_then(|(s, _)| {
                    NaiveDate::parse_from_str(&format!("{s} {year}"), "%B %d %Y").ok()
                });
            continue;
        }
        let Some(d) = date.take() else { continue };
        let mut entries = vec![];
        for tr in block.select(&row) {
            let cells: Vec<_> = tr.select(&td).collect();
            if cells.len() != 4 {
                continue;
            }
            let Ok(rank) = plain(cells[0]).parse::<u8>() else {
                continue;
            };
            if rank != entries.len() as u8 + 1 || rank > 10 {
                continue;
            }
            let mut item = Movie {
                rank,
                previous: plain(cells[1]).chars().take(8).collect(),
                title: plain(cells[2]).chars().take(140).collect(),
                rating: "–".into(),
                imdb: None,
                trailer: None,
            };
            for link in cells[3].select(&links) {
                let Some(url) = link.attr("href").and_then(|s| url::Url::parse(s).ok()) else {
                    continue;
                };
                if url.scheme() != "https" {
                    continue;
                }
                match url.host_str() {
                    Some("www.imdb.com" | "imdb.com") => {
                        item.imdb = url
                            .path()
                            .strip_prefix("/title/tt")
                            .and_then(|s| s.split('/').next()?.parse().ok());
                        if let Ok(n) = plain(link).parse::<f32>()
                            && (0.0..=10.).contains(&n)
                        {
                            item.rating = format!("{n:.1}")
                        }
                    }
                    Some("www.youtube.com" | "youtube.com") if url.path() == "/watch" => {
                        item.trailer = url
                            .query_pairs()
                            .find(|(k, v)| {
                                k == "v"
                                    && v.len() == 11
                                    && v.bytes().all(|b| {
                                        b.is_ascii_alphanumeric() || [b'_', b'-'].contains(&b)
                                    })
                            })
                            .map(|(_, v)| v.into_owned());
                    }
                    _ => {}
                }
            }
            if !item.title.is_empty() {
                entries.push(item)
            }
        }
        if entries.len() == 10 {
            archive.push(Week { date: d, entries })
        }
    }
    archive.sort_by_key(|w| w.date);
    archive
}
async fn fetch(year: i32) -> Result<Vec<Week>, String> {
    let client = provider::client()?;
    let mut all = vec![];
    for y in [year, year - 1] {
        let url = format!("https://torrentfreak.com/most-pirated-movies-of-{y}-weekly-archive/");
        let mut res = client
            .get(url)
            .send()
            .await
            .map_err(|_| "Could not reach TorrentFreak.")?;
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            continue;
        }
        if !res.status().is_success() {
            return Err(format!("Movie archive returned HTTP {}.", res.status()));
        }
        let mut bytes = vec![];
        while let Some(chunk) = res.chunk().await.map_err(|_| "Incomplete movie archive.")? {
            if bytes.len() + chunk.len() > 4_000_000 {
                return Err("Movie archive is too large.".into());
            }
            bytes.extend_from_slice(&chunk)
        }
        all.extend(parse(&String::from_utf8_lossy(&bytes), y));
        if !all.is_empty() {
            break;
        }
    }
    if all.is_empty() {
        return Err("No complete weekly chart is available.".into());
    }
    Ok(all)
}
impl App {
    pub fn chart_event(&mut self, e: Event) -> Task<Msg> {
        use Event::*;
        let load_posters = matches!(e, Open | ToggleSaved | Loaded(Ok(_)));
        let s = &mut self.charts;
        match e {
            Open => {
                s.visible = true;
                if s.archive.is_empty() || s.error.is_some() {
                    return self.chart_event(Load);
                }
            }
            Load if !s.loading => {
                s.loading = true;
                s.error = None;
                return Task::perform(fetch(self.today.year()), |r| Msg::Chart(Loaded(r)));
            }
            Loaded(result) => {
                s.loading = false;
                match result {
                    Ok(v) => {
                        s.current = v.len().saturating_sub(1);
                        s.archive = v
                    }
                    Err(e) => s.error = Some(e),
                }
            }
            ToggleSaved => {
                s.saved_view = !s.saved_view;
                s.filter.clear();
            }
            Search(index) => {
                if let Some(m) = s.latest().and_then(|w| w.entries.get(index)) {
                    self.services.movie_finder(m.title.clone());
                    return Task::batch([
                        self.run_finder_search(),
                        operation::focus("finder-input"),
                    ]);
                }
            }
            Save(index) | Watch(index) => {
                let Some(movie) = s.latest().and_then(|w| w.entries.get(index)).cloned() else {
                    return Task::none();
                };
                let mut saved = s.saved.clone();
                let mut watched = s.watched.clone();
                let key = movie.key();
                if matches!(e, Save(_)) {
                    if s.is_saved(&movie) {
                        saved.entries.retain(|v| v.key() != key);
                    } else {
                        saved.entries.insert(0, movie);
                    }
                } else if !watched.remove(&key) {
                    watched.insert(key);
                }
                let persist = || -> std::io::Result<()> {
                    let dir = &self
                        .store
                        .as_ref()
                        .ok_or_else(|| std::io::Error::other("No store"))?
                        .dir;
                    let mut file = tempfile::NamedTempFile::new_in(dir)?;
                    serde_json::to_writer(&mut file, &(&saved, &watched))?;
                    file.persist(dir.join("movies.json"))?;
                    Ok(())
                };
                if s.load_error || persist().is_err() {
                    self.error = Some("Could not save your movie changes.".into());
                } else {
                    s.saved = saved;
                    s.watched = watched;
                }
            }
            Back => s.visible = false,
            Filter(query) => s.filter = query,
            Poster(id, Some(bytes)) if !self.library.hide_art => {
                s.posters
                    .insert(id, iced::widget::image::Handle::from_bytes(bytes));
            }
            Movie(index, trailer) => {
                if let Some(m) = s.latest().and_then(|w| w.entries.get(index)) {
                    let link = if trailer {
                        m.trailer
                            .as_ref()
                            .map(|v| format!("https://www.youtube.com/watch?v={v}"))
                    } else {
                        m.imdb
                            .map(|id| format!("https://www.imdb.com/title/tt{id:07}/"))
                    };
                    if let Some(url) = link
                        && open::that_detached(url).is_err()
                    {
                        self.error = Some("Unable to open browser.".into())
                    }
                }
            }
            _ => {}
        }
        if load_posters
            && s.visible
            && !self.library.hide_art
            && let Ok(client) = &self.client
            && let Some(week) = s.latest()
        {
            return Task::batch(
                week.entries
                    .iter()
                    .filter_map(|m| m.imdb)
                    .filter(|id| !s.posters.contains_key(id))
                    .map(|id| {
                        Task::perform(provider::movie_poster(client.clone(), id), move |data| {
                            Msg::Chart(Poster(id, data))
                        })
                    }),
            );
        }
        Task::none()
    }
}
impl Movie {
    fn key(&self) -> String {
        self.imdb
            .map(|id| format!("tt{id}"))
            .unwrap_or_else(|| format!("title:{}", self.title.to_lowercase()))
    }
}
impl Charts {
    pub fn load(store: Option<&Store>) -> Self {
        let Some(store) = store else {
            return Self::default();
        };
        let path = store.dir.join("movies.json");
        if !path.exists() {
            return Self::default();
        }
        match std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
        {
            Some((saved, watched)) => Self {
                saved,
                watched,
                ..Default::default()
            },
            None => Self {
                load_error: true,
                ..Default::default()
            },
        }
    }
    pub(crate) fn is_saved(&self, m: &Movie) -> bool {
        self.saved.entries.iter().any(|v| v.key() == m.key())
    }
    pub(crate) fn is_watched(&self, m: &Movie) -> bool {
        self.watched.contains(&m.key())
    }
    pub(crate) fn latest(&self) -> Option<&Week> {
        if self.saved_view {
            Some(&self.saved)
        } else {
            self.archive.get(self.current)
        }
    }
    pub(crate) fn poster(&self, id: u64) -> Option<iced::widget::image::Handle> {
        self.posters.get(&id).cloned()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn movie_grid_preserves_ranking_and_links() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().into()));
        app.window = iced::Size::new(1140., 790.);
        app.page = Page::Discover;
        app.charts.visible = true;
        app.charts.archive.push(Week {
            date: app.today,
            entries: (1..=10)
                .map(|rank| Movie {
                    rank,
                    title: format!("Film {rank}"),
                    imdb: Some(u64::from(rank)),
                    trailer: Some("sample".into()),
                    previous: "(2)".into(),
                    rating: "7.5".into(),
                })
                .collect(),
        });
        crate::ui_tests::snapshot(&app, "movies-grid");
        app.charts.filter = "m 8".into();
        let mut sim = iced_test::Simulator::with_size(Default::default(), app.window, app.view());
        sim.find("8").unwrap();
        sim.click("Film 8").unwrap();
        assert!(
            sim.into_messages()
                .any(|m| matches!(m, Msg::Chart(Event::Movie(7, false))))
        );
        for key in ["add", "watch", "search"] {
            let mut sim =
                iced_test::Simulator::with_size(Default::default(), app.window, app.view());
            sim.point_at(iced::Point::new(85., 150.));
            sim.click(iced::widget::Id::from(format!("movie-{key}-7")))
                .unwrap();
            let events = sim.into_messages().collect::<Vec<_>>();
            assert_eq!(events.len(), 1);
            for e in events {
                let _ = app.update(e);
            }
        }
        assert_eq!(app.services.term, "Film 8");
        assert!(app.services.target.is_none());
        crate::ui_tests::snapshot(&app, "movie-search");
        let saved = Charts::load(app.store.as_ref());
        assert!(
            saved.is_saved(&saved.saved.entries[0]) && saved.is_watched(&saved.saved.entries[0])
        );
    }
    #[test]
    fn parser_only_links_supported_identifiers() {
        let mut page = String::from("<h2>Week ending on May 04 are:</h2><table class='css hover'>");
        for rank in 1..=10 {
            page += &format!(
                "<tr><td>{rank}</td><td>(1)</td><td>Demo</td><td><a href='https://www.imdb.com.invalid/title/tt123/'>10</a><a href='https://www.youtube.com/watch?v=bogus'>Play</a></td></tr>"
            );
        }
        page += "</table>";
        let rows = parse(&page, 2026);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].entries.len(), 10);
        assert!(
            rows[0]
                .entries
                .iter()
                .all(|m| m.imdb.is_none() && m.trailer.is_none())
        );
    }
    #[tokio::test]
    #[ignore = "Checks the public movie ranking feed. No playback."]
    async fn live_weekly_movies() {
        let rows = fetch(2026).await.unwrap();
        assert!(rows.len() > 1);
        let client = provider::client().unwrap();
        let mut count = 0;
        for id in rows.last().unwrap().entries.iter().filter_map(|m| m.imdb) {
            if provider::movie_poster(client.clone(), id).await.is_some() {
                count += 1;
            }
        }
        println!("Decoded {count} posters");
        assert!(count > 0);
        assert!(
            rows.last()
                .unwrap()
                .entries
                .iter()
                .any(|m| m.imdb.is_some())
        );
    }
}
