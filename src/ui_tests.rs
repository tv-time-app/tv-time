use super::*;
use airlume_core::Episode;
use chrono::TimeZone;
use iced_test::Simulator;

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
fn click(app: &mut App, label: &str) {
    let mut sim = render(app);
    sim.click(label).unwrap();
    let messages: Vec<_> = sim.into_messages().collect();
    assert!(!messages.is_empty(), "No action for {label}");
    for msg in messages {
        let _ = app.update(msg);
    }
}
fn snapshot(app: &App, name: &str) {
    if let Some(dir) = std::env::var_os("AIRLUME_SCREENSHOTS") {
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
fn fixture() -> (tempfile::TempDir, App) {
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
    click(&mut app, "Close");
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
                    marks: airlume_core::Marks {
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
    click(&mut app, "Downloads");
    snapshot(&app, "downloads");
    assert_eq!(app.page, Page::Transfers);
    click(&mut app, "Search indexer");
    assert!(app.services.show_source);
    snapshot(&app, "indexer");
    click(&mut app, "Done");
    let _ = app.update(Msg::Go(Page::Connections));
    app.services.client_id.clear();
    snapshot(&app, "sync");
    click(&mut app, "Done");
    click(&mut app, "Unwatched");
    assert!(app.backlog);
    snapshot(&app, "unwatched");
    click(&mut app, "Calendar");
    assert!(!app.backlog);
    app.library.shows.clear();
    snapshot(&app, "empty");
    click(&mut app, "Library");
    snapshot(&app, "first-run");
    click(&mut app, "Sync & backups");
    assert_eq!(app.page, Page::Connections);
    let _ = app.update(Msg::Go(Page::Settings));
    snapshot(&app, "settings");
    click(&mut app, "Close");
    assert_eq!(app.page, Page::Schedule);
}
