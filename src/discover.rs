//! Search, filtering and incremental feeds. A response may only update the
//! generation that requested it; changing tabs or typing invalidates it.
use super::*;
use chrono::Days;
use std::collections::HashSet;

pub const PAGE_SIZE: usize = 30;
pub const CHOICES: &[&str] = &[
    "Action",
    "Adventure",
    "Animation",
    "Anime",
    "Biography",
    "Children",
    "Comedy",
    "Crime",
    "Documentary",
    "Drama",
    "Espionage",
    "Family",
    "Fantasy",
    "Food",
    "Game Show",
    "History",
    "Holiday",
    "Horror",
    "Medical",
    "Music",
    "Musical",
    "Mystery",
    "News",
    "Reality",
    "Romance",
    "Science-Fiction",
    "Soap",
    "Sport",
    "Superhero",
    "Supernatural",
    "Suspense",
    "Talk Show",
    "Thriller",
    "Travel",
    "War",
    "Western",
];

fn normalized(genre: &str) -> String {
    let key = genre
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    match key.as_str() {
        "scifi" => "sciencefiction".into(),
        "kid" | "kids" | "childrens" => "children".into(),
        "sports" | "sportingevent" => "sport".into(),
        "realitytv" | "realityshow" => "reality".into(),
        _ => key,
    }
}
pub fn matches(genres: &[String], chosen: &str) -> bool {
    let key = normalized(chosen);
    genres.iter().any(|g| normalized(g) == key)
}
#[derive(Default)]
pub struct Browse {
    pub library_genre: Option<String>,
    pub genre: Option<String>,
    pub menu: bool,
    pub waiting: bool,
    pub limit: usize,
    pub next: Option<u32>,
    pub loading: bool,
    pub page_error: Option<String>,
}
impl App {
    pub fn current_genre(&self) -> Option<&str> {
        if self.page == Page::Library {
            self.browse.library_genre.as_deref()
        } else {
            self.browse.genre.as_deref()
        }
    }
    pub fn genre_options(&self) -> Vec<&'static str> {
        if self.page != Page::Library {
            return CHOICES.to_vec();
        }
        let mut known = HashSet::new();
        let mut missing = false;
        for show in &self.library.shows {
            match self.genres.get(show.id) {
                Some([]) => missing = true,
                Some(tags) => known.extend(tags.iter().map(|tag| normalized(tag))),
                None => return CHOICES.to_vec(),
            }
        }
        let mut options = CHOICES
            .iter()
            .copied()
            .filter(|g| known.contains(&normalized(g)))
            .collect::<Vec<_>>();
        if missing {
            options.push("Uncategorized");
        }
        options
    }
    pub fn library_genre_matches(&self, id: u64) -> bool {
        self.browse.library_genre.as_ref().is_none_or(|g| {
            self.genres.get(id).is_some_and(|all| {
                if g == "Uncategorized" {
                    all.is_empty()
                } else {
                    matches(all, g)
                }
            })
        })
    }
    pub fn set_genre(&mut self, genre: Option<String>) -> Task<Msg> {
        self.browse.menu = false;
        if self.page == Page::Library {
            self.browse.library_genre = genre;
            let lookup = if self.browse.library_genre.is_some() {
                self.genres
                    .task(&self.library, self.store.as_ref(), &self.services.client_id)
            } else {
                Task::none()
            };
            return Task::batch([lookup, self.update(Msg::Filter(self.filter.clone()))]);
        }
        self.browse.genre = genre;
        if self.query.trim().is_empty() {
            self.start_feed(self.metadata.trending)
        } else if self.results.is_some() && !self.pending {
            self.browse.limit = PAGE_SIZE;
            Task::batch([
                self.result_art(),
                operation::snap_to("gallery", operation::RelativeOffset::START),
            ])
        } else {
            self.query_changed(self.query.clone())
        }
    }
    pub fn query_changed(&mut self, value: String) -> Task<Msg> {
        self.cancel();
        self.query = value;
        self.metadata.trending = false;
        self.results = None;
        self.error = None;
        self.browse.page_error = None;
        self.browse.next = None;
        self.browse.limit = PAGE_SIZE;
        if self.query.trim().is_empty() {
            self.query.clear();
            return self.start_trending();
        }
        self.browse.waiting = true;
        let token = self.request;
        Task::batch([
            operation::snap_to("gallery", operation::RelativeOffset::START),
            Task::perform(
                async { tokio::time::sleep(std::time::Duration::from_millis(320)).await },
                move |_| Msg::SearchDue(token),
            ),
        ])
    }
    pub fn start_trending(&mut self) -> Task<Msg> {
        self.charts.visible = false;
        self.query.clear();
        self.start_feed(!self.services.client_id.trim().is_empty())
    }
    pub fn start_feed(&mut self, trending: bool) -> Task<Msg> {
        self.cancel();
        self.page = Page::Discover;
        self.selection = None;
        self.day = None;
        self.backlog = false;
        self.error = None;
        self.pending = true;
        self.results = None;
        self.posters.clear();
        self.metadata.trending = trending;
        self.browse.page_error = None;
        self.browse.limit = PAGE_SIZE;
        self.browse.next = Some(1);
        Task::batch([
            operation::snap_to("gallery", operation::RelativeOffset::START),
            self.request_page(),
        ])
    }
    pub fn request_page(&mut self) -> Task<Msg> {
        let Some(page) = self.browse.next else {
            return Task::none();
        };
        if self.page != Page::Discover || self.browse.loading || !self.query.is_empty() {
            return Task::none();
        }
        self.browse.loading = true;
        self.browse.page_error = None;
        let token = self.request;
        let trending = self.metadata.trending;
        let genre = self.browse.genre.clone();
        let dir = self.store.as_ref().map(|s| s.dir.clone());
        let client = self.client.clone();
        let id = self.services.client_id.clone();
        let today = self.today;
        Task::perform(
            async move {
                if trending {
                    let hits = metadata::trending_page(
                        id,
                        dir.ok_or("Missing cache directory.")?,
                        page,
                        genre,
                    )
                    .await?;
                    let more = !hits.is_empty();
                    Ok((hits, more))
                } else if let Some(g) = genre {
                    // The public show index is paged by ID. Filter before requesting any images.
                    if page > 1 {
                        // Pace sparse categories that may take multiple pages to fill a screen.
                        tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
                    }
                    let mut hits = provider::catalog(client?, page - 1).await?;
                    let more = !hits.is_empty();
                    hits.retain(|h| h.has_genre(&g));
                    Ok((hits, more))
                } else {
                    let date = today
                        .checked_add_days(Days::new(u64::from(page - 1)))
                        .ok_or("Date out of range.")?;
                    Ok((provider::airing(client?, date).await?, page < 7))
                }
            },
            move |r| Msg::FeedPage(token, page, r),
        )
    }
    pub fn accept_page(
        &mut self,
        page: u32,
        result: Result<(Vec<Hit>, bool), String>,
    ) -> Task<Msg> {
        self.browse.loading = false;
        self.pending = false;
        let (hits, more) = match result {
            Ok(v) => v,
            Err(reason) => {
                self.browse.page_error = Some(reason);
                return Task::none();
            }
        };
        if page == 1 {
            self.results = Some(Vec::new());
        }
        let rows = self.results.get_or_insert_default();
        let mut seen: HashSet<_> = rows.iter().map(|h| h.id).collect();
        let mut tvdb: HashSet<_> = rows.iter().filter_map(Hit::tvdb).collect();
        let old = rows.len();
        rows.extend(
            hits.into_iter()
                .filter(|h| seen.insert(h.id) && h.tvdb().is_none_or(|id| tvdb.insert(id))),
        );
        let duplicate = self.metadata.trending && old == rows.len();
        self.browse.next = if more && !duplicate {
            page.checked_add(1)
        } else {
            None
        };
        self.result_art()
    }
    pub fn result_art(&mut self) -> Task<Msg> {
        let Ok(client) = self.client.as_ref() else {
            return Task::none();
        };
        if self.library.hide_art {
            return Task::none();
        }
        let token = self.request;
        let jobs: Vec<_> = self
            .results
            .iter()
            .flatten()
            .filter(|h| self.browse.genre.as_deref().is_none_or(|g| h.has_genre(g)))
            .take(self.browse.limit)
            .filter_map(|h| {
                let id = h.id;
                let url = h.poster()?;
                if self.posters.contains_key(&id) || !self.loading_posters.insert(id) {
                    return None;
                }
                Some(Task::perform(
                    provider::picture(client.clone(), url),
                    move |p| Msg::Poster(token, id, p),
                ))
            })
            .collect();
        let mut jobs = jobs;
        if self.query.is_empty()
            && let Some(h) = self
                .results
                .iter()
                .flatten()
                .find(|h| self.browse.genre.as_deref().is_none_or(|g| h.has_genre(g)))
            && self.hero.as_ref().is_none_or(|(id, _)| *id != h.id)
            && let Some(store) = &self.store
        {
            let id = h.id;
            let tvdb = h.tvdb();
            let dir = store.dir.clone();
            let client = client.clone();
            jobs.push(Task::perform(
                async move {
                    let path = dir.join(format!("backdrop-{id}.jpg"));
                    artwork::load(client, dir, id, tvdb, None, true).await;
                    std::fs::read(path).ok()
                },
                move |bytes| Msg::Hero(token, id, bytes),
            ));
        }
        Task::batch(jobs)
    }
    pub fn load_next(&mut self, limit: usize) -> Task<Msg> {
        if self.page == Page::Library && self.poster_limit == limit {
            if self.visible_shows().len() <= limit {
                return Task::none();
            }
            self.poster_limit += PAGE_SIZE;
            return self.gallery_art(limit);
        }
        if self.page != Page::Discover
            || self.browse.limit != limit
            || self.pending
            || self.browse.loading
        {
            return Task::none();
        }
        let count = self
            .results
            .iter()
            .flatten()
            .filter(|h| self.browse.genre.as_deref().is_none_or(|g| h.has_genre(g)))
            .count();
        if count > limit {
            self.browse.limit += PAGE_SIZE;
            self.result_art()
        } else {
            if count >= limit {
                self.browse.limit += PAGE_SIZE;
            }
            self.request_page()
        }
    }
}
