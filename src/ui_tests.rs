use super::*;
use chrono::TimeZone;
use iced_test::Simulator;
use tv_time_core::Episode;

fn render(app: &App) -> Simulator<'_, Msg> {
    Simulator::with_size(
        iced::Settings {
            default_font: view::BODY,
            fonts: vec![
                view::GEIST.into(),
                view::GEIST_BOLD.into(),
                view::GEIST_SEMIBOLD.into(),
                view::MONO_FONT.into(),
            ],
            ..Default::default()
        },
        app.window,
        app.view(),
    )
}
fn click_icon(app: &mut App, id: &'static str) {
    let mut sim = render(app);
    sim.click(iced::widget::Id::new(id)).unwrap();
    let events = sim.into_messages().collect::<Vec<_>>();
    assert!(
        events.iter().any(|m| !matches!(m, Msg::TitlePress(_))),
        "Inactive icon {id}"
    );
    for msg in events {
        let _ = app.update(msg);
    }
}
fn click(app: &mut App, label: &str) {
    let mut sim = render(app);
    sim.click(label).unwrap();
    let messages: Vec<_> = sim.into_messages().collect();
    assert!(!messages.is_empty(), "No action for {label}");
    for msg in messages {
        let _ = app.update(msg);
    }
}
pub(crate) fn snapshot(app: &App, name: &str) {
    if let Some(dir) = std::env::var_os("TV_TIME_SCREENSHOTS") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(
            render(app)
                .snapshot(&view::theme(app))
                .unwrap()
                .matches_image(dir.join(name))
                .unwrap()
        );
    }
}
pub(crate) fn fixture() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::with_store(Store::at(dir.path().into()));
    app.start = "2026-05-01".parse().unwrap();
    app.today = "2026-05-12".parse().unwrap();
    app.window = Size::new(820., 590.);
    for (i, name) in [
        "Northbound",
        "Blue Harbor",
        "Glass Houses",
        "The Little Workshop",
        "An extraordinarily long series title",
    ]
    .into_iter()
    .enumerate()
    {
        let episodes = (1..=4)
            .map(|n| {
                let time = Local
                    .with_ymd_and_hms(
                        2026,
                        5,
                        if n == 2 { 12 } else { n * 7 + i as u32 % 3 },
                        18 + i as u32,
                        0,
                        0,
                    )
                    .unwrap();
                Episode {
                    id: n as u64,
                    season: 1,
                    number: Some(n),
                    airs: Some(time.to_utc()),
                    title: format!("Chapter {n}"),
                    special: false,
                    marks: Default::default(),
                }
            })
            .collect();
        app.library.merge(Show {
            id: i as u64,
            name: name.into(),
            episodes,
        });
    }
    (dir, app)
}
#[test]
fn crowded_day_and_episode_controls() {
    let (_dir, mut app) = fixture();
    snapshot(&app, "compact");
    click(&mut app, "5 episodes");
    assert_eq!(app.day, Some(app.today));
    snapshot(&app, "day");
    click(&mut app, "Watched");
    let show = app.library.show(0).unwrap();
    assert!(show.episodes[1].marks.watched_at.is_some());
    click(&mut app, "Northbound");
    assert_eq!(app.selection, Some(0));
    snapshot(&app, "show");
    let mut sim = render(&app);
    sim.click(iced::widget::Id::new("inspector-close")).unwrap();
    let events: Vec<_> = sim.into_messages().collect();
    assert!(matches!(&events[..], [Msg::ClosePanel]));
    for event in events {
        let _ = app.update(event);
    }
    assert!(app.selection.is_none());
    app.window = Size::new(1220., 820.);
    snapshot(&app, "month");
}
#[test]
fn month_picker_and_poster_fallback() {
    let (_dir, mut app) = fixture();
    click(&mut app, "May 2026");
    assert_eq!(app.month_picker, Some(2026));
    snapshot(&app, "picker");
    click(&mut app, "Dec");
    assert_eq!(app.start.month(), 12);
    let _ = app.update(Msg::Go(Page::Library));
    snapshot(&app, "favorites");
    click(&mut app, "Blue Harbor");
    assert_eq!(app.selection, Some(1));
    click(&mut app, "Details");
    click(&mut app, "Remove");
    click(&mut app, "Cancel");
    assert!(app.library.show(1).is_some() && !app.confirming);
}

#[test]
fn desktop_navigation() {
    let (_dir, mut app) = fixture();
    app.window = Size::new(1280., 860.);
    // A fixed collection exercises the same composition as the design file.
    app.library.shows.clear();
    for (id, (name, dates)) in [
        ("Northbound", vec![4, 11, 12, 16, 19, 25]),
        ("Blue Harbor", vec![1, 7, 12, 15, 19, 23, 26, 29]),
        ("Glass Houses", vec![2, 7, 12, 18, 26]),
        ("The Workshop", vec![6, 13, 20, 27]),
        ("Outpost", vec![4, 9, 16, 22, 25]),
        ("Cirrus", vec![10, 18, 24, 30]),
    ]
    .into_iter()
    .enumerate()
    {
        let episodes = dates
            .into_iter()
            .enumerate()
            .map(|(n, day)| {
                let at = Local
                    .with_ymd_and_hms(2026, 5, day, 18 + id as u32, 0, 0)
                    .unwrap()
                    .to_utc();
                Episode {
                    id: n as u64 + 1,
                    season: 1,
                    number: Some(n as u32 + 1),
                    title: format!("Chapter {}", n + 1),
                    airs: Some(at),
                    special: false,
                    marks: tv_time_core::Marks {
                        watched_at: (day < 12).then_some(at),
                        downloaded: day < 12,
                    },
                }
            })
            .collect();
        app.library.merge(Show {
            id: id as u64,
            name: name.into(),
            episodes,
        });
    }
    assert_eq!(
        app.library
            .shows
            .iter()
            .map(|s| s.episodes.len())
            .sum::<usize>(),
        32
    );
    snapshot(&app, "calendar");
    click(&mut app, "Library");
    snapshot(&app, "library");
    click_icon(&mut app, "settings");
    click(&mut app, "Downloads");
    snapshot(&app, "download-settings");
    click(&mut app, "Open downloads");
    assert_eq!(app.page, Page::Downloads);
    click(&mut app, "Options");
    snapshot(&app, "embedded-options");
    click(&mut app, "Library");
    click_icon(&mut app, "settings");
    click(&mut app, "Downloads");
    click(&mut app, "External client");
    snapshot(&app, "downloads");
    assert_eq!(app.page, Page::Transfers);
    click_icon(&mut app, "indexer");
    assert!(app.services.show_source);
    snapshot(&app, "indexer");
    click_icon(&mut app, "done");
    click_icon(&mut app, "settings");
    click(&mut app, "Sync & backups");
    app.services.client_id.clear();
    snapshot(&app, "sync");
    click(&mut app, "Close");
    click(&mut app, "Library");
    click_icon(&mut app, "settings");
    click(&mut app, "Calendar options");
    click(&mut app, "Unwatched this month");
    assert!(app.backlog);
    snapshot(&app, "unwatched");
    click(&mut app, "Calendar");
    assert!(!app.backlog);
    app.library.shows.clear();
    snapshot(&app, "empty");
    click(&mut app, "Library");
    snapshot(&app, "first-run");
    assert!(render(&app).find("Sync & backups").is_err());
    click_icon(&mut app, "settings");
    snapshot(&app, "settings");
    click(&mut app, "Close");
    assert!(app.settings.is_none());
    assert_eq!(app.page, Page::Library);
}

#[test]
fn appearance_month_and_library_controls() {
    let (dir, mut app) = fixture();
    app.window = Size::new(1180., 780.);
    click_icon(&mut app, "settings");
    click(&mut app, "Light");
    assert!(!app.colors().dark);
    click(&mut app, "System");
    let _ = app.update(Msg::SystemMode(iced::theme::Mode::Dark));
    assert!(app.colors().dark);
    let _ = app.update(Msg::SystemMode(iced::theme::Mode::Light));
    assert!(!app.colors().dark);
    click(&mut app, "Light");
    snapshot(&app, "appearance");
    click(&mut app, "Close");
    snapshot(&app, "light");
    for id in ["previous", "next"] {
        assert!(render(&app).find(iced::widget::Id::new(id)).is_ok());
    }
    let _ = app.update(Msg::Month(1));
    assert_eq!(app.start.month(), 6);
    let _ = app.update(Msg::MonthHome);
    assert_eq!(app.start.month(), 5);
    click(&mut app, "Library");
    click_icon(&mut app, "settings");
    click(&mut app, "Library & metadata");
    click(&mut app, "List");
    click(&mut app, "Close");
    assert!(app.display.list);
    snapshot(&app, "list");
    click(&mut app, "Blue Harbor");
    click(&mut app, "Details");
    snapshot(&app, "details");
    assert!(app.expanded_show);
    drop(app);
    let next = App::with_store(Store::at(dir.path().to_owned()));
    assert!(!next.colors().dark && next.display.list);
}
#[test]
fn grouped_releases_and_specials() {
    let (_dir, mut app) = fixture();
    let show = app.library.shows.iter_mut().find(|s| s.id == 0).unwrap();
    let mut extra = show.episodes[1].clone();
    extra.id = 400;
    extra.number = Some(10);
    extra.special = true;
    extra.season = 0;
    show.episodes.push(extra);
    let _ = app.update(Msg::Specials(false));
    assert_eq!(app.library.days::<1, _>(app.today, &Local)[0].len(), 5);
    let _ = app.update(Msg::ShowSpecials(0, Some(true)));
    assert_eq!(app.library.days::<1, _>(app.today, &Local)[0].len(), 6);
    let _ = app.update(Msg::MarkSeason(0, Some(1)));
    assert!(
        app.library
            .show(0)
            .unwrap()
            .episodes
            .iter()
            .filter(|e| e.special)
            .all(|e| e.marks.watched_at.is_none())
    );
    let _ = app.update(Msg::MarkDay(app.today));
    assert!(
        app.library.days::<1, _>(app.today, &Local)[0]
            .iter()
            .all(|(_, ep)| ep.marks.watched_at.is_some())
    );
}

#[tokio::test]
#[ignore = "Read-only public catalog lookup. Uses a temporary library and backup."]
async fn live_desktop_follow_review_restore() {
    use iced::futures::StreamExt;
    use iced_test::runtime::{Action, task::into_stream};
    async fn run(app: &mut App, first: Msg) {
        let mut tasks = vec![app.update(first)];
        while let Some(task) = tasks.pop() {
            if let Some(mut stream) = into_stream(task) {
                while let Some(action) = stream.next().await {
                    // Window focus and scrolling are handled by Iced in the running app.
                    if let Action::Output(m) = action {
                        tasks.push(app.update(m))
                    }
                }
            }
        }
        assert!(app.error.is_none(), "{:?}", app.error);
    }
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::with_store(Store::at(dir.path().into()));
    app.library.hide_art = true;
    app.page = Page::Discover;
    run(&mut app, Msg::Query("Planet Earth".into())).await;

    let hit = app
        .results
        .as_ref()
        .unwrap()
        .iter()
        .find(|h| h.tvdb() == Some(79257))
        .unwrap();
    let id = hit.id;
    let name = hit.name.clone();
    run(&mut app, Msg::Load(id, name)).await;
    assert_eq!(app.selection, Some(id));
    assert!(app.metadata.details(id).is_some());
    let first = app
        .library
        .show(id)
        .unwrap()
        .episodes
        .iter()
        .find(|e| e.season == 1 && e.number == Some(1))
        .unwrap()
        .id;
    run(&mut app, Msg::Toggle(id, first, Toggle::Watched)).await;
    let file = dir.path().join("backup.json");
    Store::export(&file, &app.library).unwrap();
    let _ = app.update(Msg::Confirm(true));
    let _ = app.update(Msg::Remove(id));
    assert!(app.library.shows.is_empty());
    let api = trakt::Api::new("", None).unwrap();
    let review = reconcile::import(
        &api,
        app.library.clone(),
        &std::fs::read(file).unwrap(),
        dir.path(),
    )
    .await
    .unwrap();
    app.services.staged_at = app.services.revision;
    let epoch = app.services.auth_generation;
    run(
        &mut app,
        integrations::msg(integrations::Event::Ready(epoch, Ok(review))),
    )
    .await;
    run(
        &mut app,
        integrations::msg(integrations::Event::Apply(false)),
    )
    .await;
    assert!(
        dir.path()
            .join("Recovery")
            .read_dir()
            .unwrap()
            .next()
            .is_some()
    );
    drop(app);
    let restarted = App::with_store(Store::at(dir.path().into()));
    let e = restarted
        .library
        .show(id)
        .unwrap()
        .episodes
        .iter()
        .find(|e| e.id == first)
        .unwrap();
    assert!(e.marks.watched_at.is_some() && e.marks.downloaded);
}

#[test]
fn settings_is_modal_and_preserves_calendar_selection() {
    let (_dir, mut app) = fixture();
    assert!(render(&app).find("Sync").is_err());
    assert!(render(&app).find("Unwatched").is_err());
    assert!(render(&app).find("Downloads").is_err());
    click_icon(&mut app, "settings");
    assert!(!app.has_drawer());
    assert_eq!(app.settings, Some(view::Section::Home));
    snapshot(&app, "popover");
    click(&mut app, "Calendar options");
    assert_eq!(app.settings, Some(view::Section::Calendar));
    snapshot(&app, "calendar-settings");
    let mut pop = render(&app);
    pop.point_at(iced::Point::new(12., 75.));
    pop.simulate(iced_test::simulator::click());
    let messages = pop.into_messages().collect::<Vec<_>>();
    assert!(matches!(messages.as_slice(), [Msg::DismissSettings]));
    for msg in messages {
        let _ = app.update(msg);
    }
    assert_eq!(app.settings, None);
    assert!(app.month_picker.is_none());
    click(&mut app, "5 episodes");
    click_icon(&mut app, "settings");
    assert_eq!(app.day, Some(app.today));
    assert!(app.has_drawer());
    for event in iced_test::simulator::tap_key(iced::keyboard::key::Named::Escape, None) {
        if let iced::Event::Keyboard(key) = event {
            let _ = app.update(Msg::Key(key));
        }
    }
    assert_eq!(app.settings, None);
    assert_eq!(app.day, Some(app.today));
}

#[test]
fn pending_artwork_is_scoped_to_the_current_search() {
    let (_dir, mut app) = fixture();
    app.window = Size::new(1180., 780.);
    let _ = app.update(Msg::Go(Page::Discover));
    assert!(app.pending);
    snapshot(&app, "discovery-loading");
    let hit = provider::Hit::from_trakt(&serde_json::json!({
        "title":"Harbor Lights","ids":{"trakt":3},
        "images":{"poster":["media.trakt.tv/shows/harbor-lights.jpg"]}
    }))
    .unwrap();
    let id = hit.id;
    let gen_id = app.request;
    let _ = app.update(Msg::Results(gen_id, Ok(vec![hit])));
    assert!(!app.pending && app.loading_posters.contains(&id));
    snapshot(&app, "poster-loading");
    let _ = app.update(Msg::Poster(gen_id.wrapping_sub(1), id, None));
    assert!(app.loading_posters.contains(&id));
    let _ = app.update(Msg::Poster(gen_id, id, None));
    assert!(app.loading_posters.is_empty());
    render(&app).find("Harbor Lights").unwrap();
    let _ = app.update(Msg::Chart(charts::Event::Open));
    snapshot(&app, "chart-loading");
    let _ = app.update(Msg::Go(Page::Library));
    let _ = app.update(Msg::Select(0));
    app.expanded_show = true;
    app.metadata.loading = true;
    snapshot(&app, "details-loading");
}

#[test]
fn library_watch_button_combines_with_search_and_counts_the_whole_library() {
    let (_dir, mut app) = fixture();
    let now = chrono::Utc::now();
    for show in &mut app.library.shows {
        for ep in &mut show.episodes {
            ep.airs = Some(if ep.id == 4 || show.id == 4 {
                now + chrono::Days::new(5)
            } else {
                now - chrono::Days::new(1)
            });
            if show.id == 0 || ep.id == 1 {
                ep.marks.watched_at = Some(now);
            }
        }
    }
    click(&mut app, "Library");
    let mut library = render(&app);
    assert!(library.find("5 shows").is_err());
    for removed in ["+  Add show", "List", "Title", "Unwatched"] {
        assert!(library.find(removed).is_err());
    }
    drop(library);
    click(&mut app, "To watch");
    assert_eq!(app.visible_shows().len(), 3);
    let _ = app.update(Msg::Filter("   bLuE  ".into()));
    assert_eq!(app.visible_shows()[0].id, 1);
    assert!(render(&app).find("5 shows").is_err());
    click(&mut app, "Up to date");
    assert!(app.visible_shows().is_empty());
    click(&mut app, "Clear filter");
    assert_eq!(app.visible_shows().len(), 5);
    click(&mut app, "To watch");
    click(&mut app, "Up to date");
    assert_eq!(app.visible_shows().len(), 1);
    assert_eq!(app.visible_shows()[0].id, 0);
    snapshot(&app, "library-watched");
    click(&mut app, "All");
    assert_eq!(app.visible_shows().len(), 5);
}

#[test]
fn credits_live_only_in_library_preferences() {
    let (_dir, mut app) = fixture();
    let credit = "TVmaze  ·  CC BY-SA";
    for page in [Page::Schedule, Page::Library, Page::Discover] {
        let _ = app.update(Msg::Go(page));
        let mut ui = render(&app);
        assert!(ui.find(credit).is_err());
        assert!(ui.find("Sync").is_err());
    }
    click_icon(&mut app, "settings");
    click(&mut app, "Library & metadata");
    render(&app).find(credit).unwrap();
    snapshot(&app, "library-settings");
    click(&mut app, "Close");
    assert_eq!(app.page, Page::Discover);
}

#[test]
fn titlebar_clicks_and_tab_clicks_are_distinct() {
    let (_dir, app) = fixture();
    let mut sim = render(&app);
    sim.point_at(iced::Point::new(180., 5.));
    sim.simulate(iced_test::simulator::click());
    sim.simulate(iced_test::simulator::click());
    let events = sim.into_messages().collect::<Vec<_>>();
    assert!(events.iter().any(|m| matches!(m, Msg::ZoomWindow)));
    assert!(!events.iter().any(|m| matches!(m, Msg::DragWindow)));
    let mut sim = render(&app);
    sim.click("Library").unwrap();
    assert!(matches!(
        sim.into_messages().collect::<Vec<_>>().as_slice(),
        [Msg::Go(Page::Library) | Msg::TitlePress(false), ..]
    ));
}

#[test]
fn discovery_debounces_typing_and_rejects_old_requests() {
    let (_dir, mut app) = fixture();
    let _ = app.update(Msg::Go(Page::Discover));
    let mut ui = render(&app);
    ui.click(iced::widget::Id::new("search")).unwrap();
    ui.typewrite("Earth");
    assert!(ui.find("Search").is_err());
    let edits = ui
        .into_messages()
        .filter_map(|msg| {
            if let Msg::Query(value) = msg {
                Some(value)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(edits.last().unwrap(), "Earth");
    let mut tickets = vec![];
    for query in edits {
        let _ = app.update(Msg::Query(query));
        tickets.push(app.request);
    }
    let latest = tickets.pop().unwrap();
    for ticket in tickets {
        let _ = app.update(Msg::SearchDue(ticket));
        assert!(app.browse.waiting && !app.pending);
    }
    let _ = app.update(Msg::SearchDue(latest));
    assert!(app.pending && !app.browse.waiting);
    let previous = app.request;
    let _ = app.update(Msg::Query("Earth II".into()));
    let _ = app.update(Msg::Results(previous, Err("late".into())));
    assert!(app.error.is_none() && app.results.is_none());
    let ticket = app.request;
    let _ = app.update(Msg::Search);
    let generation = app.request;
    let _ = app.update(Msg::SearchDue(ticket));
    assert_eq!(generation, app.request);
    let _ = app.update(Msg::Query("   ".into()));
    assert!(app.query.is_empty() && app.browse.loading && !app.browse.waiting);
    let _ = app.update(Msg::Go(Page::Library));
    let _ = app.update(Msg::FeedPage(generation, 1, Ok((vec![], false))));
    assert!(app.results.is_none() && !app.browse.loading);
}

fn click_genre(app: &mut App) {
    let mut sim = render(app);
    sim.click(iced::widget::Id::new("genre-button")).unwrap();
    for msg in sim.into_messages().collect::<Vec<_>>() {
        let _ = app.update(msg);
    }
    assert!(app.browse.menu);
}

#[test]
fn genres_combine_with_library_filters_and_discovery_independently() {
    let (_dir, mut app) = fixture();
    app.library.hide_art = true;
    app.window = Size::new(1160., 762.);
    for id in 0..5 {
        app.genres.remember(
            id,
            vec![if id == 1 { "comedy" } else { "drama" }.to_owned()],
            app.store.as_ref(),
        )
    }
    click(&mut app, "Library");
    click_genre(&mut app);
    snapshot(&app, "library-genres");
    click(&mut app, "Comedy");
    assert!(!app.browse.menu);
    assert_eq!(app.visible_shows().len(), 1);
    let _ = app.update(Msg::Filter("North".into()));
    assert!(app.visible_shows().is_empty());
    let _ = app.update(Msg::Filter("Blue".into()));
    assert_eq!(app.visible_shows()[0].id, 1);
    click(&mut app, "Discover");
    assert!(app.current_genre().is_none());
    let _ = app.update(Msg::Query("Trial".into()));
    let _ = app.update(Msg::Search);
    let hits=serde_json::from_value(serde_json::json!([
        {"id":34, "name":"Trial One","genres":["Action"]},{"id":35,"name":"Trial Two","genres":["Drama"]}
    ])).unwrap();
    let _ = app.update(Msg::Results(app.request, Ok(hits)));
    click_genre(&mut app);
    snapshot(&app, "discover-genres");
    click(&mut app, "Action");
    let mut view = render(&app);
    view.find("Trial One").unwrap();
    assert!(view.find("Trial Two").is_err());
    drop(view);
    click(&mut app, "Library");
    assert_eq!(app.current_genre(), Some("Comedy"));
    assert_eq!(app.visible_shows().len(), 1);
}

#[test]
fn scrolling_fetches_one_new_batch_for_each_gallery() {
    let (_dir, mut app) = fixture();
    app.library.hide_art = true;
    for i in 10..86 {
        app.library.merge(Show {
            id: i,
            name: format!("Series {i}"),
            episodes: vec![],
        })
    }
    let hits = serde_json::from_value::<Vec<Hit>>(serde_json::Value::Array(
        (0..90)
            .map(|i| serde_json::json!({"id":i,"name":format!("Catalog {i}")}))
            .collect(),
    ))
    .unwrap();
    for page in [Page::Library, Page::Discover] {
        app.page = page;
        app.results = Some(hits.clone());
        let mut sim = render(&app);
        assert!(sim.find("Show more").is_err());
        let frame = || {
            iced::Event::Window(iced::window::Event::RedrawRequested(
                iced::time::Instant::now(),
            ))
        };
        sim.point_at(iced::Point::new(340., 400.));
        sim.simulate([
            frame(),
            iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
                delta: iced::mouse::ScrollDelta::Pixels { x: 0., y: -25000. },
            }),
            frame(),
            frame(),
        ]);
        let limits = sim
            .into_messages()
            .filter_map(|m| {
                if let Msg::MorePosters(n) = m {
                    Some(n)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(limits, [30], "{page:?}");
        for _ in 0..2 {
            let _ = app.update(Msg::MorePosters(limits[0]));
        }
        assert_eq!(
            if page == Page::Library {
                app.poster_limit
            } else {
                app.browse.limit
            },
            60
        );
    }
}

#[test]
fn discovery_pages_deduplicate_retry_and_end() {
    let (_dir, mut app) = fixture();
    app.page = Page::Discover;
    app.library.hide_art = true;
    app.services.client_id = "public".into();
    let _ = app.start_trending();
    let token = app.request;
    let hits: Vec<Hit> =
        serde_json::from_value(serde_json::json!([{"id":5,"name":"Rain"},{"id":6,"name":"Sky"}]))
            .unwrap();
    let _ = app.update(Msg::FeedPage(token, 1, Ok((hits.clone(), true))));
    assert_eq!(app.browse.next, Some(2));
    let _ = app.update(Msg::MorePosters(30));
    let _ = app.update(Msg::FeedPage(token, 2, Err("offline".into())));
    assert_eq!(app.results.as_ref().unwrap().len(), 2);
    let _ = app.update(Msg::RetryFeed);
    let _ = app.update(Msg::FeedPage(token, 2, Ok((hits, true))));
    assert_eq!(app.results.as_ref().unwrap().len(), 2);
    assert!(app.browse.next.is_none() && !app.browse.loading);
}

#[tokio::test]
#[ignore = "Public TVmaze schedule and two genre pages. Temporary profile only."]
async fn live_discover_scroll_with_genre() {
    use iced::futures::StreamExt;
    use iced_test::runtime::{Action, task::into_stream};
    async fn run(app: &mut App, first: Msg) {
        let mut tasks = vec![app.update(first)];
        while let Some(task) = tasks.pop() {
            if let Some(mut stream) = into_stream(task) {
                while let Some(action) = stream.next().await {
                    if let Action::Output(m) = action {
                        tasks.push(app.update(m))
                    }
                }
            }
        }
        assert!(
            app.error.is_none() && app.browse.page_error.is_none(),
            "{:?} {:?}",
            app.error,
            app.browse.page_error
        );
    }
    let (_dir, mut app) = fixture();
    app.library.hide_art = true;
    app.today = Local::now().date_naive();
    run(&mut app, Msg::Go(Page::Discover)).await;
    assert!(!app.results.as_ref().unwrap().is_empty());
    run(&mut app, Msg::Genre(Some("Drama".into()))).await;
    let initial = app.results.as_ref().unwrap().len();
    assert!(initial > 0);
    while app.browse.next == Some(2) {
        let limit = app.browse.limit;
        run(&mut app, Msg::MorePosters(limit)).await;
    }
    let rows = app.results.unwrap();
    assert!(rows.len() > initial);
    assert!(rows.iter().all(|h| discover::matches(&h.genres, "Drama")));
    assert_eq!(
        rows.iter()
            .map(|h| h.id)
            .collect::<std::collections::HashSet<_>>()
            .len(),
        rows.len()
    );
}

#[test]
fn card_actions_and_pack_scopes_keep_the_calendar_in_place() {
    use iced::widget::Id;
    use integrations::{Event, Scope};
    let (_dir, mut app) = fixture();
    app.window = Size::new(1280., 860.);
    app.display.appearance = Appearance::Light;

    let show = app.library.shows.iter_mut().find(|s| s.id == 0).unwrap();
    show.name = "A Knight of the Seven Kingdoms".into();
    show.episodes[2].season = 2;
    show.episodes[3].season = 2;
    show.episodes[3].airs = Some(
        Local
            .with_ymd_and_hms(2099, 1, 1, 18, 0, 0)
            .unwrap()
            .to_utc(),
    );
    show.episodes[2].title =
        "A very long chapter title that should never make the episode controls move".into();
    let _ = app.update(Msg::Select(0));
    let _ = app.update(Msg::Season(Some(1)));
    click(&mut app, "Mark season watched");
    assert!(app.confirm_watch);
    click(&mut app, "Mark watched");
    let episodes = &app.library.show(0).unwrap().episodes;
    assert!(episodes[..2].iter().all(|e| e.marks.watched_at.is_some()));
    assert!(episodes[2..].iter().all(|e| e.marks.watched_at.is_none()));
    click_icon(&mut app, "show-download");
    assert_eq!(app.services.term, "A Knight of the Seven Kingdoms S01");
    assert_eq!(app.services.target, None);
    assert_eq!(
        app.services.finder.as_ref().unwrap().scope,
        Scope::Season(1)
    );
    click_icon(&mut app, "finder-close");
    assert_eq!(app.season, Some(1));
    let _ = app.update(Msg::Season(None));
    snapshot(&app, "show-card");
    click_icon(&mut app, "show-download");
    assert!(app.services.term.ends_with(" Complete"));
    assert_eq!(app.services.target, None);
    let epoch = app.services.search_epoch;
    click_icon(&mut app, "finder-close");
    click_icon(&mut app, "link-0-4");
    assert_eq!(app.services.target, Some((0, 4)));
    assert!(app.services.term.ends_with("S02E04"));
    let _ = app.service(Event::Matches(
        epoch,
        None,
        Ok(vec![indexer::Candidate::default()]),
    ));
    assert!(app.services.results.is_empty());
    let _ = app.service(Event::FindWith(Some(sources::Engine::Knaben)));
    let epoch = app.services.search_epoch;
    let results = (1..=5)
        .map(|i| indexer::Candidate {
            title: format!("A Knight of the Seven Kingdoms S02E04 · Sample {i}"),
            seeds: 100 - i,
            bytes: i * 500_000_000,
            origin: Some(sources::Engine::Knaben),
            ..Default::default()
        })
        .collect();
    let _ = app.service(Event::Matches(epoch, None, Ok(results)));
    let mut manual = render(&app);
    manual.click(Id::new("listing-1")).unwrap();
    assert!(manual.into_messages().any(|m| matches!(m,Msg::Download(e) if matches!(*e,downloads::Event::Start(n,Some(1)) if n==epoch))));
    let mut auto = render(&app);
    auto.click("Auto download").unwrap();
    assert!(auto.into_messages().any(
        |m| matches!(m,Msg::Download(e) if matches!(*e,downloads::Event::Start(n,None) if n==epoch))
    ));
    for (id, expected) in [
        ("finder-open-1", "open"),
        ("finder-magnet-1", "magnet"),
        ("finder-save-1", "save"),
    ] {
        let mut sim = render(&app);
        sim.click(Id::new(id)).unwrap();
        assert!(sim.into_messages().any(|m|matches!(m,Msg::Service(e) if matches!(*e, Event::ListingAction(n,1,ref action) if n==epoch && match action {integrations::Selection::OpenDefault=>expected=="open",integrations::Selection::OpenMagnet=>expected=="magnet",integrations::Selection::Save=>expected=="save",_=>false}))));
    }
    let _ = app.service(Event::ChooseListing(epoch, 1));
    assert_eq!(app.services.finder.as_ref().unwrap().selected, Some(1));
    click(&mut app, "Size");
    assert_eq!(
        app.services.finder.as_ref().unwrap().order,
        integrations::OrderBy::Size
    );
    assert_eq!(app.services.finder.as_ref().unwrap().selected, Some(1));
    click(&mut app, "Seed");
    snapshot(&app, "finder");
    app.window = Size::new(820., 590.);
    app.display.appearance = Appearance::Dark;
    snapshot(&app, "finder-compact");
    let mut sim = render(&app);
    sim.click(Id::new("finder-save-1")).unwrap();
    assert!(sim.into_messages().any(|m|matches!(m,Msg::Service(e) if matches!(*e,Event::ListingAction(n,1,integrations::Selection::Save) if n==epoch))));
    let _ = app.update(Msg::Service(Box::new(Event::Quality("1080p"))));
    assert!(app.services.search_term().ends_with("1080p"));
    assert!(app.services.results.is_empty());
    click_icon(&mut app, "finder-close");
    assert_eq!(app.page, Page::Schedule);
    assert_eq!(app.selection, Some(0));
    assert!(app.services.finder.is_none() && app.services.target.is_none());
    assert_eq!(app.services.source.engine, sources::Engine::Torznab);
    let mut sim = render(&app);
    sim.click(Id::new("show-refresh")).unwrap();
    assert!(sim.into_messages().any(|m| matches!(m, Msg::Load(0, _))));
    click(&mut app, "Mark all watched");
    click(&mut app, "Mark watched");
    let episodes = &app.library.show(0).unwrap().episodes;
    assert!(episodes[..3].iter().all(|e| e.marks.watched_at.is_some()));
    assert!(episodes[3].marks.watched_at.is_none());
}

#[test]
fn toolbar_controls_keep_search_and_bulk_edits_in_scope() {
    use iced::widget::Id;
    let (_dir, mut app) = fixture();
    for width in [820., 979., 980., 1280., 1440.] {
        app.window = Size::new(width, 740.);
        for page in [Page::Library, Page::Discover, Page::Schedule] {
            app.page = page;
            let mut sim = render(&app);
            let tabs = sim.find(Id::new("tabs")).unwrap().visible_bounds().unwrap();
            let settings = sim
                .find(Id::new("settings"))
                .unwrap()
                .visible_bounds()
                .unwrap();
            assert!((tabs.center_x() - width / 2.).abs() < 1.);
            if page == Page::Library {
                let mut bounds = |id| sim.find(Id::new(id)).unwrap().visible_bounds().unwrap();
                let filter = bounds("watch-glass");
                let genre = bounds("genre-button");
                let search = bounds("field-glass");
                assert!((filter.center_x() - tabs.center_x()).abs() < 1.);
                assert!(filter.y >= tabs.y + tabs.height);
                assert!(filter.x + filter.width < genre.x);
                assert!(genre.x + genre.width < search.x);
                assert!(search.x + search.width <= width);
            }
            assert!(settings.x > tabs.x + tabs.width);
            assert!(settings.x + settings.width <= width);
        }
    }
    let _ = app.update(Msg::CalendarFilter("blue".into()));
    assert_eq!(app.filtered_days::<1>(app.today)[0].len(), 1);
    let _ = app.update(Msg::MarkDay(app.today));
    assert!(
        app.library.show(1).unwrap().episodes[1]
            .marks
            .watched_at
            .is_some()
    );
    assert!(
        app.library.show(0).unwrap().episodes[1]
            .marks
            .watched_at
            .is_none()
    );
    click_icon(&mut app, "clear-search");
    assert_eq!(app.filtered_days::<1>(app.today)[0].len(), 5);
}

#[test]
fn show_hover_actions_use_the_right_series() {
    let (_dir, mut app) = fixture();
    app.window = Size::new(1200., 800.);
    app.page = Page::Library;
    if let Some(dir) = std::env::var_os("TV_TIME_SCREENSHOTS") {
        let mut sim = render(&app);
        let pos = sim
            .find(iced::widget::Id::new("show-watch-4"))
            .unwrap()
            .visible_bounds()
            .unwrap()
            .center();
        sim.point_at(pos);
        let path = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&path).unwrap();
        assert!(
            sim.snapshot(&view::theme(&app))
                .unwrap()
                .matches_image(path.join("library-hover"))
                .unwrap()
        );
    }
    click_icon(&mut app, "show-watch-4");
    assert_eq!(app.selection, Some(4));
    assert!(app.confirm_watch);
    let _ = app.update(Msg::ClosePanel);
    click_icon(&mut app, "show-search-4");
    assert_eq!(app.services.finder.as_ref().unwrap().show, Some(4));
    click_icon(&mut app, "finder-close");
    app.page = Page::Discover;
    app.results =
        Some(serde_json::from_value(serde_json::json!([{"id":75,"name":"Harbor"}])).unwrap());
    click_icon(&mut app, "show-search-75");
    assert_eq!(app.services.term, "Harbor Complete");
    assert!(app.library.show(75).is_none());
    click_icon(&mut app, "finder-close");
    click_icon(&mut app, "show-watch-75");
    assert!(app.pending);
    let _ = app.update(Msg::WatchLoaded(
        app.request,
        Ok(Show {
            id: 75,
            name: "Harbor".into(),
            episodes: vec![],
        }),
    ));
    assert!(app.confirm_watch && app.selection == Some(75));
}

#[test]
fn chart_switch_keeps_toolbar_in_place() {
    let (_dir, mut app) = fixture();
    app.page = Page::Discover;
    app.services.client_id = "test".into();
    let pos = |a: &App| {
        render(a)
            .find(iced::widget::Id::new("genre-button"))
            .unwrap()
            .visible_bounds()
            .unwrap()
    };
    let before = pos(&app);
    assert!(render(&app).find("Shows").is_err());
    click_genre(&mut app);
    assert!(render(&app).find("Movies").is_err());
    assert!(render(&app).find("Shows").is_err());
    let _ = app.update(Msg::GenreMenu(false));
    click_icon(&mut app, "movies");
    assert!(app.charts.visible && !app.browse.menu);
    assert_eq!(pos(&app), before);
    click_icon(&mut app, "movies");
    assert!(!app.charts.visible && !app.browse.menu);
    app.library.shows.clear();
    click(&mut app, "Calendar");
    assert!(render(&app).find("+  Add a show").is_err());
    let _ = app.update(Msg::Pick(app.today));
    assert!(render(&app).find("+  Add a show").is_err());
}

#[test]
fn discover_defaults_to_tv_trending_and_restores_it_after_search() {
    let (_dir, mut app) = fixture();
    app.services.client_id = "fixture".into();
    let _ = app.update(Msg::Go(Page::Discover));
    assert!(app.metadata.trending && !app.charts.visible);
    click_icon(&mut app, "trending");
    assert!(!app.metadata.trending);
    let _ = app.update(Msg::Query("Test".into()));
    let _ = app.update(Msg::Query(String::new()));
    assert!(app.metadata.trending);
}

#[test]
fn calendar_keeps_previous_scene_until_latest_selection_is_ready() {
    let (_dir, mut app) = fixture();
    app.display.intensity = 34;
    app.library.hide_art = false;
    app.backdrop = Some(0);
    let _ = app.update(Msg::Select(1));
    let first = app.backdrop_epoch;
    let _ = app.update(Msg::Select(2));
    let _ = app.update(Msg::Backdrop(first, Some(1)));
    assert_eq!(app.backdrop, Some(0));
    let _ = app.update(Msg::Backdrop(app.backdrop_epoch, Some(2)));
    assert_eq!(app.backdrop, Some(2));
    app.change_display(Change::Intensity(0));
    assert_eq!(DisplayPrefs::load(app.store.as_ref()).intensity, 0);
}

#[test]
fn wallpaper_is_scoped_to_visible_library_shows_and_calendar_views() {
    let (dir, mut app) = fixture();
    let path = dir.path().join("backdrop-1.jpg");
    app.backdrop = Some(1);
    app.library.hide_art = false;
    assert!(app.calendar_art().is_none());
    image::RgbImage::new(160, 90).save(&path).unwrap();
    for mode in [appearance::Appearance::Light, appearance::Appearance::Dark] {
        app.display.appearance = mode;
        app.week = None;
        assert_eq!(app.calendar_art(), Some(path.clone()));
        app.week = Some(app.today);
        assert_eq!(app.calendar_art(), Some(path.clone()));
    }
    app.library.hidden.insert(1);
    assert!(app.calendar_art().is_none());
    app.library.hidden.clear();
    app.library.hide_art = true;
    assert!(app.calendar_art().is_none());
    app.library.hide_art = false;
    app.display.intensity = 0;
    assert!(app.calendar_art().is_none());
    app.display.intensity = 34;
    app.backlog = true;
    assert!(app.calendar_art().is_none());
    app.backlog = false;
    for page in [Page::Library, Page::Discover, Page::Downloads] {
        app.page = page;
        assert!(app.calendar_art().is_none());
    }
    app.page = Page::Schedule;
    app.library.shows.retain(|s| s.id != 1);
    assert!(app.calendar_art().is_none());
}

#[tokio::test]
#[ignore = "Fetches TVmaze landscape artwork into a temporary calendar fixture"]
async fn live_calendar_wallpaper_themes() {
    let (dir, mut app) = fixture();
    // This catalog historically listed an 828×315 title banner first.
    let id = crate::migration::TRAKT_BASE + 104;
    let path = dir.path().join(format!("backdrop-{id}.jpg"));
    image::RgbImage::new(828, 315).save(&path).unwrap();
    assert!(
        artwork::load(
            provider::client().unwrap(),
            dir.path().into(),
            id,
            Some(367506),
            None,
            true
        )
        .await
    );
    assert!(artwork::scene_ready(&path));
    let show = &mut app.library.shows[0];
    show.id = id;
    app.backdrop = Some(id);
    app.library.hide_art = false;
    app.display = DisplayPrefs::default();
    app.window = Size::new(1280., 860.);
    for (name, mode) in [
        ("wallpaper-light", appearance::Appearance::Light),
        ("wallpaper-dark", appearance::Appearance::Dark),
    ] {
        app.display.appearance = mode;
        app.week = None;
        snapshot(&app, name);
        app.week = Some(app.today);
        snapshot(&app, &format!("{name}-week"));
    }
}

#[test]
fn glass_week_preview_and_batch_undo() {
    let (_dir, mut app) = fixture();
    app.window = Size::new(1280., 860.);
    click(&mut app, "Week");
    assert!(app.week.is_some());
    snapshot(&app, "week");
    let date = app.week_start();
    click_icon(&mut app, "next");
    assert_eq!(app.week_start(), date + chrono::Days::new(7));
    click_icon(&mut app, "previous");
    assert_eq!(app.week_start(), date);
    let _ = app.update(Msg::Preview(0, 1));
    snapshot(&app, "preview");
    click_icon(&mut app, "close-episode");
    assert!(app.preview.is_none());
    click(&mut app, "Month");
    assert!(app.week.is_none());
    click(&mut app, "Library");
    click(&mut app, "To watch");
    let _ = app.update(Msg::SelectWatch(0, 1));
    let _ = app.update(Msg::SelectWatch(1, 1));
    snapshot(&app, "queue");
    click(&mut app, "Mark watched");
    assert_eq!(app.undo_watch.len(), 2);
    click(&mut app, "Undo");
    assert!(
        app.library.show(0).unwrap().episodes[0]
            .marks
            .watched_at
            .is_none()
    );
}

#[test]
fn first_run_and_download_panel_work_without_an_account() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::with_store(Store::at(dir.path().into()));
    let _ = app.first_run();
    assert!(app.welcome.active);
    app.results = Some(vec![
        serde_json::from_str(r#"{"id":51,"name":"Tiny Harbor"}"#).unwrap(),
    ]);
    app.browse.loading = false;
    app.pending = false;
    app.window = Size::new(820., 590.);
    click(&mut app, "Tiny Harbor");
    snapshot(&app, "welcome-selection");
    click(&mut app, "Follow 1 show");
    let token = app.request;
    let _ = app.update(Msg::Intro(view::Intro::Added(
        token,
        vec![Ok(Show {
            id: 51,
            name: "Tiny Harbor".into(),
            episodes: vec![],
        })],
    )));
    assert!(!app.welcome.active);
    assert!(app.library.show(51).is_some());
    click_icon(&mut app, "downloads-button");
    assert!(app.downloads.popover);
    snapshot(&app, "popover-downloads");
    click(&mut app, "Open downloads");
    assert_eq!(app.page, Page::Downloads);
    assert!(!app.downloads.popover);
    drop(app);
    let mut again = App::with_store(Store::at(dir.path().into()));
    let _ = again.first_run();
    assert!(!again.welcome.active);
}
#[test]
fn calendar_notices_preserve_saved_data() {
    let (_dir, mut app) = fixture();
    app.metadata.unavailable = true;
    click_icon(&mut app, "dismiss-banner");
    assert!(!app.metadata.unavailable);
    app.banner = Some((1, 2));
    click(&mut app, "Mark watched");
    assert!(
        app.library.show(1).unwrap().episodes[1]
            .marks
            .watched_at
            .is_some()
    );
}
