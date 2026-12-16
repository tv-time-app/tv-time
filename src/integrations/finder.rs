//! A manual search keeps the originating calendar or show card in place.
//! Whole packs have no episode target. Only individual episodes can be
//! linked to the client's completion monitor.
use super::*;
use crate::sources::Engine;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Show,
    Season(u32),
    Episode(u64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum OrderBy {
    Name,
    Size,
    #[default]
    Seeds,
    Leeches,
}
pub struct Finder {
    pub quality: &'static str,
    pub order: OrderBy,
    pub descending: bool,
    pub show: Option<u64>,
    pub title: Option<String>,
    pub scope: Scope,
    pub engine: Option<Engine>,
    pub selected: Option<usize>,
    pub adding: Option<u64>,
    previous_term: String,
}

impl Services {
    pub(crate) fn title_finder(&mut self, title: String) {
        self.close_finder();
        self.reset_search();
        self.target = None;
        let previous_term = std::mem::replace(&mut self.term, title.clone());
        self.finder = Some(Finder {
            quality: "All",
            order: OrderBy::Seeds,
            descending: true,
            show: None,
            title: Some(title),
            scope: Scope::Show,
            engine: None,
            selected: None,
            adding: None,
            previous_term,
        });
    }
    pub fn search_term(&self) -> String {
        let q = self.term.trim();
        match self.finder.as_ref().map(|f| f.quality) {
            Some(tag) if tag != "All" && !indexer::words(q).contains(&tag.to_lowercase()) => {
                format!("{q} {tag}")
            }
            _ => q.into(),
        }
    }
    pub fn active_engine(&self) -> Engine {
        self.finder
            .as_ref()
            .and_then(|f| f.engine)
            .unwrap_or(self.source.engine)
    }
    pub fn all_sources(&self) -> bool {
        self.finder.as_ref().is_some_and(|f| f.engine.is_none())
    }
    pub fn can_search(&self) -> bool {
        self.all_sources()
            || self.active_engine() != Engine::Torznab
            || !self.source.url.trim().is_empty()
    }
    pub(super) fn close_finder(&mut self) {
        if let Some(f) = self.finder.take() {
            self.reset_search();
            self.term = f.previous_term;
            self.target = None;
        }
    }
    pub(super) fn begin_finder(
        &mut self,
        library: &Library,
        show: u64,
        scope: Scope,
    ) -> Outcome<()> {
        let series = library.show(show).ok_or("Show no longer in library.")?;
        let default = rules::Rule::default();
        let rule = self.source.rules.get(&show).unwrap_or(&default);
        let name = rule.name(library, series);
        let (term, target) = match scope {
            Scope::Show => (format!("{name} Complete"), None),
            Scope::Season(n) if series.episodes.iter().any(|e| e.season == n) => {
                (format!("{name} S{n:02}"), None)
            }
            Scope::Episode(id) => {
                let episode = series
                    .episodes
                    .iter()
                    .find(|e| e.id == id)
                    .ok_or("Episode not found.")?;
                (
                    rule.query(library, series, episode)
                        .unwrap_or_else(|| format!("{name} {}", episode.code())),
                    Some((show, id)),
                )
            }
            _ => return Err("Season not found.".into()),
        };
        let quality = self.finder.as_ref().map_or("All", |f| f.quality);
        let engine = self.finder.as_ref().and_then(|f| f.engine);
        if self.finder.is_some() {
            self.close_finder();
        } else {
            self.reset_search();
        }
        let previous_term = std::mem::replace(&mut self.term, term);
        self.target = target;
        self.finder = Some(Finder {
            quality,
            order: OrderBy::Seeds,
            descending: true,
            show: Some(show),
            title: None,
            scope,
            engine,
            selected: None,
            adding: None,
            previous_term,
        });
        Ok(())
    }
}

impl App {
    pub(crate) fn run_finder_search(&mut self) -> Task<Msg> {
        let s = &mut self.services;
        if !s.can_search() || s.term.trim().is_empty() {
            return Task::none();
        }
        if s.job_pending {
            s.search_note = "Client busy. Retry the search in a moment.".into();
            return Task::none();
        }
        Task::batch([
            self.service(Event::Search),
            operation::snap_to("finder-list", operation::RelativeOffset::START),
        ])
    }
}
