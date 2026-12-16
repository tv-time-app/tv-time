use super::*;
use chrono::TimeZone;
use airlume_core::Episode;
use iced_test::Simulator;

fn render(app: &App) -> Simulator<'_, Msg> {
    Simulator::with_size(Default::default(), app.window, app.view())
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
