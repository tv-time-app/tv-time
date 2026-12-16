//! Month and week share one local-time projection and the same day inspector.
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
fn week_origin(day: NaiveDate, monday: bool) -> NaiveDate {
    let offset = if monday {
        day.weekday().num_days_from_monday()
    } else {
        day.weekday().num_days_from_sunday()
    };
    day - Days::new(u64::from(offset))
}
fn event_slots(height: f32, weeks: usize, error: bool) -> usize {
    let cell = (height - 156. - if error { 56. } else { 0. }) / weeks as f32;
    ((cell - 35.) / 23.).clamp(1., 14.) as usize
}
// The same seven columns cover a wide window and an open inspector.
// Reserve room for wide glyphs. An optional code never forces a title
// to truncate, and a grouped count takes priority over the code.
fn glyph_width(c: char) -> f32 {
    match c {
        'i' | 'j' | 't' | 'f' | 'l' | 'I' | ' ' | '.' | ',' | ':' | ';' | '\'' => 0.33,
        'W' | 'M' | 'w' | 'm' | '@' => 0.92,
        'A'..='Z' => 0.72,
        _ if c.is_ascii() => 0.59,
        _ => 1.0,
    }
}
fn text_width(s: &str, size: f32) -> f32 {
    s.chars().map(glyph_width).sum::<f32>() * size
}
fn fit(s: &str, width: f32, size: f32) -> String {
    if text_width(s, size) <= width {
        return s.into();
    }
    let mut remaining = width - size;
    let mut name = String::new();
    for c in s.chars() {
        remaining -= glyph_width(c) * size;
        if remaining < 0. {
            break;
        }
        name.push(c);
    }
    format!("{}…", name.trim_end())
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
    fn hint<'a>(&self, control: impl Into<Ui<'a>>, words: String) -> Ui<'a> {
        // The mark and episode are siblings. Never open two opposing
        // tooltips or reveal content through an open settings sheet.
        if self.settings.is_some() {
            return control.into();
        }
        let p = self.colors();
        tooltip(
            control,
            container(text(words).size(13).color(p.paper)).max_width(300),
            tooltip::Position::Top,
        )
        .style(move |_| bg(p.ink).border(iced::border::rounded(10)))
        .padding(9)
        .gap(6)
        .delay(std::time::Duration::from_millis(450))
        .into()
    }

    fn week_scroll<'a>(&self, list: Column<'a, Msg>) -> Ui<'a> {
        let p = self.colors();
        let scroller = scrollable(list.padding(iced::Padding {
            left: 4.,
            right: 10.,
            top: 2.,
            bottom: 8.,
        }))
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new().width(8).scroller_width(3),
        ))
        .style(move |theme, state| {
            let active = matches!(
                state,
                scrollable::Status::Dragged { .. }
                    | scrollable::Status::Hovered {
                        is_vertical_scrollbar_hovered: true,
                        ..
                    }
            );
            let mut style = scrollable::default(theme, state);
            style.vertical_rail.background = None;
            style.vertical_rail.scroller.background =
                p.ink.scale_alpha(if active { 0.5 } else { 0.18 }).into();
            style.vertical_rail.scroller.border = iced::border::rounded(4);
            style
        })
        .height(Fill);
        container(scroller)
            .height(Fill)
            .padding(iced::Padding::default().top(49))
            .into()
    }

    fn listing<'a>(&self, line: &Listing<'a>, date: NaiveDate, width: f32, weekly: bool) -> Ui<'a> {
        let lang = self.display.language;
        let p = self.colors();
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
        let available = width - 10. - if mark { 22. } else { 0. };
        let size = if weekly {
            14.
        } else if width >= 126. {
            13.
        } else {
            12.
        };
        let mut info = column![].width(Fill);
        let count = format!("×{}", line.count);
        let suffix = if line.count > 1 && !weekly {
            &count
        } else if self.display.codes
            && !weekly
            && text_width(&show.name, size) + code.len() as f32 * 6.75 + 8. <= available
        {
            &code
        } else {
            ""
        };
        let title_width = available
            - if suffix.is_empty() {
                0.
            } else {
                suffix.chars().count() as f32 * 6.75 + 5.
            };
        let title = if weekly {
            truncate(&show.name, 38)
        } else {
            fit(&show.name, title_width, size)
        };
        let mut headline = row![
            text(title)
                .width(Fill)
                .font(SEMIBOLD)
                .size(size)
                .color(heading)
                .wrapping(if weekly {
                    text::Wrapping::WordOrGlyph
                } else {
                    text::Wrapping::None
                })
        ]
        .align_y(Center)
        .spacing(4);
        if !suffix.is_empty() {
            headline = headline.push(text(suffix.to_owned()).font(MONO).size(10.5).color(p.muted));
        }
        info = info.push(headline);
        let ep_title = self
            .metadata
            .episode(show.id, ep)
            .map(|v| v.title.as_str())
            .filter(|t| !t.is_empty())
            .unwrap_or(&ep.title);
        if weekly {
            info = info.spacing(5);
            let caption = if line.count > 1 {
                lang.episodes(line.count)
            } else {
                truncate(ep_title, 45)
            };
            if !caption.is_empty() {
                info = info.push(
                    text(caption)
                        .size(12.5)
                        .color(p.muted)
                        .wrapping(text::Wrapping::WordOrGlyph),
                );
            }
            let meta_line = if self.display.codes
                && line.count == 1
                && (code.len() + 7) as f32 * 6.8 <= available
            {
                format!("{air}  {code}")
            } else {
                air.clone()
            };
            info = info.push(text(meta_line).font(MONO).size(11).color(p.muted));
        }
        let body = button(info)
            .width(Fill)
            .padding([if weekly { 8 } else { 2 }, 5])
            .clip(true)
            .on_press(Msg::Pick(date))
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
                .width(14)
                .height(14)
                .style(move |_, state| svg::Style {
                    color: Some(if state == svg::Status::Hovered {
                        p.ink
                    } else if checked || complete {
                        p.lagoon
                    } else {
                        p.muted.scale_alpha(0.6)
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
            strip = strip.push(
                container(self.hint(btn, hint.into()))
                    .padding(iced::Padding::default().top(if weekly { 6 } else { 0 })),
            );
        }
        if weekly {
            strip.into()
        } else {
            strip.align_y(Center).height(22).into()
        }
    }
    pub(super) fn calendar(&self) -> Ui<'_> {
        let lang = self.display.language;
        let p = self.colors();
        let weekly = self.week.is_some();
        let origin = self
            .week
            .map(|d| week_origin(d, self.library.monday_first))
            .unwrap_or_else(|| {
                tv_time_core::calendar_origin(self.start, self.library.monday_first)
            });
        let days = self.library.days::<42, _>(origin, &Local);
        let wide = self.window.width - 40. - if self.has_drawer() { INSPECTOR } else { 0. };
        let cell_width = (wide - 6.) / 7. - if weekly { 19. } else { 8. };
        let narrow = wide < 570.;
        let compact = self.window.height < 710. || narrow;
        let label = if weekly {
            lang.week(origin)
        } else {
            lang.month(self.start)
        };
        let prev = tool(
            if weekly {
                lang.label("Previous week")
            } else {
                lang.label("Previous month")
            },
            "M15 6L9 12L15 18",
            Msg::Month(-1),
        );
        let next = tool(
            if weekly {
                lang.label("Next week")
            } else {
                lang.label("Next month")
            },
            "M9 6L15 12L9 18",
            Msg::Month(1),
        );
        let title_room = if narrow {
            wide - 200.
        } else {
            (wide - 162.) / 2. - 32.
        };
        let title_size = (title_room / text_width(&label, 1.)).clamp(
            16.,
            if narrow {
                19.
            } else if compact {
                23.
            } else {
                30.
            },
        );
        let picker = button(
            row![
                title(&label).size(title_size),
                icon("M6 9L12 15L18 9").width(14).height(14)
            ]
            .align_y(Center)
            .spacing(7),
        )
        .padding([4, 5])
        .on_press(Msg::ChooseMonth)
        .style(|t, s| paint(t, CLEAR, s));
        let segment = |name, active: bool| {
            button(
                container(text(lang.label(name)).size(13).font(SEMIBOLD))
                    .center_x(70)
                    .center_y(28),
            )
            .padding(0)
            .on_press_maybe((!active).then_some(Msg::SwitchWeek))
            .style(move |_, status| {
                let fill = if active {
                    p.card
                } else if status == button::Status::Hovered {
                    p.line
                } else {
                    Color::TRANSPARENT
                };
                button::Style {
                    text_color: if active { p.ink } else { p.muted },
                    border: iced::border::rounded(8),
                    ..Default::default()
                }
                .with_background(fill)
            })
        };
        let switch = container(row![segment("Month", !weekly), segment("Week", weekly)])
            .padding(3)
            .style(move |_| bg(p.ink.scale_alpha(0.075)).border(iced::border::rounded(11)));
        let today = ghost(lang.label("Today"), Msg::MonthHome).padding([8, 9]);
        let navigation = row![prev, today, next].align_y(Center);
        let bar = if narrow {
            row![picker, space().width(Fill), navigation]
        } else {
            row![
                container(picker).width(Fill),
                switch,
                container(navigation).align_right(Fill)
            ]
            .spacing(8)
        }
        .align_y(Center)
        .height(if compact { 48 } else { 62 });
        let mut labels = row![].spacing(1);
        for i in 0..7 {
            let date = origin + Days::new(i);
            let day = container(
                text(lang.weekday(date))
                    .size(13)
                    .font(SEMIBOLD)
                    .color(p.muted),
            )
            .width(Fill)
            .padding([7, 7]);
            labels = labels.push(if weekly {
                day.align_x(Center)
            } else {
                day.align_x(iced::Alignment::End)
            });
        }
        let mut month = column![bar, labels].height(Fill).width(Fill);
        // Keep only the weeks that contain a day of the selected month.
        let weeks = if weekly {
            1
        } else if (origin + Days::new(35)).month() == self.start.month() {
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
                let adjacent = !weekly && date.month() != self.start.month();
                let entries = &days[idx];
                let lines = listings(entries, self.display.group);
                let badge_size = if weekly {
                    32
                } else if compact {
                    22
                } else {
                    26
                };
                let number = text(date.day().to_string())
                    .font(SEMIBOLD)
                    .size(if weekly {
                        18
                    } else if compact {
                        14
                    } else {
                        15
                    })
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
                let date_label = if weekly {
                    container(badge).center_x(Fill).padding([7, 0])
                } else {
                    container(badge).align_right(Fill).padding([4, 6])
                };
                // Empty space stays clickable without painting a week-long
                // slab of hover color. Only the actual controls respond visually.
                let hit = button(space().width(Fill).height(Fill))
                    .padding(0)
                    .on_press(Msg::Pick(date))
                    .style(|_, _| button::Style::default());
                let mut cell = stack![hit, date_label].height(Fill).width(Fill).clip(true);
                let max = if weekly {
                    usize::MAX
                } else if compact {
                    1
                } else {
                    slots
                };
                let visible = if narrow {
                    0
                } else if lines.len() > max {
                    max - 1
                } else {
                    max
                };
                let mut list = column![]
                    .spacing(if weekly { 5 } else { 1 })
                    .padding([2, if weekly { 5 } else { 3 }])
                    .width(Fill);
                for (j, line) in lines.iter().take(visible).enumerate() {
                    if weekly && j > 0 {
                        list = list.push(
                            container(space().width(Fill).height(1))
                                .style(move |_| bg(p.ink.scale_alpha(0.075))),
                        );
                    }
                    list = list.push(self.listing(line, date, cell_width, weekly))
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
                    if weekly && !narrow {
                        cell = cell.push(self.week_scroll(list));
                    } else {
                        cell =
                            cell.push(container(list).padding(
                                iced::Padding::default().top(if compact { 26. } else { 31. }),
                            ))
                    }
                }
                if i > 0 {
                    week =
                        week.push(container(space().width(1).height(Fill)).style(move |_| {
                            bg(p.ink.scale_alpha(if weekly { 0.12 } else { 0.075 }))
                        }));
                }
                week = week.push(cell);
            }
            month = month
                .push(container(space().height(1).width(Fill)).style(move |_| bg(p.line)))
                .push(week);
        }
        if self.library.shows.is_empty() && !narrow {
            month = month.push(
                row![action(
                    lang.label("+  Add a show"),
                    Some(Msg::Go(Page::Discover)),
                    FIRE
                ),]
                .align_y(Center)
                .spacing(6)
                .height(44),
            );
        } else if narrow {
            month = month.push(ghost(
                if weekly {
                    lang.label("Month")
                } else {
                    lang.label("Week")
                },
                Msg::SwitchWeek,
            ));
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
    fn week_boundaries() {
        let day = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        assert_eq!(
            week_origin(day, true),
            NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()
        );
        assert_eq!(
            week_origin(day, false),
            NaiveDate::from_ymd_opt(2026, 12, 27).unwrap()
        );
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
        for weekly in [false, true] {
            app.week = weekly.then_some(app.today);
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
                        if weekly { "week" } else { "month" },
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
                    [Msg::Pick(_)]
                ));
                let mut sim = render();
                let col_width = (app.window.width - 40. - 6.) / 7.;
                let mark = iced::Point::new(
                    bounds.x + col_width - if weekly { 30. } else { 22. },
                    bounds.center_y(),
                );
                sim.point_at(mark);
                sim.simulate(simulator::click());
                let messages = sim.into_messages().collect::<Vec<_>>();
                assert!(
                    matches!(&messages[..], [Msg::Toggle(3, _, Toggle::Watched)]),
                    "mark action {weekly} at {mark:?}: {messages:?}"
                );
                let mut sim = render();
                sim.click("12").unwrap();
                assert!(
                    matches!(&sim.into_messages().collect::<Vec<_>>()[..],[Msg::Pick(d)] if *d==app.today)
                );
                let mut sim = render();
                let mut empty = sim.find("10").unwrap().visible_bounds().unwrap().center();
                empty.y += if weekly { 270. } else { 79. };
                sim.point_at(empty);
                sim.simulate(simulator::click());
                assert!(
                    matches!(&sim.into_messages().collect::<Vec<_>>()[..],[Msg::Pick(d)] if d.day()==10)
                );
            }
        }
    }
}
