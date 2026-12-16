use super::*;
use chrono::Days;
use airlume_core::Episode;
use iced::{
    Alignment::Center,
    Color, ContentFit, Element, Fill, Font, Theme, color, font,
    widget::{column, *},
};
type Ui<'a> = Element<'a, Msg>;
const WHITE: Color = Color::WHITE;
const MUTED: Color = color!(0xb3b9c1);
const GOLD: Color = color!(0xffce60);
const RAIL: Color = color!(0x0e1016);
const SURFACE: Color = color!(0x191c23);
const CONTROL: Color = color!(0x30363e);
const GREEN: Color = color!(0x326946);
const CLEAR: Color = Color::TRANSPARENT;
const BOLD: Font = Font {
    weight: font::Weight::Bold,
    ..Font::with_name(if cfg!(target_os = "macos") {
        "Avenir Next"
    } else if cfg!(target_os = "windows") {
        "Segoe UI"
    } else {
        "DejaVu Sans"
    })
};
const DISPLAY: Font = Font {
    weight: font::Weight::Semibold,
    ..Font::with_name(if cfg!(target_os = "macos") {
        "Avenir Next Condensed"
    } else if cfg!(target_os = "windows") {
        "Bahnschrift"
    } else {
        "DejaVu Sans Condensed"
    })
};

pub fn theme(_: &App) -> Theme {
    Theme::custom(
        "Cinema",
        iced::theme::Palette {
            background: RAIL,
            text: WHITE,
            primary: GOLD,
            success: GREEN,
            danger: color!(0xb73942),
            warning: GOLD,
        },
    )
}
fn bg(c: Color) -> container::Style {
    container::Style::default().background(c)
}
fn paint(base: Color, fg: Color, s: button::Status) -> button::Style {
    let (base, fg) = match s {
        button::Status::Hovered | button::Status::Pressed => (GOLD, RAIL),
        button::Status::Disabled => (CONTROL, MUTED),
        _ => (base, fg),
    };
    button::Style {
        text_color: fg,
        border: iced::border::rounded(7),
        ..Default::default()
    }
    .with_background(base)
}
fn action<'a>(label: &str, msg: Option<Msg>, base: Color, fg: Color) -> Button<'a, Msg> {
    button(text(label.to_owned()).size(14))
        .padding([8, 12])
        .on_press_maybe(msg)
        .style(move |_, s| paint(base, fg, s))
}
fn ghost<'a>(label: &str, msg: Msg) -> Button<'a, Msg> {
    action(label, Some(msg), CLEAR, WHITE)
}
fn title<'a>(value: &str) -> Text<'a> {
    text(value.to_owned()).font(BOLD).size(22)
}
fn note<'a>(value: impl Into<String>) -> Text<'a> {
    text(value.into()).size(13).color(MUTED)
}
fn icon<'a>(path: &str, hue: &str) -> Ui<'a> {
    let markup = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path fill="none" stroke="{hue}" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="{path}"/></svg>"#
    );
    svg(svg::Handle::from_memory(markup.into_bytes()))
        .width(22)
        .height(22)
        .into()
}
fn tool<'a>(label: &'static str, path: &str, msg: Msg, active: bool) -> Ui<'a> {
    let graphic = icon(path, if active { "#ffd152" } else { "#ffffff" });
    let hit = button(container(graphic).center(42))
        .padding(0)
        .on_press(msg)
        .style(move |_, s| {
            button::Style {
                border: iced::border::rounded(12),
                ..Default::default()
            }
            .with_background(if active || s == button::Status::Hovered {
                CONTROL
            } else {
                CLEAR
            })
        });
    tooltip(
        hit,
        container(text(label).size(14))
            .padding(8)
            .style(|_| bg(RAIL)),
        tooltip::Position::Right,
    )
    .gap(6)
    .into()
}

impl App {
    pub fn view(&self) -> Ui<'_> {
        if self.store.is_none() {
            return container(
                column![
                    title("Cannot open your library"),
                    text(self.error.as_deref().unwrap_or_default())
                ]
                .spacing(14)
                .max_width(540),
            )
            .center(Fill)
            .into();
        }
        let rail = column![
            tool(
                "Today",
                "M4 13C1 20 12 23 18 17L21 12H16C18 9 17 4 13 4Q9 4 8 8L3 9L8 11L9 14ZM12 7H12.3",
                Msg::MonthHome,
                false
            ),
            space().height(12),
            tool(
                "Calendar",
                "M3 6H21V21H3ZM3 10H21M8 3V8M16 3V8M8 14H9M14 14H15M8 17H9",
                Msg::Go(Page::Schedule),
                self.page == Page::Schedule && !self.backlog
            ),
            tool(
                "Favorites",
                "M12 21L3 12C-2 5 7 0 12 7C17 0 26 5 21 12Z",
                Msg::Go(Page::Library),
                self.page == Page::Library
            ),
            tool(
                "Add a show",
                "M12 3V21M3 12H21",
                Msg::Go(Page::Discover),
                self.page == Page::Discover
            ),
            space().height(Fill),
            tool(
                "Unwatched episodes",
                "M20 12V21H3V4H15M8 11L12 15L22 4",
                Msg::Backlog,
                self.backlog
            ),
            tool(
                "Settings",
                "M4 6H20M4 12H20M4 18H20M8 4V8M16 10V14M10 16V20",
                Msg::Go(Page::Settings),
                self.page == Page::Settings
            ),
            tool(
                "TVmaze · CC BY-SA",
                "M12 11V17M12 7V7.2M12 2A10 10 0 1 0 12.01 2",
                Msg::Credit,
                false
            ),
        ]
        .padding([12, 9])
        .height(Fill)
        .spacing(7);
        let main = match self.page {
            Page::Library | Page::Discover => self.gallery(),
            _ if self.backlog => self.backlog_view(),
            _ => self.calendar(),
        };
        let mut content = column![].height(Fill).width(Fill);
        if let Some(error) = &self.error {
            content = content.push(
                container(
                    row![
                        text(error).width(Fill).size(14),
                        ghost("Dismiss", Msg::Dismiss)
                    ]
                    .align_y(Center),
                )
                .padding([3, 10])
                .style(|_| bg(color!(0x803a36))),
            );
        }
        let mut split = row![content.push(main)].height(Fill);
        if self.has_drawer() {
            split = split.push(
                container(self.drawer())
                    .width(355)
                    .height(Fill)
                    .padding(16)
                    .style(|_| bg(SURFACE)),
            );
        }
        let foreground = row![
            container(rail).style(|_| bg(Color::from_rgba8(10, 12, 15, 0.78))),
            split
        ];
        let art = self
            .selection
            .and_then(|id| self.cached("backdrop", id))
            .or_else(|| {
                self.library
                    .shows
                    .iter()
                    .find_map(|show| self.cached("backdrop", show.id))
            });
        let backdrop: Ui = match art.filter(|_| !self.library.hide_art) {
            Some(path) => image(path)
                .content_fit(ContentFit::Cover)
                .width(Fill)
                .height(Fill)
                .opacity(0.36)
                .into(),
            None => svg(svg::Handle::from_memory(
                include_bytes!("../assets/dusk.svg").as_slice(),
            ))
            .content_fit(ContentFit::Cover)
            .width(Fill)
            .height(Fill)
            .opacity(0.68)
            .into(),
        };
        stack![backdrop, foreground]
            .width(Fill)
            .height(Fill)
            .clip(true)
            .into()
    }
    fn cached(&self, kind: &str, id: u64) -> Option<std::path::PathBuf> {
        let path = self.store.as_ref()?.dir.join(format!("{kind}-{id}.jpg"));
        path.is_file().then_some(path)
    }
    fn has_drawer(&self) -> bool {
        self.day.is_some()
            || self.selection.is_some()
            || self.page == Page::Settings
            || self.month_picker.is_some()
    }
    fn calendar(&self) -> Ui<'_> {
        let origin = airlume_core::calendar_origin(self.start, self.library.monday_first);
        let header = row![
            action("‹", Some(Msg::Month(-1)), CONTROL, WHITE),
            space().width(Fill),
            tooltip(
                button(
                    row![
                        title(&self.start.format("%B %Y").to_string()),
                        text("⌄").size(16)
                    ]
                    .align_y(Center)
                    .spacing(9)
                )
                .on_press(Msg::ChooseMonth)
                .style(|_, s| paint(CLEAR, WHITE, s)),
                text("Jump to month"),
                tooltip::Position::Bottom
            ),
            space().width(Fill),
            action("›", Some(Msg::Month(1)), CONTROL, WHITE)
        ]
        .align_y(Center);
        let mut labels = row![];
        for i in 0..7 {
            let label = (origin + Days::new(i))
                .format("%a")
                .to_string()
                .to_uppercase();
            labels = labels.push(
                container(text(label).font(BOLD).size(12).color(color!(0xd5d9e0)))
                    .center_x(Fill)
                    .padding([10, 0]),
            );
        }
        let mut month = column![header, labels].width(Fill).height(Fill).spacing(2);
        let days = self.library.days::<42, _>(origin, &Local);
        let total: usize = days
            .iter()
            .enumerate()
            .filter(|(i, _)| (origin + Days::new(*i as u64)).month() == self.start.month())
            .map(|(_, episodes)| episodes.len())
            .sum();
        let slots = event_slots(self.window.height, self.error.is_some());
        for w in 0..6 {
            let first = origin + Days::new(w * 7);
            let mut line = row![].height(Fill).spacing(2);
            for (i, entries) in days[w as usize * 7..w as usize * 7 + 7].iter().enumerate() {
                let date = first + Days::new(i as u64);
                let today = date == self.today;
                let selected = self.day == Some(date);
                let dim = date.month() != self.start.month();
                let tint = if today {
                    GOLD
                } else {
                    Color::from_rgba8(255, 255, 255, if dim { 0.39 } else { 0.84 })
                };
                let alpha = if selected {
                    0.56
                } else if dim {
                    0.32
                } else {
                    0.17
                };
                let number = container(
                    text(date.day().to_string())
                        .size(if today { 20 } else { 16 })
                        .font(BOLD)
                        .color(tint),
                )
                .align_right(Fill)
                .align_bottom(Fill);
                let surface = button(number)
                    .padding([5, 9])
                    .width(Fill)
                    .height(Fill)
                    .on_press(Msg::Pick(date))
                    .style(move |_, s| {
                        let fill = if s == button::Status::Hovered {
                            0.54
                        } else {
                            alpha
                        };
                        button::Style {
                            border: iced::Border {
                                width: if today || selected { 1.5 } else { 0.5 },
                                radius: 5.into(),
                                color: if selected {
                                    WHITE
                                } else if today {
                                    GOLD
                                } else {
                                    Color::from_rgba8(255, 255, 255, 0.2)
                                },
                            },
                            ..Default::default()
                        }
                        .with_background(Color::from_rgba8(0, 0, 0, fill))
                    });
                let mut cell = stack![surface].width(Fill).height(Fill).clip(true);
                if !entries.is_empty() {
                    let mut events = column![].spacing(2).padding(3);
                    let narrow = self.window.width < 985. && self.has_drawer();
                    let visible = if narrow {
                        0
                    } else if entries.len() > slots {
                        slots - 1
                    } else {
                        slots
                    };
                    for (show, ep) in entries.iter().take(visible) {
                        let tint = if ep.marks.downloaded {
                            GREEN
                        } else {
                            Color::from_rgba8(0, 0, 0, 0.65)
                        };
                        let fg = if ep.marks.watched_at.is_some() {
                            MUTED
                        } else {
                            WHITE
                        };
                        let label = text(short_title(
                            &show.name,
                            self.window.width,
                            self.has_drawer(),
                        ))
                        .size(12)
                        .wrapping(text::Wrapping::None)
                        .width(Fill);
                        let info = format!(
                            "{}  {}  ·  {}",
                            show.name,
                            ep.code(),
                            ep.airs.unwrap().with_timezone(&Local).format("%H:%M")
                        );
                        let chip = button(label)
                            .padding([2, 5])
                            .clip(true)
                            .width(Fill)
                            .on_press(Msg::Pick(date))
                            .style(move |_, s| paint(tint, fg, s));
                        events = events.push(row![
                            tooltip(
                                chip,
                                container(text(info).size(13))
                                    .padding(6)
                                    .style(|_| bg(RAIL)),
                                tooltip::Position::Top
                            ),
                            action(
                                if ep.marks.watched_at.is_some() {
                                    "✓"
                                } else {
                                    "○"
                                },
                                Some(Msg::Toggle(show.id, ep.id, Toggle::Watched)),
                                tint,
                                fg
                            )
                            .padding([0, 3])
                        ]);
                    }
                    if entries.len() > visible {
                        let count = entries.len() - visible;
                        let caption = if narrow {
                            format!("• {count}")
                        } else if visible == 0 {
                            format!("{count} episodes")
                        } else {
                            format!("+{count} more")
                        };
                        events = events.push(
                            button(text(caption).size(12).wrapping(text::Wrapping::None))
                                .padding([2, 4])
                                .clip(true)
                                .width(Fill)
                                .on_press(Msg::Pick(date))
                                .style(|_, s| paint(Color::from_rgba8(13, 18, 27, 0.75), WHITE, s)),
                        );
                    }
                    cell = cell.push(events);
                }
                line = line.push(cell);
            }
            month = month.push(line);
        }
        let footer = if self.library.shows.is_empty() {
            action(
                "+  Add your first show",
                Some(Msg::Go(Page::Discover)),
                GOLD,
                RAIL,
            )
        } else {
            action("Today", Some(Msg::Month(0)), CONTROL, WHITE)
        };
        month
            .push(
                row![
                    footer,
                    space().width(12),
                    note(match total {
                        0 => "No episodes this month".into(),
                        1 => "1 episode".into(),
                        n => format!("{n} episodes"),
                    }),
                    space().width(Fill),
                    ghost("TVmaze", Msg::Credit)
                ]
                .align_y(Center)
                .padding(iced::Padding::default().top(9)),
            )
            .padding(iced::Padding {
                top: 12.,
                right: 22.,
                bottom: 12.,
                left: 14.,
            })
            .into()
    }

    fn gallery(&self) -> Ui<'_> {
        let add = self.page == Page::Discover;
        let mut page = column![].spacing(16).width(Fill).height(Fill);
        if add {
            let ready = !self.pending && !self.query.trim().is_empty();
            page = page.push(
                row![
                    text_input("Search for a show…", &self.query)
                        .id("search")
                        .on_input(Msg::Query)
                        .on_submit_maybe(ready.then_some(Msg::Search))
                        .padding(11),
                    action("Search", ready.then_some(Msg::Search), GOLD, RAIL),
                    ghost("Favorites", Msg::Go(Page::Library))
                ]
                .spacing(10)
                .align_y(Center),
            );
            page = page.push(title(if self.query.is_empty() {
                "Airing today in the US"
            } else {
                "Search results"
            }));
        } else {
            page = page.push(
                row![
                    title("Favorites"),
                    space().width(Fill),
                    ghost("+  Add a show", Msg::Go(Page::Discover))
                ]
                .align_y(Center),
            );
        }
        if !add && !self.library.shows.is_empty() {
            page = page.push(
                text_input("Filter favorites…", &self.filter)
                    .id("filter")
                    .padding(10)
                    .on_input(Msg::Filter),
            );
        }
        let mut tiles = row![].spacing(14);
        if self.pending {
            page = page.push(note("Loading from TVmaze…"));
        }
        if add {
            if self.results.is_none() && !self.pending {
                if self.error.is_some() && self.query.is_empty() {
                    page = page.push(ghost("Retry", Msg::Go(Page::Discover)));
                } else if !self.query.is_empty() && self.error.is_none() {
                    page = page.push(note("Press Enter to search TVmaze."));
                }
            }
            if let Some(hits) = &self.results {
                if hits.is_empty() {
                    page = page.push(note("No shows found. Try another title."));
                }
                for hit in hits {
                    let saved = self.library.show(hit.id).is_some();
                    let msg = if saved {
                        Some(Msg::Select(hit.id))
                    } else {
                        (!self.pending).then(|| Msg::Load(hit.id, hit.name.clone()))
                    };
                    let caption = if saved {
                        "In favorites".into()
                    } else {
                        format!(
                            "+  Add   ·   {}",
                            hit.description().split("  ·  ").next().unwrap_or_default()
                        )
                    };
                    tiles = tiles.push(self.tile(hit.id, &hit.name, caption, msg));
                }
            }
        } else {
            if self.library.shows.is_empty() {
                page = page.push(note("Add a show to start your calendar."));
            }
            let query = self.filter.trim().to_lowercase();
            let matches: Vec<_> = self
                .library
                .shows
                .iter()
                .filter(|s| s.name.to_lowercase().contains(&query))
                .collect();
            if matches.is_empty() && !query.is_empty() {
                page = page.push(note("No favorites match this filter."));
            }
            for show in matches {
                let watched = show
                    .episodes
                    .iter()
                    .filter(|e| e.marks.watched_at.is_some())
                    .count();
                tiles = tiles.push(self.tile(
                    show.id,
                    &show.name,
                    format!("{watched} / {} watched", show.episodes.len()),
                    Some(Msg::Select(show.id)),
                ));
            }
        }
        page = page
            .push(
                scrollable(
                    container(tiles.wrap())
                        .width(Fill)
                        .padding(iced::Padding::default().right(16)),
                )
                .width(Fill)
                .id("gallery")
                .height(Fill),
            )
            .push(note("TV data by TVmaze   ·   CC BY-SA"));
        container(page).padding(24).style(|_| bg(SURFACE)).into()
    }
    fn tile<'a>(&self, id: u64, name: &'a str, caption: String, msg: Option<Msg>) -> Ui<'a> {
        let handle = self
            .posters
            .get(&id)
            .cloned()
            .or_else(|| self.cached("poster", id).map(image::Handle::from_path));
        let cover: Ui = match handle {
            Some(handle) => image(handle)
                .border_radius(9)
                .content_fit(ContentFit::Cover)
                .width(137)
                .height(192)
                .into(),
            None => container(text(truncate(name, 46)).font(DISPLAY).size(18).center())
                .width(137)
                .height(192)
                .align_x(Center)
                .align_y(Center)
                .padding(8)
                .style(|_| bg(CONTROL).border(iced::border::rounded(9)))
                .into(),
        };
        let label = container(
            text(truncate(name, 16))
                .size(13)
                .font(BOLD)
                .wrapping(text::Wrapping::None),
        )
        .width(137)
        .height(18)
        .clip(true);
        button(column![cover, label, text(caption).size(12)].spacing(4))
            .width(145)
            .padding(4)
            .on_press_maybe(msg)
            .style(|_, s| paint(CLEAR, WHITE, s))
            .into()
    }
    fn details<'a>(&self, show: &'a Show, ep: &'a Episode) -> Ui<'a> {
        let air = ep
            .airs
            .map(|d| {
                d.with_timezone(&Local)
                    .format("%b %-d, %Y  %H:%M")
                    .to_string()
            })
            .unwrap_or_else(|| "Time unknown".to_string());
        let toggle = |label: &str, active, kind| {
            action(
                label,
                Some(Msg::Toggle(show.id, ep.id, kind)),
                if active { GREEN } else { CONTROL },
                WHITE,
            )
            .padding([7, 10])
        };
        let mut item = column![].spacing(7);
        if self.selection.is_none() {
            item = item.push(ghost(&show.name, Msg::Select(show.id)).padding(0));
        }
        item.push(text(&ep.title).size(16).font(BOLD))
            .push(note(format!("{}   ·   {air}", ep.code())))
            .push(
                row![
                    toggle(
                        if ep.marks.downloaded {
                            "✓ Downloaded"
                        } else {
                            "Downloaded"
                        },
                        ep.marks.downloaded,
                        Toggle::Downloaded
                    ),
                    toggle(
                        if ep.marks.watched_at.is_some() {
                            "✓ Watched"
                        } else {
                            "Watched"
                        },
                        ep.marks.watched_at.is_some(),
                        Toggle::Watched
                    )
                ]
                .spacing(7),
            )
            .into()
    }
    fn drawer(&self) -> Ui<'_> {
        let selected = self.selection.and_then(|id| self.library.show(id));
        let heading = if self.month_picker.is_some() {
            "Jump to month".into()
        } else if let Some(show) = selected {
            show.name.clone()
        } else if let Some(date) = self.day {
            date.format("%a, %b %-d").to_string()
        } else {
            "Settings".into()
        };
        let mut content = column![
            row![
                container(title(&truncate(&heading, 38))).width(Fill),
                ghost("Close", Msg::ClosePanel)
            ]
            .align_y(Center)
        ]
        .spacing(16);
        let mut list = column![].spacing(22);
        if let Some(year) = self.month_picker {
            list = list.push(
                row![
                    ghost("‹", Msg::BrowseYear(-1)),
                    container(title(&year.to_string())).center_x(Fill),
                    ghost("›", Msg::BrowseYear(1))
                ]
                .align_y(Center),
            );
            for n in 0..4 {
                let mut months = row![].spacing(7);
                for m in 1..=3 {
                    let month = n * 3 + m;
                    let date = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
                    let (c, f) = if date == self.start {
                        (GOLD, RAIL)
                    } else {
                        (CONTROL, WHITE)
                    };
                    months = months.push(
                        action(&date.format("%b").to_string(), Some(Msg::Jump(month)), c, f)
                            .width(Fill),
                    );
                }
                list = list.push(months);
            }
            list = list.push(ghost("Return to today", Msg::MonthHome));
        } else if self.page == Page::Settings {
            list=list.push(toggler(self.library.monday_first).label("Start weeks on Monday").on_toggle(Msg::Monday))
                .push(toggler(!self.library.hide_art).label("Use show artwork").on_toggle(Msg::ArtworkEnabled))
                .push(toggler(self.library.specials).label("Show specials").on_toggle(Msg::Specials))
                .push(toggler(self.library.paired).label("Link watched and downloaded").on_toggle(Msg::Pair))
                .push(note("Watching marks an episode downloaded. Clearing its download clears its watched status."))
                .push(note("Dates use your device’s time zone. Use the arrow keys to change months and Escape to go back."))
                .push(ghost("TVmaze  ·  CC BY-SA",Msg::Credit));
        } else if let Some(show) = selected {
            if self.confirming {
                content = content
                    .push(text("Remove this show and its history?"))
                    .push(row![
                        ghost("Cancel", Msg::Confirm(false)),
                        button("Remove")
                            .style(button::danger)
                            .on_press(Msg::Remove(show.id))
                    ]);
            } else {
                content = content.push(
                    row![
                        action(
                            if self.pending {
                                "Updating…"
                            } else {
                                "Refresh"
                            },
                            (!self.pending).then(|| Msg::Load(show.id, show.name.clone())),
                            CONTROL,
                            WHITE
                        ),
                        ghost("Remove", Msg::Confirm(true))
                    ]
                    .spacing(8),
                );
            }
            let seasons: std::collections::BTreeSet<_> =
                show.episodes.iter().map(|e| e.season).collect();
            let mut choices = vec![SeasonChoice(None)];
            choices.extend(seasons.into_iter().rev().map(|s| SeasonChoice(Some(s))));
            content = content.push(
                row![
                    pick_list(choices, Some(SeasonChoice(self.season)), |s| Msg::Season(
                        s.0
                    )),
                    checkbox(self.unwatched)
                        .label("Unwatched")
                        .on_toggle(Msg::Unwatched)
                ]
                .spacing(12)
                .align_y(Center),
            );
            let visible: Vec<_> = show
                .episodes
                .iter()
                .rev()
                .filter(|ep| {
                    self.season.is_none_or(|s| s == ep.season)
                        && (!self.unwatched || ep.marks.watched_at.is_none())
                })
                .collect();
            if visible.is_empty() {
                list = list.push(note(if show.episodes.is_empty() {
                    "No episodes listed yet."
                } else {
                    "No matching episodes."
                }));
            }
            for ep in visible.iter().take(self.limit) {
                list = list.push(self.details(show, ep));
            }
            if visible.len() > self.limit {
                list = list.push(ghost("Show earlier episodes", Msg::More));
            }
        } else if let Some(date) = self.day {
            let days = self.library.days::<1, _>(date, &Local);
            if days[0].iter().any(|(_, ep)| {
                ep.airs.is_some_and(|t| t <= Utc::now()) && ep.marks.watched_at.is_none()
            }) {
                list = list.push(action(
                    "Mark aired episodes watched",
                    Some(Msg::MarkDay(date)),
                    CONTROL,
                    WHITE,
                ));
            }
            if days[0].is_empty() {
                list = list
                    .push(note("No episodes scheduled."))
                    .push(ghost("+  Add a show", Msg::Go(Page::Discover)));
            }
            for (show, ep) in &days[0] {
                list = list.push(self.details(show, ep));
            }
        }
        content
            .push(
                scrollable(list.width(Fill).padding(iced::Padding::default().right(16)))
                    .width(Fill)
                    .id("episodes")
                    .height(Fill),
            )
            .height(Fill)
            .into()
    }
    fn backlog_view(&self) -> Ui<'_> {
        let mut list = column![].spacing(20);
        let mut count = 0;
        for day in self.library.days::<31, _>(self.start, &Local) {
            for (show, ep) in day {
                if ep.airs.is_some_and(|t| {
                    t <= Utc::now() && t.with_timezone(&Local).month() == self.start.month()
                }) && ep.marks.watched_at.is_none()
                {
                    list = list.push(self.details(show, ep));
                    count += 1;
                }
            }
        }
        if count == 0 {
            list = list.push(note("No unwatched episodes this month."));
        }
        container(
            column![
                title(&self.start.format("Unwatched  ·  %B %Y").to_string()),
                scrollable(list).height(Fill)
            ]
            .spacing(16),
        )
        .width(Fill)
        .padding(24)
        .style(|_| bg(RAIL))
        .into()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SeasonChoice(Option<u32>);
impl std::fmt::Display for SeasonChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(0) => write!(f, "Specials"),
            Some(n) => write!(f, "Season {n}"),
            None => write!(f, "All seasons"),
        }
    }
}
fn truncate(label: &str, max: usize) -> String {
    if label.chars().count() <= max {
        return label.to_owned();
    }
    format!(
        "{}…",
        label
            .chars()
            .take(max.saturating_sub(1))
            .collect::<String>()
    )
}
fn short_title(name: &str, width: f32, drawer: bool) -> String {
    let grid = width - 112. - if drawer { 355. } else { 0. };
    truncate(name, ((grid / 7. - 37.) / 6.8).max(2.) as usize)
}
fn event_slots(height: f32, error: bool) -> usize {
    let cell = (height - 159. - if error { 70. } else { 0. }) / 6.;
    ((cell - 32.) / 22.).clamp(1., 10.) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dense_calendar_keeps_access_to_overflow_at_minimum_size() {
        assert_eq!(event_slots(590., true), 1);
        assert!(event_slots(740., false) >= 2);
        assert!(event_slots(1100., false) > event_slots(740., false));
        assert!(short_title("An extremely long series name", 820., true).ends_with('…'));
        assert_eq!(truncate("きょうは晴れ", 4), "きょう…");
    }
}
