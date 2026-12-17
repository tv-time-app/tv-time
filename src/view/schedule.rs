//! Month grid and episode interactions.
use super::*;
use iced::widget::column;

struct Listing<'a> {
    show: &'a Show,
    first: &'a Episode,
    count: usize,
    watched: bool,
    downloaded: bool,
}
fn listings<'a>(entries: &[(&'a Show, &'a Episode)], group: bool) -> Vec<Listing<'a>> {
    let mut out: Vec<Listing> = vec![];
    let mut ids = std::collections::HashMap::<u64, usize>::new();
    for &(show, e) in entries {
        if group && let Some(&i) = ids.get(&show.id) {
            let g = &mut out[i];
            g.count += 1;
            g.watched &= e.marks.watched_at.is_some();
            g.downloaded &= e.marks.downloaded;
        } else {
            ids.insert(show.id, out.len());
            out.push(Listing {
                show,
                first: e,
                count: 1,
                watched: e.marks.watched_at.is_some(),
                downloaded: e.marks.downloaded,
            });
        }
    }
    out
}

/// The row pitch, badge and overflow count share the same height budget.
/// Compact windows retain the episode titles whenever another row fits.
fn event_slots(height: f32, weeks: usize, error: bool) -> usize {
    let cell = (height - 156. - if error { 56. } else { 0. }) / weeks as f32;
    ((cell - 37.) / 25.).clamp(1., 14.) as usize
}
fn region(p: Colors, state: button::Status, radius: f32) -> button::Style {
    let fill = match state {
        button::Status::Hovered => p.ink.scale_alpha(if p.dark { 0.12 } else { 0.07 }),
        button::Status::Pressed => p.ink.scale_alpha(0.17),
        _ => Color::TRANSPARENT,
    };
    button::Style {
        text_color: p.ink,
        border: iced::border::rounded(radius),
        ..Default::default()
    }
    .with_background(fill)
}

impl App {
    fn listing<'a>(&self, line: &Listing<'a>, date: NaiveDate, width: f32, p: Colors) -> Ui<'a> {
        let lang = self.display.language;
        let show = line.show;
        let ep = line.first;
        let checked = line.watched;
        let complete = line.downloaded && self.display.show_downloads;
        let air = ep
            .airs
            .unwrap()
            .with_timezone(&Local)
            .format("%H:%M")
            .to_string();
        let code = ep.code();
        let heading = if checked { p.muted } else { p.ink };
        let mark = line.count == 1 && width >= 89.;
        let available = width - 11. - if mark { 22. } else { 0. };
        let size = if width >= 126. { 12.5 } else { 12. };
        let weight = if checked { BODY } else { SEMIBOLD };
        let mut info = column![].width(Fill);
        let suffix = if line.count > 1 {
            format!("×{}", line.count)
        } else if self.display.codes && width >= 104. {
            ep.number.map(|n| format!("E{n:02}")).unwrap_or_default()
        } else {
            String::new()
        };
        let title_width = if suffix.is_empty() {
            available
        } else {
            available - suffix.chars().count() as f32 * 7. - 6.
        };
        let mut headline = row![
            text(single_line(&show.name, title_width, size, weight))
                .width(Fill)
                .font(weight)
                .size(size)
                .height(17)
                .align_y(Center)
                .color(heading)
                .shaping(text::Shaping::Auto)
                .wrapping(text::Wrapping::None)
        ]
        .align_y(Center)
        .spacing(4);
        if !suffix.is_empty() {
            headline = headline.push(text(suffix).font(MONO).size(11).color(p.muted));
        }
        info = info.push(headline);
        let ep_title = self
            .metadata
            .episode(show.id, ep)
            .map(|v| v.title.as_str())
            .filter(|t| !t.is_empty())
            .unwrap_or(&ep.title);

        let body = button(info)
            .width(Fill)
            .padding([2, 6])
            .clip(true)
            .on_press(if line.count > 1 {
                Msg::Pick(date)
            } else {
                Msg::Preview(show.id, ep.id)
            })
            .style(move |_, s| region(p, s, 7.));
        let details = if line.count > 1 {
            format!("{}\n{}  ·  {air}", show.name, lang.episodes(line.count))
        } else {
            format!("{}\n{code}  ·  {air}\n{}", show.name, ep_title)
        };
        let details = if complete {
            format!("{details}\n{}", lang.label("Downloaded"))
        } else {
            details
        };
        let mut strip = row![self.hint(body, details)].width(Fill);
        if mark {
            let path = if checked {
                "M4 12L9 17L20 6"
            } else if complete {
                "M21 12A9 9 0 1 1 3 12A9 9 0 0 1 21 12M9 11L12 14L15 11"
            } else {
                "M21 12A9 9 0 1 1 3 12A9 9 0 0 1 21 12"
            };
            let glyph = icon(path)
                .width(17)
                .height(17)
                .style(move |_, state| svg::Style {
                    color: Some(if state == svg::Status::Hovered {
                        p.ink
                    } else if checked || complete {
                        p.lagoon
                    } else {
                        p.muted.scale_alpha(0.86)
                    }),
                });
            let btn = button(container(glyph).center(22))
                .padding(0)
                .on_press(Msg::Toggle(show.id, ep.id, Toggle::Watched))
                .style(move |_, s| region(p, s, 11.));
            let hint = lang.label(if checked {
                "Mark unwatched"
            } else {
                "Mark watched"
            });
            strip = strip.push(self.hint(btn, hint.into()));
        }
        container(strip.align_y(Center).height(22))
            .width(Fill)
            .style(move |_| {
                bg(if checked {
                    Color::TRANSPARENT
                } else {
                    p.card.scale_alpha(0.92)
                })
                .border(iced::border::rounded(8))
            })
            .into()
    }
    pub(super) fn calendar(&self, p: Colors, on_art: bool) -> Ui<'_> {
        let lang = self.display.language;
        let origin = tv_time_core::calendar_origin(self.start, self.library.monday_first);
        let days = self.filtered_days::<42>(origin);
        let wide = self.window.width
            - 40.
            - if self.has_drawer() && self.day.is_none() {
                INSPECTOR
            } else {
                0.
            };
        let cell_width = (wide - 6.) / 7. - 8.;
        let narrow = wide < 570.;
        let compact = self.window.height < 710. || narrow;
        let mut labels = row![].spacing(1);
        for i in 0..7 {
            let date = origin + Days::new(i);
            let day = container(text(lang.weekday(date)).size(12).font(BODY).color(p.muted))
                .width(Fill)
                .padding([4, 9]);
            labels = labels.push(day.align_x(iced::Alignment::End));
        }
        let mut month = column![labels].height(Fill).width(Fill);
        // Keep only the weeks that contain a day of the selected month.
        let weeks = if (origin + Days::new(35)).month() == self.start.month() {
            6
        } else if (origin + Days::new(28)).month() == self.start.month() {
            5
        } else {
            4
        };
        let slots = event_slots(self.window.height, weeks, self.error.is_some());
        for w in 0..weeks {
            let mut week = row![].height(Fill);
            for i in 0..7 {
                let idx = w * 7 + i;
                let date = origin + Days::new(idx as u64);
                let today = date == self.today;
                let selected = self.day == Some(date);
                let adjacent = date.month() != self.start.month();
                let entries = &days[idx];
                let lines = listings(entries, self.display.group);
                let badge_size = if compact { 24 } else { 28 };
                let number = text(date.day().to_string())
                    .font(SEMIBOLD)
                    .size(if compact { 14 } else { 15 })
                    .color(if today {
                        p.paper
                    } else if adjacent {
                        p.muted.scale_alpha(0.76)
                    } else {
                        p.ink
                    });
                let badge = button(container(number).center(badge_size))
                    .padding(0)
                    .on_press(Msg::Pick(date))
                    .style(move |_, state| {
                        let mut style = region(p, state, 24.);
                        if today {
                            style = style.with_background(p.ink)
                        }
                        if selected {
                            style.border = style
                                .border
                                .width(if today { 2. } else { 1.25 })
                                .color(if today { p.muted } else { p.ink });
                        } else if today && state == button::Status::Hovered {
                            style = style.with_background(p.ink.scale_alpha(0.78));
                        }
                        style
                    });
                let date_label = container(badge).align_right(Fill).padding([4, 6]);
                // Empty space stays clickable without painting a week-long
                // slab of hover color. Only the actual controls respond visually.
                let hit = button(space().width(Fill).height(Fill))
                    .padding(0)
                    .on_press(Msg::Pick(date))
                    .style(|_, _| button::Style::default());
                let mut cell = stack![hit, date_label].height(Fill).width(Fill).clip(true);
                let max = slots;
                let visible = if narrow {
                    0
                } else if lines.len() > max {
                    max - 1
                } else {
                    max
                };
                let mut list = column![].spacing(3).padding([1, 4]).width(Fill);
                for line in lines.iter().take(visible) {
                    list = list.push(self.listing(line, date, cell_width, p))
                }
                if lines.len() > visible {
                    let count = lines[visible..].iter().map(|l| l.count).sum::<usize>();
                    let caption = if narrow {
                        format!("+{count}")
                    } else if visible == 0 {
                        lang.episodes(count)
                    } else {
                        lang.more(count)
                    };
                    list = list.push(
                        button(
                            text(caption)
                                .size(12)
                                .font(SEMIBOLD)
                                .color(p.muted)
                                .wrapping(text::Wrapping::None),
                        )
                        .padding([3, 5])
                        .on_press(Msg::Pick(date))
                        .clip(true)
                        .style(move |_, s| region(p, s, 7.)),
                    );
                }
                if !lines.is_empty() {
                    cell = cell.push(
                        container(list).padding(iced::Padding::default().top(if compact {
                            31.
                        } else {
                            35.
                        })),
                    )
                }
                if i > 0 {
                    let rule = if on_art {
                        p.line.scale_alpha(0.55)
                    } else {
                        Color::TRANSPARENT
                    };
                    week = week
                        .push(container(space().width(1).height(Fill)).style(move |_| bg(rule)));
                }
                week = week.push(container(cell).width(Fill).height(Fill).style(move |_| {
                    if today {
                        bg(p.ink.scale_alpha(if p.dark { 0.038 } else { 0.03 }))
                    } else {
                        container::Style::default()
                    }
                }));
            }
            month = month
                .push(container(space().height(1).width(Fill)).style(move |_| bg(p.line)))
                .push(week);
        }
        month
            .padding(
                iced::Padding::default()
                    .left(if narrow { 8 } else { 20 })
                    .right(if narrow { 8 } else { 20 })
                    .bottom(8),
            )
            .into()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crowded_calendar() {
        assert_eq!(event_slots(590., 6, true), 1);
        assert!(event_slots(860., 6, false) >= 3);
        assert_eq!(truncate("きょうは晴れ", 4), "きょう…");
    }

    #[test]
    fn day_popover_keeps_month_and_week_at_the_same_width() {
        let (_dir, mut app) = crate::ui_tests::fixture();
        app.window = Size::new(1280., 860.);
        let geometry = |app: &App| {
            let mut month = iced_test::Simulator::with_size(
                iced::Settings::default(),
                app.window,
                app.calendar(app.colors(), false),
            );
            let mut week = iced_test::Simulator::with_size(
                iced::Settings::default(),
                app.window,
                app.week_board(app.colors()),
            );
            (
                month.find("Northbound").unwrap().visible_bounds().unwrap(),
                week.find("Northbound").unwrap().visible_bounds().unwrap(),
            )
        };
        let before = geometry(&app);
        app.day = Some(app.today);
        assert_eq!(geometry(&app), before);
    }

    #[test]
    fn dense_calendar_hover_and_click_targets() {
        use chrono::TimeZone;
        use iced_test::{Simulator, simulator};
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().into()));
        app.start = "2026-05-01".parse().unwrap();
        app.today = "2026-05-12".parse().unwrap();
        app.window = Size::new(1280., 860.);
        let shows = [
            "Harbor",
            "Behind the Scenes",
            "Skyline",
            "Perfect Strangers",
            "The Night Shift",
            "Northbound",
            "Tides",
            "Orbit",
            "Seabird",
            "The Paper Trail",
            "Deep Water",
            "Glass Houses",
        ];
        for (i, title) in shows.iter().enumerate() {
            let mut eps = Vec::new();
            for day in 1..32 {
                let weekday = (day + 4) % 7;
                if weekday != i % 7 && day != 12 && !(day == 13 && i % 3 == 1) {
                    continue;
                }
                let at = Local
                    .with_ymd_and_hms(2026, 5, day as u32, 10 + i as u32, 0, 0)
                    .unwrap()
                    .to_utc();
                eps.push(Episode {
                    id: day as u64,
                    season: 1,
                    number: Some(eps.len() as u32 + 1),
                    airs: Some(at),
                    special: false,
                    title: [
                        "Silent waters",
                        "A long way home",
                        "Chapter three",
                        "The arrival",
                    ][i % 4]
                        .into(),
                    marks: tv_time_core::Marks {
                        watched_at: (day < 8).then_some(at),
                        downloaded: day < 10,
                    },
                });
            }
            app.library.merge(Show {
                id: i as u64 + 1,
                name: title.to_string(),
                episodes: eps,
            });
        }
        {
            for light in [true, false] {
                app.display.appearance = if light {
                    crate::Appearance::Light
                } else {
                    crate::Appearance::Dark
                };
                let render = || {
                    Simulator::with_size(
                        iced::Settings {
                            default_font: BODY,
                            fonts: vec![
                                GEIST.into(),
                                GEIST_BOLD.into(),
                                GEIST_SEMIBOLD.into(),
                                MONO_FONT.into(),
                            ],
                            ..Default::default()
                        },
                        app.window,
                        app.view(),
                    )
                };
                let mut sim = render();
                let bounds = sim.find("Skyline").unwrap().visible_bounds().unwrap();
                sim.point_at(bounds.center());
                if let Some(path) = std::env::var_os("TV_TIME_SCREENSHOTS") {
                    let dir = std::path::PathBuf::from(path);
                    std::fs::create_dir_all(&dir).unwrap();
                    let name = format!(
                        "dense-{}-{}-hover",
                        "month",
                        if light { "light" } else { "dark" }
                    );
                    assert!(
                        sim.snapshot(&theme(&app))
                            .unwrap()
                            .matches_image(dir.join(name))
                            .unwrap()
                    );
                }
                sim.simulate(simulator::click());
                assert!(matches!(
                    &sim.into_messages().collect::<Vec<_>>()[..],
                    [Msg::Preview(3, _)]
                ));
                let mut sim = render();
                let col_width = (app.window.width - 40. - 6.) / 7.;
                let mark = iced::Point::new(bounds.x + col_width - 22., bounds.center_y());
                sim.point_at(mark);
                sim.simulate(simulator::click());
                let messages = sim.into_messages().collect::<Vec<_>>();
                assert!(
                    matches!(&messages[..], [Msg::Toggle(3, _, Toggle::Watched)]),
                    "mark action at {mark:?}: {messages:?}"
                );
                let mut sim = render();
                sim.click("12").unwrap();
                assert!(
                    matches!(&sim.into_messages().collect::<Vec<_>>()[..],[Msg::Pick(d)] if *d==app.today)
                );
                let mut sim = render();
                let mut empty = sim.find("10").unwrap().visible_bounds().unwrap().center();
                empty.y += 79.;
                sim.point_at(empty);
                sim.simulate(simulator::click());
                assert!(
                    matches!(&sim.into_messages().collect::<Vec<_>>()[..],[Msg::Pick(d)] if d.day()==10)
                );
            }
        }
    }
}
