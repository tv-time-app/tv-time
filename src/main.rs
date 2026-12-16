#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod artwork;
mod backups;

mod indexer;
mod integrations;
mod migration;
mod trakt;
mod transfers;

mod provider;
mod store;
mod view;

use airlume_core::{Library, Show, Toggle};
use chrono::{Datelike, Local, Months, NaiveDate, Utc};
use iced::{Size, Subscription, Task, keyboard, widget::operation};
use provider::Hit;
use store::Store;

fn main() -> iced::Result {
    iced::application(App::boot, App::update, App::view)
        .default_font(view::BODY)
        .font(view::GEIST)
        .font(view::GEIST_BOLD)
        .font(view::GEIST_SEMIBOLD)
        .font(view::MONO_FONT)
        .title("Airlume")
        .theme(view::theme)
        .window(iced::window::Settings {
            size: Size::new(1280., 860.),
            min_size: Some(Size::new(820., 590.)),
            ..Default::default()
        })
        .subscription(|_| {
            Subscription::batch([
                iced::time::every(std::time::Duration::from_secs(60)).map(|_| Msg::Tick),
                iced::time::every(std::time::Duration::from_secs(10))
                    .map(|_| integrations::msg(integrations::Event::Poll)),
                iced::window::resize_events().map(|(_, size)| Msg::Resize(size)),
                keyboard::listen().map(Msg::Key),
            ])
        })
        .run()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Schedule,
    Library,
    Discover,
    Settings,
    Connections,
    Transfers,
}

#[derive(Clone, Debug)]
enum Msg {
    Go(Page),
    Service(Box<integrations::Event>),
    Month(i8),
    MonthHome,
    Resize(Size),
    Key(keyboard::Event),
    Jump(u32),
    ChooseMonth,
    BrowseYear(i32),
    Filter(String),
    Monday(bool),
    ArtworkEnabled(bool),
    Season(Option<u32>),
    Unwatched(bool),
    MarkDay(NaiveDate),
    Pick(NaiveDate),
    Poster(u64, u64, Option<Vec<u8>>),
    Redraw,
    MorePosters,
    BackupFrequency(backups::Frequency),
    BackupDone(Result<(), String>),
    ClosePanel,
    Backlog,
    Tick,
    Query(String),
    Search,
    Results(u64, Result<Vec<Hit>, String>),
    Load(u64, String),
    Loaded(u64, Result<Show, String>),
    Select(u64),
    Confirm(bool),
    Remove(u64),
    Toggle(u64, u64, Toggle),
    Pair(bool),
    Specials(bool),
    Credit,
    Dismiss,
    More,
}

struct App {
    backups: backups::Backups,
    services: integrations::Services,
    store: Option<Store>,
    library: Library,
    client: Result<reqwest::Client, String>,
    page: Page,
    start: NaiveDate,
    today: NaiveDate,
    day: Option<NaiveDate>,
    posters: std::collections::HashMap<u64, iced::widget::image::Handle>,
    backlog: bool,
    query: String,
    results: Option<Vec<Hit>>,
    pending: bool,
    request: u64,
    selection: Option<u64>,
    confirming: bool,
    error: Option<String>,
    limit: usize,
    window: Size,
    month_picker: Option<i32>,
    poster_limit: usize,
    filter: String,
    season: Option<u32>,
    unwatched: bool,
}

impl App {
    fn boot() -> (Self, Task<Msg>) {
        let mut app = Self::with_store(Store::open());
        let job = Task::batch([app.featured_art(), app.scheduled_copy()]);
        (app, job)
    }
    fn visible_shows(&self) -> Vec<&Show> {
        let filter = self.filter.trim().to_lowercase();
        self.library
            .shows
            .iter()
            .filter(|s| filter.is_empty() || s.name.to_lowercase().contains(&filter))
            .collect()
    }
    fn cover(&self, id: u64, backdrop: bool) -> Task<Msg> {
        let (Ok(client), Some(store)) = (&self.client, &self.store) else {
            return Task::none();
        };
        if self.library.hide_art {
            return Task::none();
        }
        Task::perform(
            artwork::load(
                client.clone(),
                store.dir.clone(),
                id,
                self.library.tvdb.get(&id).copied(),
                self.library.artwork.get(&id).cloned(),
                backdrop,
            ),
            |_| Msg::Redraw,
        )
    }
    fn gallery_art(&self, skip: usize) -> Task<Msg> {
        Task::batch(
            self.visible_shows()
                .iter()
                .take(self.poster_limit)
                .skip(skip)
                .map(|s| self.cover(s.id, false)),
        )
    }
    fn featured_art(&self) -> Task<Msg> {
        if self.window.width < 1100. || self.library.hide_art {
            return Task::none();
        }
        self.upcoming()
            .first()
            .map(|(s, _)| self.cover(s.id, true))
            .unwrap_or_default()
    }
    fn with_store(source: Result<(Store, Library), String>) -> Self {
        let (store, library, error) = match source {
            Ok((s, l)) => (Some(s), l, None),
            Err(e) => (None, Library::default(), Some(e)),
        };
        let today = Local::now().date_naive();
        Self {
            services: integrations::Services {
                client_id: std::env::var("AIRLUME_TRAKT_CLIENT_ID")
                    .ok()
                    .or_else(|| {
                        store.as_ref().and_then(|s| {
                            std::fs::read_to_string(s.dir.join("trakt-client-id")).ok()
                        })
                    })
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
                ..Default::default()
            },
            backups: backups::Backups::load(store.as_ref()),
            store,
            library,
            error,
            today,
            start: today.with_day(1).unwrap(),
            posters: Default::default(),
            backlog: false,
            client: provider::client(),
            page: Page::Schedule,
            day: None,
            query: String::new(),
            results: None,
            pending: false,
            request: 0,
            selection: None,
            confirming: false,
            limit: 60,
            window: Size::new(1280., 860.),
            month_picker: None,
            poster_limit: 30,
            filter: String::new(),
            season: None,
            unwatched: false,
        }
    }

    fn commit(&mut self, change: impl FnOnce(&mut Library)) -> bool {
        let Some(store) = &self.store else {
            return false;
        };
        let mut next = self.library.clone();
        change(&mut next);
        if let Err(e) = store.save(&next) {
            self.error = Some(format!("Change was not saved. {e}"));
            return false;
        }
        self.library = next;
        self.services.revision += 1;
        self.error = None;
        true
    }

    fn cancel(&mut self) {
        self.request += 1;
        self.pending = false;
        self.confirming = false;
        self.month_picker = None;
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Service(e) => return self.service(*e),
            Msg::Resize(size) => {
                let reveal = self.window.width < 1100. && size.width >= 1100.;
                self.window = size;
                if reveal {
                    return self.featured_art();
                }
            }
            Msg::Key(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                use keyboard::{Key, key::Named};
                let next = match key.as_ref() {
                    Key::Named(Named::Escape) if self.confirming => Msg::Confirm(false),
                    Key::Named(Named::Escape)
                        if self.day.is_some()
                            || self.selection.is_some()
                            || self.month_picker.is_some() =>
                    {
                        Msg::ClosePanel
                    }
                    Key::Named(Named::Escape) => Msg::Go(Page::Schedule),
                    Key::Character("k") if modifiers.command() => Msg::Go(Page::Discover),
                    Key::Character("f") if modifiers.command() => Msg::Go(Page::Library),
                    Key::Named(Named::ArrowLeft) if self.page == Page::Schedule => Msg::Month(-1),
                    Key::Named(Named::ArrowRight) if self.page == Page::Schedule => Msg::Month(1),
                    _ => return Task::none(),
                };
                return self.update(next);
            }
            Msg::ChooseMonth => {
                self.backlog = false;
                let was_open = self.month_picker.is_some();
                self.cancel();
                self.day = None;
                self.selection = None;
                self.page = Page::Schedule;
                self.month_picker = if was_open {
                    None
                } else {
                    Some(self.start.year())
                };
            }
            Msg::BrowseYear(delta) => {
                if let Some(y) = self.month_picker {
                    self.month_picker = Some((y + delta).clamp(1, 9999))
                }
            }
            Msg::Jump(m) => {
                if let Some(year) = self.month_picker.take()
                    && let Some(date) = NaiveDate::from_ymd_opt(year, m, 1)
                {
                    self.start = date;
                }
            }
            Msg::Filter(value) => {
                self.selection = None;
                self.confirming = false;
                self.filter = value;
                self.poster_limit = 30;
                return Task::batch([
                    self.gallery_art(0),
                    operation::snap_to("gallery", operation::RelativeOffset::START),
                ]);
            }
            Msg::Monday(v) => {
                self.commit(|l| l.monday_first = v);
            }
            Msg::ArtworkEnabled(v) => {
                self.commit(|l| l.hide_art = !v);
                if v {
                    return self.featured_art();
                }
            }
            Msg::Season(s) => {
                self.season = s;
                self.limit = 60;
                return operation::snap_to("episodes", operation::RelativeOffset::START);
            }
            Msg::Unwatched(v) => {
                self.unwatched = v;
                return self.update(Msg::Season(self.season));
            }
            Msg::MarkDay(day) => {
                let now = Utc::now();
                self.commit(|l| {
                    for ep in l
                        .shows
                        .iter_mut()
                        .filter(|s| !l.hidden.contains(&s.id))
                        .flat_map(|s| &mut s.episodes)
                    {
                        if (!ep.special || l.specials)
                            && ep.marks.watched_at.is_none()
                            && ep.airs.is_some_and(|t| {
                                t <= now && t.with_timezone(&Local).date_naive() == day
                            })
                        {
                            ep.marks.toggle(Toggle::Watched, l.paired, now);
                        }
                    }
                });
            }
            Msg::Go(page) => {
                if self.page == Page::Transfers && page != Page::Transfers {
                    self.services.leave_transfers();
                }
                self.cancel();
                self.page = page;
                self.selection = None;
                self.day = None;
                self.error = None;
                self.backlog = false;
                if page == Page::Discover
                    && self.query.is_empty()
                    && self.results.is_none()
                    && let Ok(client) = &self.client
                {
                    self.pending = true;
                    let token = self.request;
                    return Task::batch([
                        operation::focus("search"),
                        Task::perform(provider::airing(client.clone()), move |r| {
                            Msg::Results(token, r)
                        }),
                    ]);
                }
                if page == Page::Discover {
                    if let Err(e) = &self.client {
                        self.error = Some(e.clone());
                    }
                    return operation::focus("search");
                }
                if page == Page::Schedule {
                    return self.featured_art();
                }
                if page == Page::Library {
                    return Task::batch([self.gallery_art(0), operation::focus("filter")]);
                }
            }
            Msg::BackupFrequency(f) => {
                if let Some(store) = &self.store {
                    if let Err(e) = self.backups.set(store, f) {
                        self.error = Some(format!("Could not save schedule. {e}"))
                    } else {
                        return self.scheduled_copy();
                    }
                }
            }
            Msg::BackupDone(result) => self.backups.finish(result),
            Msg::Tick => {
                let now = Local::now().date_naive();
                if self.start == self.today.with_day(1).unwrap() && self.day.is_none() {
                    self.start = now.with_day(1).unwrap();
                }
                self.today = now;
                return Task::batch([
                    self.service(integrations::Event::Auto),
                    self.scheduled_copy(),
                ]);
            }
            Msg::MonthHome => {
                self.start = self.today.with_day(1).unwrap();
                return self.update(Msg::Go(Page::Schedule));
            }
            Msg::Month(step) => {
                self.cancel();
                self.page = Page::Schedule;
                self.start = match step {
                    0 => self.today.with_day(1).unwrap(),
                    1 if self.start.year() < 9999 || self.start.month() != 12 => {
                        self.start + Months::new(1)
                    }
                    -1 if self.start.year() > 1 || self.start.month() != 1 => {
                        self.start - Months::new(1)
                    }
                    _ => self.start,
                };
                self.day = None;
                self.selection = None;
                self.backlog = false;
            }
            Msg::Pick(date) => {
                self.cancel();
                self.page = Page::Schedule;
                self.day = Some(date);
                self.selection = None;
            }
            Msg::Backlog => {
                if self.page == Page::Transfers {
                    self.services.leave_transfers();
                }
                self.cancel();
                self.page = Page::Schedule;
                self.backlog = true;
                self.day = None;
                self.selection = None;
            }
            Msg::ClosePanel => {
                self.cancel();
                self.day = None;
                self.selection = None;
                if self.page == Page::Settings {
                    self.page = Page::Schedule
                }
            }
            Msg::Poster(token, id, Some(bytes)) if token == self.request => {
                self.posters
                    .insert(id, iced::widget::image::Handle::from_bytes(bytes));
            }
            Msg::MorePosters => {
                let old = self.poster_limit;
                self.poster_limit += 30;
                return self.gallery_art(old);
            }
            Msg::Query(value) => {
                self.cancel();
                self.query = value;
                self.results = None;
                self.error = None;
                if self.query.is_empty() {
                    return self.update(Msg::Go(Page::Discover));
                }
            }
            Msg::Search if !self.pending && !self.query.trim().is_empty() => {
                let client = match &self.client {
                    Ok(c) => c.clone(),
                    Err(e) => {
                        self.error = Some(e.clone());
                        return Task::none();
                    }
                };
                self.cancel();
                self.error = None;
                self.results = None;
                self.pending = true;
                let token = self.request;
                return Task::perform(
                    provider::search(client, self.query.trim().to_owned()),
                    move |r| Msg::Results(token, r),
                );
            }
            Msg::Results(token, result) if token == self.request => {
                self.pending = false;
                match result {
                    Ok(hits) => {
                        self.posters.clear();
                        let jobs: Vec<_> = hits
                            .iter()
                            .filter(|_| !self.library.hide_art)
                            .filter_map(|h| {
                                let id = h.id;
                                Some(Task::perform(
                                    provider::picture(
                                        self.client.as_ref().ok()?.clone(),
                                        h.poster()?,
                                    ),
                                    move |p| Msg::Poster(token, id, p),
                                ))
                            })
                            .collect();
                        self.results = Some(hits);
                        return Task::batch(jobs);
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Msg::Load(id, name) if !self.pending => {
                let client = match &self.client {
                    Ok(c) => c.clone(),
                    Err(e) => {
                        self.error = Some(e.clone());
                        return Task::none();
                    }
                };
                self.cancel();
                self.pending = true;
                self.error = None;
                let token = self.request;
                if let Some(tid) = id.checked_sub(migration::TRAKT_BASE) {
                    let app_id = self.services.client_id.clone();
                    return Task::perform(
                        async move {
                            let api = trakt::Api::new(&app_id, None)?;
                            migration::trakt_show(&api, tid, &name).await
                        },
                        move |r| Msg::Loaded(token, r),
                    );
                }
                return Task::perform(provider::load(client, id, name), move |r| {
                    Msg::Loaded(token, r)
                });
            }
            Msg::Loaded(token, result) if token == self.request => {
                self.pending = false;
                match result {
                    Ok(show) => {
                        let id = show.id;
                        let tvdb = self
                            .results
                            .iter()
                            .flatten()
                            .find(|h| h.id == id)
                            .and_then(Hit::tvdb);
                        if self.commit(|l| {
                            l.merge(show);
                            if let Some(value) = tvdb {
                                l.tvdb.insert(id, value);
                            }
                        }) {
                            return self.update(Msg::Select(id));
                        }
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Msg::Select(id) => {
                self.cancel();
                self.selection = Some(id);
                self.season = None;
                self.unwatched = false;
                if self.page == Page::Discover {
                    self.page = Page::Library;
                    self.filter.clear();
                }
                self.day = None;
                self.limit = 60;
                return Task::batch([
                    self.cover(id, true),
                    operation::snap_to("episodes", operation::RelativeOffset::START),
                ]);
            }
            Msg::More => self.limit += 60,
            Msg::Confirm(v) => self.confirming = v,
            Msg::Remove(id) if self.confirming => {
                self.cancel();
                if self.commit(|l| {
                    l.shows.retain(|s| s.id != id);
                    l.tvdb.remove(&id);
                    l.artwork.remove(&id);
                    l.hidden.remove(&id);
                    l.aliases.remove(&id);
                    l.transfers.retain(|_, v| v.0 != id);
                }) {
                    if let Some(store) = &self.store {
                        for key in ["poster", "backdrop"] {
                            let _ = std::fs::remove_file(store.dir.join(format!("{key}-{id}.jpg")));
                        }
                    }
                    self.selection = None;
                    self.services.forget_show(id);
                    self.limit = 60;
                }
            }
            Msg::Toggle(show, id, action) => {
                self.commit(|l| {
                    if let Some(e) = l
                        .shows
                        .iter_mut()
                        .find(|s| s.id == show)
                        .and_then(|s| s.episodes.iter_mut().find(|e| e.id == id))
                    {
                        e.marks.toggle(action, l.paired, Utc::now());
                        if matches!(action, Toggle::Downloaded) && !e.marks.downloaded {
                            l.transfers.retain(|_, pair| *pair != (show, id));
                        }
                    }
                });
            }
            Msg::Pair(enabled) => {
                self.commit(|l| l.paired = enabled);
            }
            Msg::Specials(enabled) => {
                self.commit(|l| l.specials = enabled);
            }
            Msg::Credit if open::that_detached("https://www.tvmaze.com/api").is_err() => {
                self.error = Some("Visit https://www.tvmaze.com/api for data attribution.".into())
            }
            Msg::Dismiss => self.error = None,
            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_results_and_failed_saves_are_ignored() {
        let d = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(d.path().to_owned()));
        let _ = app.update(Msg::Go(Page::Library));
        let _ = app.update(Msg::Results(0, Err("Stale".into())));
        assert!(app.error.is_none());
        std::fs::create_dir(d.path().join("library.json")).unwrap();
        let _ = app.update(Msg::Pair(false));
        assert!(app.library.paired && app.error.is_some());
    }
    #[tokio::test]
    #[ignore = "Live TVmaze test. Requires internet access."]
    async fn follow_watch_restart_remove() {
        let d = tempfile::tempdir().unwrap();
        let open = || App::with_store(Store::at(d.path().to_owned()));
        let mut app = open();
        let client = provider::client().unwrap();
        let hits = provider::search(client.clone(), "Planet Earth".into())
            .await
            .unwrap();
        let hit = hits.iter().find(|h| h.name == "Planet Earth").unwrap();
        let show = provider::load(client, hit.id, hit.name.clone())
            .await
            .unwrap();
        let ep = show.episodes.first().unwrap().id;
        let (poster, background) = provider::art(provider::client().unwrap(), hit.id).await;
        assert!(poster.is_some() && background.is_some());
        let _ = app.update(Msg::Loaded(0, Ok(show)));
        assert_eq!(app.selection, Some(hit.id));
        let _ = app.update(Msg::Toggle(hit.id, ep, Toggle::Watched));
        drop(app);
        let mut app = open();
        let saved = &app
            .library
            .show(hit.id)
            .unwrap()
            .episodes
            .iter()
            .find(|e| e.id == ep)
            .unwrap()
            .marks;
        assert!(saved.downloaded && saved.watched_at.is_some());
        let _ = app.update(Msg::Remove(hit.id));
        assert!(app.library.show(hit.id).is_some());
        let _ = app.update(Msg::Confirm(true));
        let _ = app.update(Msg::Remove(hit.id));
        drop(app);
        assert!(open().library.shows.is_empty());
    }
}

#[cfg(test)]
mod navigation_tests {
    use super::*;
    use airlume_core::Episode;
    use chrono::Days;
    fn preview() -> (tempfile::TempDir, App) {
        let dir = tempfile::tempdir().unwrap();
        let app = App::with_store(Store::at(dir.path().into()));
        (dir, app)
    }
    #[test]
    fn year_navigation_and_settings_survive_relaunch() {
        let (dir, mut app) = preview();
        app.start = "2027-01-01".parse().unwrap();
        let _ = app.update(Msg::Month(-1));
        assert_eq!(app.start.to_string(), "2026-12-01");
        for msg in [
            Msg::ChooseMonth,
            Msg::BrowseYear(2),
            Msg::Jump(2),
            Msg::Monday(true),
            Msg::ArtworkEnabled(false),
            Msg::Specials(false),
        ] {
            let _ = app.update(msg);
        }
        assert_eq!(app.start.to_string(), "2028-02-01");
        drop(app);
        let (_, l) = Store::at(dir.path().into()).unwrap();
        assert!(l.hide_art && l.monday_first && !l.specials);
    }
    #[test]
    fn mark_day_skips_unknown_hidden_future_and_previously_watched() {
        let (_dir, mut app) = preview();
        let now = Utc::now();
        let past = now - Days::new(2);
        let date = past.with_timezone(&Local).date_naive();
        let episodes = (0..5)
            .map(|id| Episode {
                id,
                season: 1,
                number: Some(id as u32),
                title: format!("Episode {id}"),
                airs: match id {
                    1 => None,
                    2 => Some(now + Days::new(3)),
                    _ => Some(past),
                },
                special: id == 3,
                marks: airlume_core::Marks {
                    watched_at: (id == 4).then_some(past),
                    downloaded: false,
                },
            })
            .collect();
        app.library.merge(Show {
            id: 1,
            name: "Synthetic".into(),
            episodes,
        });
        let _ = app.update(Msg::Specials(false));
        let _ = app.update(Msg::MarkDay(date));
        let _ = app.update(Msg::MarkDay(
            (now + Days::new(3)).with_timezone(&Local).date_naive(),
        ));
        let episodes = &app.library.shows[0].episodes;
        assert!(episodes[0].marks.downloaded);
        assert!(episodes[1..4].iter().all(|e| e.marks.watched_at.is_none()));
        assert_eq!(episodes[4].marks.watched_at, Some(past));
    }
    #[test]
    fn offline_navigation_and_cancelled_load() {
        let (_dir, mut app) = preview();
        app.client = Err("Offline".into());
        let _ = app.update(Msg::Go(Page::Discover));
        let _ = app.update(Msg::Query("Test".into()));
        let _ = app.update(Msg::Search);
        assert_eq!(app.error.as_deref(), Some("Offline"));
        let request = app.request;
        let _ = app.update(Msg::Go(Page::Library));
        let _ = app.update(Msg::Loaded(
            request,
            Ok(Show {
                id: 1,
                name: "Stale".into(),
                episodes: vec![],
            }),
        ));
        assert!(app.library.shows.is_empty() && app.error.is_none());
        for size in [Size::new(820., 590.), Size::new(1920., 1080.)] {
            let _ = app.update(Msg::Resize(size));
            for page in [
                Page::Library,
                Page::Schedule,
                Page::Settings,
                Page::Discover,
            ] {
                let _ = app.update(Msg::Go(page));
                let _ = app.view();
            }
        }
    }
}

#[cfg(test)]
mod ui_tests;

#[cfg(test)]
mod integration_tests;
