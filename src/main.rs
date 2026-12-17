#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod appearance;
mod artwork;
mod charts;
mod desktop;
mod discover;
mod download_choice;
#[cfg(test)]
mod download_e2e;
mod downloads;
mod genres;
mod locale;
mod media;
mod metadata;
#[cfg(target_os = "macos")]
mod native_glass;
mod reconcile;
mod rules;
use appearance::{Appearance, Change, DisplayPrefs, Order};
mod backups;

mod indexer;
mod integrations;
mod migration;
mod sources;
mod trakt;
mod transfers;

mod provider;
mod store;
mod stream;
mod view;

use chrono::{Datelike, Local, Months, NaiveDate, Utc};
use iced::{Size, Subscription, Task, keyboard, widget::operation};
use provider::Hit;
use store::Store;
use tv_time_core::{Library, Show, Toggle};

fn main() -> iced::Result {
    iced::application(App::boot, App::update, App::view)
        .default_font(view::BODY)
        .font(view::GEIST)
        .font(view::GEIST_BOLD)
        .font(view::GEIST_SEMIBOLD)
        .font(view::MONO_FONT)
        .title("TV Time")
        .theme(view::theme)
        .style(|_, theme| {
            let mut style = iced::theme::default(theme);
            if view::native() {
                style.background_color = iced::Color::TRANSPARENT;
            }
            style
        })
        .scale_factor(App::desktop_scale)
        .window(iced::window::Settings {
            transparent: cfg!(target_os = "macos"),
            icon: ::image::load_from_memory(include_bytes!("../assets/icon.png"))
                .ok()
                .and_then(|img| {
                    let rgba = img.into_rgba8();
                    let (w, h) = rgba.dimensions();
                    iced::window::icon::from_rgba(rgba.into_raw(), w, h).ok()
                }),
            size: Size::new(1280., 860.),
            exit_on_close_request: false,
            // Keep native window controls, including full screen and tiling.
            #[cfg(target_os = "macos")]
            platform_specific: iced::window::settings::PlatformSpecific {
                title_hidden: true,
                titlebar_transparent: true,
                fullsize_content_view: true,
            },
            min_size: Some(Size::new(820., 590.)),
            ..Default::default()
        })
        .subscription(|app| {
            Subscription::batch([
                desktop::subscription(),
                app.downloads.subscription(),
                iced::system::theme_changes().map(Msg::SystemMode),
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
    Transfers,
    Downloads,
    Media,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum WatchFilter {
    #[default]
    All,
    Unwatched,
    Watched,
}

#[derive(Clone, Debug)]
enum Msg {
    Intro(view::Intro),
    OpenShow(u64),
    DismissBanner,
    SearchDiscover(String),
    Download(Box<downloads::Event>),
    Week(bool),
    SearchFocus,
    Preview(u64, u64),
    PreviewData(u64, u64, Option<artwork::Scene>),
    OpenEpisode,
    ClosePreview,
    SelectWatch(u64, u64),
    ApplyWatch,
    UndoWatch,
    ExpireUndo(u64),
    ClearWatch,
    Hero(u64, u64, Option<Vec<u8>>),
    Genres(genres::Event),
    TitlePress(bool),
    DragWindow,
    ZoomWindow,
    Display(Change),
    SystemMode(iced::theme::Mode),
    Desktop(Box<desktop::Event>),
    Metadata(Box<metadata::Event>),
    Media(Box<media::Event>),

    ExpandShow,
    Chart(charts::Event),
    DownloadSeason(u64, Option<u32>),
    Setting(view::Section),
    DismissSettings,
    ConfirmWatch(bool),
    MarkSeason(u64, Option<u32>),
    ShowSpecials(u64, Option<bool>),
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
    WatchFilter(WatchFilter),
    ClearFilters,
    Monday(bool),
    ArtworkEnabled(bool),
    Season(Option<u32>),
    Unwatched(bool),
    MarkDay(NaiveDate),
    Pick(NaiveDate),
    Poster(u64, u64, Option<Vec<u8>>),
    Redraw,
    #[cfg(target_os = "macos")]
    RealignLights,
    Backdrop(u64, Option<u64>),
    MorePosters(usize),
    SearchDue(u64),
    GenreMenu(bool),
    Genre(Option<String>),
    FeedPage(u64, u32, Result<(Vec<Hit>, bool), String>),
    RetryFeed,
    BackupFrequency(backups::Frequency),
    BackupDone(Result<(), String>),
    ClosePanel,
    Backlog,
    Tick,
    CalendarFilter(String),
    WeeklyShows,
    Query(String),
    Search,
    Results(u64, Result<Vec<Hit>, String>),
    Load(u64, String),
    Loaded(u64, Result<Show, String>),
    Select(u64),
    WatchShow(u64),
    AddAndWatch(u64, String),
    WatchLoaded(u64, Result<Show, String>),
    FindSeries(String),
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
    welcome: view::Welcome,
    banner: Option<(u64, u64)>,
    week: Option<NaiveDate>,
    search_open: bool,
    preview: Option<(u64, u64)>,
    scene: Option<artwork::Scene>,
    selected_watch: std::collections::BTreeSet<(u64, u64)>,
    undo_watch: Vec<(u64, u64, tv_time_core::Marks)>,
    hero: Option<(u64, iced::widget::image::Handle)>,
    browse: discover::Browse,
    genres: genres::Genres,
    title_pressed: bool,
    charts: charts::Charts,
    desktop: desktop::Desktop,
    media: media::Media,
    metadata: metadata::Metadata,
    display: DisplayPrefs,
    system_mode: iced::theme::Mode,

    expanded_show: bool,
    settings: Option<view::Section>,
    backdrop: Option<u64>,
    backdrop_epoch: u64,
    backdrop_attempt: Option<std::time::Instant>,
    rotation: usize,
    backups: backups::Backups,
    services: integrations::Services,
    downloads: downloads::Downloads,
    store: Option<Store>,
    library: Library,
    client: Result<reqwest::Client, String>,
    page: Page,
    start: NaiveDate,
    today: NaiveDate,
    day: Option<NaiveDate>,
    loading_posters: std::collections::HashSet<u64>,
    posters: std::collections::HashMap<u64, iced::widget::image::Handle>,
    backlog: bool,
    query: String,
    results: Option<Vec<Hit>>,
    pending: bool,
    request: u64,
    selection: Option<u64>,
    confirm_watch: bool,
    confirming: bool,
    error: Option<String>,
    limit: usize,
    window: Size,
    month_picker: Option<i32>,
    poster_limit: usize,
    calendar_filter: String,
    filter: String,
    watch_filter: WatchFilter,
    season: Option<u32>,
    unwatched: bool,
}

impl App {
    fn boot() -> (Self, Task<Msg>) {
        let mut app = Self::with_store(Store::open());
        let job = Task::batch([
            app.first_run(),
            iced::system::theme().map(Msg::SystemMode),
            app.featured_art(),
            app.desktop_event(desktop::Event::ScheduledCheck),
            app.scheduled_copy(),
            app.metadata_event(metadata::Event::Tick),
        ]);
        (app, job)
    }
    // Future releases must not make a caught-up show look unwatched.
    fn aired_progress(&self, show: &Show, now: chrono::DateTime<Utc>) -> (usize, usize) {
        let specials = self.library.includes_specials(show.id);
        let mut seen = 0;
        let mut total = 0;
        for ep in &show.episodes {
            if (specials || !ep.special) && ep.airs.is_some_and(|air| air <= now) {
                total += 1;
                seen += usize::from(ep.marks.watched_at.is_some());
            }
        }
        (seen, total)
    }
    fn filtered_days<const N: usize>(
        &self,
        start: NaiveDate,
    ) -> [Vec<(&Show, &tv_time_core::Episode)>; N] {
        let mut days = self.library.days::<N, _>(start, &Local);
        let filter = self.calendar_filter.trim().to_lowercase();
        if !filter.is_empty() {
            for day in &mut days {
                day.retain(|(show, _)| show.name.to_lowercase().contains(&filter));
            }
        }
        days
    }
    fn visible_shows(&self) -> Vec<&Show> {
        let now = Utc::now();
        let filter = self.filter.trim().to_lowercase();
        let mut shows: Vec<_> = self
            .library
            .shows
            .iter()
            .filter(|s| self.library_genre_matches(s.id))
            .filter(|s| filter.is_empty() || s.name.to_lowercase().contains(&filter))
            .filter(|s| match self.watch_filter {
                WatchFilter::All => true,
                WatchFilter::Unwatched => {
                    let (seen, total) = self.aired_progress(s, now);
                    seen < total
                }
                WatchFilter::Watched => {
                    let (seen, total) = self.aired_progress(s, now);
                    total > 0 && seen == total
                }
            })
            .collect();
        match self.display.sort {
            Order::Name => {}
            Order::Recent => shows.sort_by_cached_key(|s| {
                std::cmp::Reverse(s.episodes.iter().filter_map(|e| e.marks.watched_at).max())
            }),
            order => {
                shows.sort_by_cached_key(|s| {
                    let (seen, total) = self.aired_progress(s, now);
                    std::cmp::Reverse(if order == Order::Remaining {
                        total - seen
                    } else {
                        seen * 10000 / total.max(1)
                    })
                });
            }
        }
        shows
    }
    fn cover(&self, id: u64, backdrop: bool) -> Task<Msg> {
        let (Ok(client), Some(store)) = (&self.client, &self.store) else {
            return Task::none();
        };
        if self.library.hide_art {
            return Task::none();
        }
        let backdrop = backdrop && self.display.intensity > 0;
        let epoch = self.backdrop_epoch;
        let path = store.dir.join(format!("backdrop-{id}.jpg"));
        let load = artwork::load(
            client.clone(),
            store.dir.clone(),
            id,
            self.library.tvdb.get(&id).copied(),
            self.library.artwork.get(&id).cloned(),
            backdrop,
        );
        Task::perform(
            async move {
                load.await;
                if backdrop && artwork::scene_ready(&path) {
                    Msg::Backdrop(epoch, Some(id))
                } else {
                    Msg::Redraw
                }
            },
            std::convert::identity,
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
    fn featured_art(&mut self) -> Task<Msg> {
        if self.library.hide_art
            || self.display.intensity == 0
            || self.library.shows.is_empty()
            || self
                .backdrop_attempt
                .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(45))
        {
            return Task::none();
        }
        let (Some(store), Ok(client)) = (&self.store, &self.client) else {
            return Task::none();
        };
        let client = client.clone();
        let dir = store.dir.clone();
        let mut unique = std::collections::HashSet::new();
        let ids: Vec<_> = self
            .library
            .days::<42, _>(self.start, &Local)
            .into_iter()
            .flatten()
            .filter(|(_, e)| e.marks.watched_at.is_none())
            .map(|(s, _)| s.id)
            .chain(
                self.library
                    .shows
                    .iter()
                    .map(|s| s.id)
                    .filter(|id| !self.library.hidden.contains(id)),
            )
            .filter(|id| unique.insert(*id))
            .collect();
        if ids.is_empty() {
            self.backdrop = None;
            return Task::none();
        }
        let start = self.rotation % ids.len();
        let choices: Vec<_> = ids
            .iter()
            .cycle()
            .skip(start)
            .take(ids.len().min(4))
            .map(|&id| {
                (
                    id,
                    self.library.tvdb.get(&id).copied(),
                    self.library.artwork.get(&id).cloned(),
                )
            })
            .collect();
        if self.backdrop.is_none() {
            self.backdrop = choices
                .iter()
                .map(|c| c.0)
                .find(|id| artwork::scene_ready(&dir.join(format!("backdrop-{id}.jpg"))));
        }
        self.backdrop_epoch += 1;
        let epoch = self.backdrop_epoch;
        self.backdrop_attempt = Some(std::time::Instant::now());
        Task::perform(
            async move {
                for (id, tvdb, art) in choices {
                    let cached = dir.join(format!("backdrop-{id}.jpg"));
                    if !artwork::scene_ready(&cached) {
                        artwork::load(client.clone(), dir.clone(), id, tvdb, art, true).await;
                    }
                    if artwork::scene_ready(&cached) {
                        return Some(id);
                    }
                }
                None
            },
            move |id| Msg::Backdrop(epoch, id),
        )
    }
    fn with_store(source: Result<(Store, Library), String>) -> Self {
        let (store, library, error) = match source {
            Ok((s, l)) => (Some(s), l, None),
            Err(e) => (None, Library::default(), Some(e)),
        };
        let today = Local::now().date_naive();
        Self {
            welcome: Default::default(),
            banner: None,
            week: None,
            search_open: false,
            preview: None,
            scene: None,
            selected_watch: Default::default(),
            undo_watch: vec![],
            hero: None,
            services: integrations::Services {
                client_id: std::env::var("TV_TIME_TRAKT_CLIENT_ID")
                    .ok()
                    .or_else(|| {
                        store.as_ref().and_then(|s| {
                            std::fs::read_to_string(s.dir.join("trakt-client-id")).ok()
                        })
                    })
                    .filter(|id| !id.trim().is_empty())
                    .unwrap_or_else(|| include_str!("../assets/trakt-client-id.txt").into())
                    .trim()
                    .to_owned(),
                ..Default::default()
            },
            browse: discover::Browse {
                limit: discover::PAGE_SIZE,
                ..Default::default()
            },
            title_pressed: false,
            desktop: desktop::Desktop::load(store.as_ref()),
            media: Default::default(),
            charts: charts::Charts::load(store.as_ref()),
            metadata: metadata::Metadata::load(store.as_ref()),
            display: DisplayPrefs::load(store.as_ref()),
            system_mode: iced::theme::Mode::None,

            expanded_show: false,
            settings: Default::default(),
            backdrop: None,
            backdrop_epoch: 0,
            backdrop_attempt: None,
            rotation: 0,
            genres: genres::Genres::load(store.as_ref()),
            backups: backups::Backups::load(store.as_ref()),
            downloads: downloads::Downloads::new(store.as_ref()),
            store,
            library,
            error,
            today,
            start: today.with_day(1).unwrap(),
            loading_posters: Default::default(),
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
            confirm_watch: false,
            confirming: false,
            limit: 60,
            window: Size::new(1280., 860.),
            month_picker: None,
            poster_limit: discover::PAGE_SIZE,
            calendar_filter: String::new(),
            filter: String::new(),
            watch_filter: WatchFilter::All,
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
        self.undo_watch.clear();
        self.library = next;
        self.services.revision += 1;
        self.error = None;
        true
    }

    fn cancel(&mut self) {
        self.preview = None;
        self.selected_watch.clear();
        self.request += 1;
        self.browse.waiting = false;
        self.browse.loading = false;
        self.browse.menu = false;
        self.loading_posters.clear();
        self.pending = false;
        self.confirming = false;
        self.confirm_watch = false;
        self.month_picker = None;
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        #[cfg(target_os = "macos")]
        let had_settings = self.settings.is_some();
        #[cfg(target_os = "macos")]
        let align = matches!(&msg, Msg::Resize(_))
            || matches!(&msg,Msg::Desktop(e) if matches!(**e, desktop::Event::Restore(..)|desktop::Event::Zoom(_)));
        #[cfg(target_os = "macos")]
        let layout = |app: &App| {
            (
                app.page,
                app.selection.is_some(),
                app.backlog,
                app.charts.visible,
                app.search_open || !app.calendar_filter.is_empty(),
                app.services.show_source,
                app.colors().dark,
                app.display.language,
                app.desktop_scale(),
            )
        };
        #[cfg(target_os = "macos")]
        let before = layout(self);
        #[cfg(target_os = "macos")]
        let refresh = align || matches!(msg, Msg::RealignLights);
        let task = self.handle_message(msg);
        #[cfg(target_os = "macos")]
        let task = if refresh || before != layout(self) {
            Task::batch([
                task,
                native_glass::sync(self.desktop_scale(), self.colors().dark),
            ])
        } else {
            task
        };
        #[cfg(target_os = "macos")]
        if align || had_settings != self.settings.is_some() {
            return Task::batch([task, desktop::align_lights(self.desktop_scale())]);
        }
        task
    }
    fn handle_message(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Hero(token, id, Some(bytes)) if self.request == token => {
                self.hero = Some((id, iced::widget::image::Handle::from_bytes(bytes)))
            }
            Msg::Intro(e) => return self.intro(e),
            Msg::OpenShow(id)
                if id < migration::TRAKT_BASE
                    && self.library.show(id).is_some()
                    && open::that_detached(format!("https://www.tvmaze.com/shows/{id}"))
                        .is_err() =>
            {
                self.error = Some("Could not open TVmaze.".into())
            }
            Msg::DismissBanner => {
                self.banner = None;
                self.metadata.unavailable = false;
            }
            Msg::SearchDiscover(term) => {
                self.calendar_filter.clear();
                self.search_open = false;
                self.browse.genre = None;
                let _ = self.update(Msg::Go(Page::Discover));
                return self.query_changed(term);
            }
            Msg::SearchFocus => {
                if self.page == Page::Library && self.selection.is_some() {
                    self.selection = None;
                }
                if self.page == Page::Schedule && !self.backlog {
                    self.search_open = !self.search_open && self.calendar_filter.is_empty();
                    if !self.search_open {
                        self.calendar_filter.clear();
                        return Task::none();
                    }
                }
                return operation::focus(match self.page {
                    Page::Library => "filter",
                    Page::Discover if self.charts.visible => "chart-filter",
                    Page::Discover => "search",
                    _ => "calendar-filter",
                });
            }
            Msg::Week(on) => {
                self.day = None;
                self.selection = None;
                self.month_picker = None;
                self.week = on.then_some(if self.start == self.today.with_day(1).unwrap() {
                    self.today
                } else {
                    self.start
                });
                return self.week_images();
            }
            Msg::OpenEpisode => {
                if let Some(scene) = &self.scene
                    && let Some(url) = &scene.url
                    && self.preview.is_some()
                {
                    let _ = open::that_detached(url);
                }
            }
            Msg::PreviewData(id, e, scene) if self.preview == Some((id, e)) => self.scene = scene,
            Msg::Preview(id, ep) => {
                self.scene = None;
                let data = if let (Ok(client), Some(item)) = (
                    &self.client,
                    self.library
                        .show(id)
                        .and_then(|s| s.episodes.iter().find(|e| e.id == ep)),
                ) {
                    Task::perform(
                        artwork::episode_scene(
                            client.clone(),
                            id,
                            self.library.tvdb.get(&id).copied(),
                            item.season,
                            item.number,
                            !self.library.hide_art,
                        ),
                        move |v| Msg::PreviewData(id, ep, v),
                    )
                } else {
                    Task::none()
                };
                self.preview = Some((id, ep));
                return Task::batch([
                    data,
                    self.cover(id, true),
                    self.metadata_event(metadata::Event::Details(id)),
                ]);
            }
            Msg::ClosePreview => self.preview = None,
            Msg::SelectWatch(id, ep) if !self.selected_watch.remove(&(id, ep)) => {
                self.selected_watch.insert((id, ep));
            }
            Msg::ClearWatch => self.selected_watch.clear(),
            Msg::ApplyWatch => {
                let mut undo = vec![];
                let chosen = self.selected_watch.clone();
                let now = Utc::now();
                if self.commit(|l| {
                    for show in &mut l.shows {
                        for ep in &mut show.episodes {
                            if chosen.contains(&(show.id, ep.id))
                                && ep.marks.watched_at.is_none()
                                && ep.airs.is_some_and(|a| a <= now)
                            {
                                undo.push((show.id, ep.id, ep.marks.clone()));
                                ep.marks.toggle(Toggle::Watched, l.paired, now);
                            }
                        }
                    }
                }) {
                    self.selected_watch.clear();
                    self.undo_watch = undo;
                }
            }
            Msg::ExpireUndo(revision) if self.services.revision == revision => {
                self.undo_watch.clear()
            }
            Msg::UndoWatch => {
                let undo = self.undo_watch.clone();
                if self.commit(|l| {
                    for (id, e, marks) in undo {
                        if let Some(ep) = l
                            .shows
                            .iter_mut()
                            .find(|v| v.id == id)
                            .and_then(|show| show.episodes.iter_mut().find(|ep| ep.id == e))
                        {
                            ep.marks = marks;
                        }
                    }
                }) {
                    self.undo_watch.clear();
                }
            }

            #[cfg(target_os = "macos")]
            Msg::RealignLights => return desktop::position_lights(self.desktop_scale()),
            Msg::Key(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) if self.preview.is_some() && self.services.finder.is_none() => self.preview = None,
            Msg::TitlePress(pressed) => self.title_pressed = pressed,
            Msg::DragWindow if std::mem::take(&mut self.title_pressed) => {
                return iced::window::oldest()
                    .then(|id| id.map(iced::window::drag).unwrap_or_default());
            }
            Msg::ZoomWindow => {
                self.title_pressed = false;
                return iced::window::oldest()
                    .then(|id| id.map(iced::window::toggle_maximize).unwrap_or_default());
            }
            Msg::Genres(e) => {
                self.genres.update(e, self.store.as_ref());
                if self.page == Page::Library && self.browse.library_genre.is_some() {
                    return self.gallery_art(0);
                }
            }
            Msg::Chart(e) => return self.chart_event(e),
            Msg::Download(e) => return self.download_event(*e),
            Msg::Service(e) => return self.service(*e),
            Msg::Resize(size) => return self.desktop_resize(size),
            Msg::Desktop(e) => return self.desktop_event(*e),
            Msg::Media(e) => return self.media_event(*e),
            Msg::Metadata(e) => return self.metadata_event(*e),
            Msg::Display(change) => {
                self.change_display(change);
                if matches!(change, Change::Intensity(_))
                    && self.display.intensity > 0
                    && self.backdrop.is_none()
                {
                    return self.featured_art();
                }
                if matches!(change, Change::Sort(_)) {
                    return self.gallery_art(0);
                }
            }
            Msg::SystemMode(mode) => self.system_mode = mode,
            Msg::Setting(section) => {
                self.browse.menu = false;
                self.title_pressed = false;
                self.settings = Some(section);
                // Clear focus from search and password fields beneath the sheet.
                return Task::batch([
                    operation::focus("settings-modal"),
                    operation::snap_to("settings-body", operation::RelativeOffset::START),
                ]);
            }
            Msg::DismissSettings => {
                self.settings = None;
            }
            Msg::ExpandShow => {
                self.confirm_watch = false;
                self.expanded_show = !self.expanded_show;
                self.confirming = false;
                return operation::snap_to("episodes", operation::RelativeOffset::START);
            }
            Msg::ShowSpecials(id, value) => {
                self.commit(|l| {
                    if let Some(v) = value {
                        l.specials_by_show.insert(id, v);
                    } else {
                        l.specials_by_show.remove(&id);
                    }
                });
            }
            Msg::ConfirmWatch(v) => {
                self.confirm_watch = v;
                self.confirming = false;
            }
            Msg::MarkSeason(id, season) | Msg::DownloadSeason(id, season) => {
                self.confirm_watch = false;
                let download = matches!(msg, Msg::DownloadSeason(..));
                let now = Utc::now();
                self.commit(|l| {
                    let specials = l.includes_specials(id);
                    if let Some(show) = l.shows.iter_mut().find(|s| s.id == id) {
                        for ep in &mut show.episodes {
                            if season.is_none_or(|n| n == ep.season)
                                && (!ep.special || specials || season == Some(0))
                                && ep.airs.is_some_and(|t| t <= now)
                            {
                                if download {
                                    ep.marks.downloaded = true
                                } else if ep.marks.watched_at.is_none() {
                                    ep.marks.toggle(Toggle::Watched, l.paired, now);
                                }
                            }
                        }
                    }
                });
            }

            Msg::Key(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                use keyboard::{Key, key::Named};
                if self.services.finder.is_some() {
                    return if key.as_ref() == Key::Named(Named::Escape) {
                        self.service(integrations::Event::CloseFinder)
                    } else {
                        Task::none()
                    };
                }
                if self.browse.menu && key.as_ref() == Key::Named(Named::Escape) {
                    return self.update(Msg::GenreMenu(false));
                }
                if self.settings.is_some() {
                    return if key.as_ref() == Key::Named(Named::Escape) {
                        self.update(Msg::DismissSettings)
                    } else {
                        Task::none()
                    };
                }
                let next = match key.as_ref() {
                    Key::Character(",") if modifiers.command() => Msg::Setting(view::Section::Home),
                    Key::Named(Named::Escape) if self.downloads.popover => {
                        downloads::msg(downloads::Event::Popover)
                    }
                    Key::Named(Named::Escape) if self.search_open => Msg::SearchFocus,
                    Key::Named(Named::Escape) if self.preview.is_some() => Msg::ClosePreview,
                    Key::Named(Named::Escape) if self.charts.visible => {
                        Msg::Chart(charts::Event::Back)
                    }
                    Key::Named(Named::Escape) if self.page == Page::Media => {
                        Msg::Media(Box::new(media::Event::Back))
                    }
                    Key::Named(Named::Escape) if self.confirm_watch => Msg::ConfirmWatch(false),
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
                    self.week = None;
                }
            }
            Msg::WatchFilter(filter) => {
                self.undo_watch.clear();
                self.watch_filter = filter;
                return self.update(Msg::Filter(self.filter.clone()));
            }
            Msg::ClearFilters => {
                self.browse.library_genre = None;
                self.watch_filter = WatchFilter::All;
                return self.update(Msg::Filter(String::new()));
            }
            Msg::CalendarFilter(value) => {
                self.calendar_filter = value;
                self.selection = None;
                self.confirming = false;
                self.month_picker = None;
                return operation::snap_to("episodes", operation::RelativeOffset::START);
            }
            Msg::Filter(value) => {
                self.undo_watch.clear();
                self.selected_watch.clear();
                self.selection = None;
                self.confirming = false;
                self.filter = value;
                self.poster_limit = discover::PAGE_SIZE;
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
                self.backdrop_epoch += 1;
                self.backdrop_attempt = None;
                if v {
                    let mut jobs = vec![self.featured_art()];
                    if self.page == Page::Library {
                        jobs.push(self.gallery_art(0));
                    }
                    if self.page == Page::Discover {
                        jobs.push(self.result_art());
                    }
                    return Task::batch(jobs);
                }
            }
            Msg::Season(s) => {
                self.confirm_watch = false;
                self.season = s;
                self.limit = 60;
                return Task::batch([
                    self.metadata_event(metadata::Event::Episodes),
                    operation::snap_to("episodes", operation::RelativeOffset::START),
                ]);
            }
            Msg::Unwatched(v) => {
                self.unwatched = v;
                return self.update(Msg::Season(self.season));
            }
            Msg::MarkDay(day) => {
                let now = Utc::now();
                let filter = self.calendar_filter.trim().to_lowercase();
                self.commit(|l| {
                    for show in l.shows.iter_mut().filter(|s| {
                        !l.hidden.contains(&s.id)
                            && (filter.is_empty() || s.name.to_lowercase().contains(&filter))
                    }) {
                        let specials = l
                            .specials_by_show
                            .get(&show.id)
                            .copied()
                            .unwrap_or(l.specials);
                        for ep in &mut show.episodes {
                            if (!ep.special || specials)
                                && ep.marks.watched_at.is_none()
                                && ep.airs.is_some_and(|t| {
                                    t <= now && t.with_timezone(&Local).date_naive() == day
                                })
                            {
                                ep.marks.toggle(Toggle::Watched, l.paired, now);
                            }
                        }
                    }
                });
            }
            Msg::Go(page) => {
                if self.welcome.adding {
                    return Task::none();
                }
                if self.welcome.active {
                    self.query.clear();
                    self.results = None;
                }
                self.welcome = Default::default();
                self.downloads.popover = false;
                self.search_open = false;
                self.calendar_filter.clear();
                self.undo_watch.clear();
                if self.page == Page::Transfers && page != Page::Transfers {
                    self.services.leave_transfers();
                }
                self.cancel();
                self.charts.visible = false;
                self.page = page;
                self.settings = Default::default();
                self.selection = None;
                self.day = None;
                self.error = None;
                self.backlog = false;
                if page == Page::Discover {
                    let default_feed = !self.services.client_id.trim().is_empty();
                    let load = if self.results.is_some()
                        && (!self.query.is_empty() || self.metadata.trending == default_feed)
                    {
                        self.result_art()
                    } else if self.query.trim().is_empty() {
                        self.start_trending()
                    } else {
                        self.query_changed(self.query.clone())
                    };
                    return Task::batch([load, operation::focus("search")]);
                }
                if page == Page::Schedule {
                    return Task::batch([self.featured_art(), self.week_images()]);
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
                let mut art = Task::none();
                if self.display.rotate
                    && self.page == Page::Schedule
                    && !self.has_drawer()
                    && !self.library.hide_art
                {
                    self.rotation = self.rotation.wrapping_add(1);
                    art = self.featured_art();
                }
                return Task::batch([
                    art,
                    self.desktop_event(desktop::Event::Tick),
                    self.desktop_event(desktop::Event::ScheduledCheck),
                    self.metadata_event(metadata::Event::Tick),
                    self.service(integrations::Event::Auto),
                    self.scheduled_copy(),
                ]);
            }
            Msg::MonthHome => {
                if self.week.is_some() {
                    self.week = Some(self.today);
                }
                self.start = self.today.with_day(1).unwrap();
                return self.update(Msg::Go(Page::Schedule));
            }
            Msg::Month(step) => {
                self.cancel();
                self.page = Page::Schedule;

                if let Some(day) = self.week {
                    let d = if step == 0 {
                        self.today
                    } else {
                        day.checked_add_signed(chrono::Duration::days(7 * i64::from(step)))
                            .unwrap_or(day)
                    };
                    self.week = Some(d);
                    self.start = d.with_day(1).unwrap();
                    self.day = None;
                    self.selection = None;
                    return self.week_images();
                }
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
                return operation::snap_to("episodes", operation::RelativeOffset::START);
            }
            Msg::Backlog => {
                self.settings = None;
                self.charts.visible = false;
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
            }
            Msg::Backdrop(epoch, Some(id))
                if epoch == self.backdrop_epoch
                    && self.library.show(id).is_some()
                    && !self.library.hidden.contains(&id) =>
            {
                self.backdrop = Some(id)
            }
            Msg::Poster(token, id, result) if token == self.request => {
                self.loading_posters.remove(&id);
                if let Some(bytes) = result {
                    self.posters
                        .insert(id, iced::widget::image::Handle::from_bytes(bytes));
                }
            }
            Msg::GenreMenu(open) => self.browse.menu = open,
            Msg::Genre(genre) => return self.set_genre(genre),
            Msg::RetryFeed => return self.request_page(),
            Msg::FeedPage(token, page, r)
                if token == self.request
                    && self.browse.next == Some(page)
                    && self.browse.loading =>
            {
                return self.accept_page(page, r);
            }
            Msg::MorePosters(limit) => return self.load_next(limit),
            Msg::WeeklyShows => return self.start_feed(false),
            Msg::Query(value) => return self.query_changed(value),
            Msg::SearchDue(token)
                if self.browse.waiting && self.request == token && self.page == Page::Discover =>
            {
                return self.update(Msg::Search);
            }
            Msg::Search if !self.pending && !self.query.trim().is_empty() => {
                self.browse.waiting = false;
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
                        self.results = Some(hits);
                        return self.result_art();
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
                            if let Some(hit) = self.results.iter().flatten().find(|h| h.id == id) {
                                self.genres
                                    .remember(id, hit.genres.clone(), self.store.as_ref());
                            }
                            if self.selection == Some(id) {
                                return Task::batch([
                                    self.cover(id, true),
                                    self.metadata_event(metadata::Event::Details(id)),
                                ]);
                            }
                            return self.update(Msg::Select(id));
                        }
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Msg::FindSeries(title) => {
                self.services.title_finder(title.clone());
                self.services.term = format!("{title} Complete");
                return Task::batch([self.run_finder_search(), operation::focus("finder-input")]);
            }
            Msg::WatchShow(id) => {
                let job = self.update(Msg::Select(id));
                self.confirm_watch = true;
                return job;
            }
            Msg::AddAndWatch(id, name) => {
                return self.update(Msg::Load(id, name)).map(|m| match m {
                    Msg::Loaded(token, result) => Msg::WatchLoaded(token, result),
                    other => other,
                });
            }
            Msg::WatchLoaded(token, result) if token == self.request => {
                let loaded = result.as_ref().ok().map(|s| s.id);
                let task = self.update(Msg::Loaded(token, result));
                self.confirm_watch =
                    loaded.is_some() && self.selection == loaded && self.error.is_none();
                return task;
            }
            Msg::Select(id) => {
                if self.page == Page::Schedule && self.search_open {
                    self.search_open = false;
                    self.calendar_filter.clear();
                    self.page = Page::Library;
                }
                self.cancel();
                self.selection = Some(id);
                if !self.library.hide_art
                    && self.display.intensity > 0
                    && !self.library.hidden.contains(&id)
                {
                    self.backdrop_epoch += 1;
                    self.backdrop_attempt = Some(std::time::Instant::now());
                }
                self.expanded_show = false;
                self.season = None;
                self.unwatched = false;
                if self.page == Page::Discover {
                    self.page = Page::Library;
                    self.filter.clear();
                    self.browse.library_genre = None;
                    self.watch_filter = WatchFilter::All;
                }
                self.day = None;
                self.limit = 60;
                return Task::batch([
                    self.cover(id, true),
                    self.metadata_event(metadata::Event::Details(id)),
                    operation::snap_to("episodes", operation::RelativeOffset::START),
                ]);
            }
            Msg::More => {
                self.limit += 60;
                return self.metadata_event(metadata::Event::Episodes);
            }
            Msg::Confirm(v) => self.confirming = v,
            Msg::Remove(id) if self.confirming => {
                self.cancel();
                if self.commit(|l| {
                    l.shows.retain(|s| s.id != id);
                    l.tvdb.remove(&id);
                    l.artwork.remove(&id);
                    l.hidden.remove(&id);
                    l.specials_by_show.remove(&id);
                    l.aliases.remove(&id);
                    l.transfers.retain(|_, v| v.0 != id);
                }) {
                    if let Some(store) = &self.store {
                        if let Err(error) = reconcile::forget(&store.dir, id) {
                            self.error = Some(error);
                        }
                        for key in ["poster", "backdrop", "mono-poster", "mono-backdrop"] {
                            let _ = std::fs::remove_file(store.dir.join(format!("{key}-{id}.jpg")));
                        }
                    }
                    self.selection = None;
                    self.services.forget_show(id);
                    if self.backdrop == Some(id) {
                        self.backdrop = None;
                        self.backdrop_attempt = None;
                    }
                    self.forget_media(id);
                    self.limit = 60;
                }
            }
            Msg::Toggle(show, id, action) => {
                let mut before = None;
                let saved = self.commit(|l| {
                    if let Some(e) = l
                        .shows
                        .iter_mut()
                        .find(|s| s.id == show)
                        .and_then(|s| s.episodes.iter_mut().find(|e| e.id == id))
                    {
                        if matches!(action, Toggle::Watched) {
                            before = Some((show, id, e.marks.clone()));
                        }
                        e.marks.toggle(action, l.paired, Utc::now());
                        if matches!(action, Toggle::Downloaded) && !e.marks.downloaded {
                            l.transfers.retain(|_, pair| *pair != (show, id));
                        }
                    }
                });
                if saved
                    && self.page == Page::Schedule
                    && let Some(previous) = before
                {
                    self.undo_watch = vec![previous];
                    let revision = self.services.revision;
                    return Task::perform(
                        async { tokio::time::sleep(std::time::Duration::from_secs(5)).await },
                        move |_| Msg::ExpireUndo(revision),
                    );
                }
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
    use chrono::Days;
    use tv_time_core::Episode;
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
                marks: tv_time_core::Marks {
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
            for page in [Page::Library, Page::Schedule, Page::Discover] {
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
