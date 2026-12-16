mod connections;
mod gallery;
mod schedule;
use super::*;
use crate::integrations::{Event as Service, msg};
use airlume_core::Episode;
use chrono::Days;
use iced::{
    Alignment::Center,
    Color, ContentFit, Element, Fill, Font, Theme, color, font,
    widget::{column, *},
};
type Ui<'a> = Element<'a, Msg>;
pub const GEIST: &[u8] = include_bytes!("../assets/Geist-Regular.ttf");
pub const GEIST_BOLD: &[u8] = include_bytes!("../assets/Geist-Bold.ttf");
pub const GEIST_SEMIBOLD: &[u8] = include_bytes!("../assets/Geist-SemiBold.ttf");
pub const MONO_FONT: &[u8] = include_bytes!("../assets/GeistMono-Regular.ttf");
pub const BODY: Font = Font::with_name("Geist");
const MONO: Font = Font::with_name("Geist Mono");
const DISPLAY: Font = Font {
    weight: font::Weight::Bold,
    ..BODY
};
const SEMIBOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..BODY
};
const INK: Color = color!(0x1a1817);
const MUTED: Color = color!(0x6b655f);
const ACCENT: Color = color!(0xbc4a29);
const FIRE: Color = color!(0xc74319);
const PAPER: Color = color!(0xf4f2ee);
const CARD: Color = Color::WHITE;
const CONTROL: Color = color!(0xeae7e2);
const LAGOON: Color = color!(0x246a5a);
const CLEAR: Color = Color::TRANSPARENT;
pub fn theme(_: &App) -> Theme {
    Theme::custom(
        "Afterglow",
        iced::theme::Palette {
            background: PAPER,
            text: INK,
            primary: INK,
            success: LAGOON,
            danger: FIRE,
            warning: ACCENT,
        },
    )
}
fn menu_style() -> pick_list::Style {
    pick_list::Style {
        background: CONTROL.into(),
        border: iced::border::rounded(14),
        text_color: INK,
        placeholder_color: MUTED,
        handle_color: MUTED,
    }
}
fn scroll_area<'a>(body: impl Into<Ui<'a>>) -> Scrollable<'a, Msg> {
    scrollable(body)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new().width(9).scroller_width(5),
        ))
        .style(|theme, state| {
            let opacity = if matches!(state, scrollable::Status::Active { .. }) {
                0.18
            } else {
                0.50
            };
            let mut style = scrollable::default(theme, state);
            style.vertical_rail.background = None;
            style.vertical_rail.scroller.background = INK.scale_alpha(opacity).into();
            style.vertical_rail.scroller.border = iced::border::rounded(5);
            style
        })
}
fn bg(c: Color) -> container::Style {
    container::Style::default().background(c)
}
fn paint(base: Color, fg: Color, s: button::Status) -> button::Style {
    let (base, fg) = match s {
        button::Status::Pressed => (INK, CARD),
        button::Status::Hovered if base == FIRE || base == LAGOON || base == ACCENT => (INK, CARD),
        button::Status::Hovered if base == CONTROL => (color!(0xddd9d2), INK),
        button::Status::Hovered => (CONTROL, INK),
        button::Status::Disabled => (CONTROL, MUTED),
        _ if base == FIRE || base == LAGOON || base == ACCENT => (base, CARD),
        _ => (base, fg),
    };
    button::Style {
        text_color: fg,
        border: iced::border::rounded(99),
        ..Default::default()
    }
    .with_background(base)
}
fn action<'a>(label: &str, msg: Option<Msg>, base: Color, fg: Color) -> Button<'a, Msg> {
    button(
        text(label.to_owned())
            .font(SEMIBOLD)
            .size(14)
            .align_x(Center),
    )
    .padding([10, 15])
    .on_press_maybe(msg)
    .style(move |_, s| paint(base, fg, s))
}
fn ghost<'a>(label: &str, msg: Msg) -> Button<'a, Msg> {
    action(label, Some(msg), CLEAR, INK)
}
fn title<'a>(value: &str) -> Text<'a> {
    text(value.to_owned()).font(DISPLAY).size(32)
}
fn note<'a>(value: impl Into<String>) -> Text<'a> {
    text(value.into()).size(14).color(MUTED)
}
fn meta<'a>(value: impl Into<String>) -> Text<'a> {
    text(value.into()).size(12).color(MUTED).font(MONO)
}
fn icon<'a>(path: &str, hue: &str) -> Ui<'a> {
    let markup = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="{hue}" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="{path}"/></svg>"#
    );
    svg(svg::Handle::from_memory(markup.into_bytes()))
        .width(18)
        .height(18)
        .into()
}
fn tool<'a>(label: &'static str, path: &str, msg: Msg, active: bool) -> Ui<'a> {
    let hit = button(container(icon(path, "#1a1817")).center(40))
        .padding(0)
        .on_press(msg)
        .style(move |_, s| {
            paint(
                if active { CONTROL } else { CARD },
                INK,
                if s == button::Status::Pressed {
                    button::Status::Hovered
                } else {
                    s
                },
            )
        });
    tooltip(
        hit,
        container(text(label).size(13))
            .padding(8)
            .style(|_| bg(CARD).border(iced::border::rounded(10))),
        tooltip::Position::Bottom,
    )
    .gap(6)
    .into()
}
const DL: &str = "M12 3V15M7 10L12 15L17 10M4 16V20H20V16";
impl App {
    fn toolbar(&self) -> Ui<'_> {
        let small = self.window.width < 980.;
        let mut brand = row![
            svg(svg::Handle::from_memory(
                include_bytes!("../assets/mark.svg").as_slice()
            ))
            .width(31)
            .height(31)
        ]
        .spacing(8)
        .align_y(Center);
        if !small {
            brand = brand.push(text("Airlume").size(25).font(DISPLAY))
        }
        let logo = button(brand)
            .padding(0)
            .on_press(Msg::MonthHome)
            .style(|_, _| paint(CLEAR, INK, button::Status::Active));
        let nav = |label: &'static str, path: &str, active, go| {
            let mut inside = row![].align_y(Center).spacing(7);
            if !small {
                inside = inside.push(icon(path, if active { "#1a1817" } else { "#6b655f" }))
            }
            button(inside.push(text(label).font(SEMIBOLD).size(14)))
                .on_press(go)
                .padding([10, if small { 11 } else { 15 }])
                .style(move |_, s| {
                    paint(
                        if active { CONTROL } else { CLEAR },
                        if active { INK } else { MUTED },
                        s,
                    )
                })
        };
        let tabs = row![
            nav(
                "Calendar",
                "M3 6Q3 4 5 4H19Q21 4 21 6V19Q21 21 19 21H5Q3 21 3 19ZM3 10H21M8 2V6M16 2V6M8 14H8.2M12 14H12.2M16 14H16.2M8 17H8.2M12 17H12.2",
                self.page == Page::Schedule && !self.backlog,
                Msg::Go(Page::Schedule)
            ),
            nav(
                "Library",
                "M4 3V21M9 3V21M14 7V21M16 3L21 20",
                self.page == Page::Library,
                Msg::Go(Page::Library)
            ),
            nav(
                "Unwatched",
                "M22 12A10 10 0 1 1 12 2A10 10 0 0 1 22 12M8 12L11 15L16 9",
                self.backlog,
                Msg::Backlog
            ),
            nav(
                "Downloads",
                DL,
                self.page == Page::Transfers,
                Msg::Go(Page::Transfers)
            )
        ];
        let tools = row![
            tool(
                "Discover",
                "M18 10A8 8 0 1 0 2 10A8 8 0 0 0 18 10M16 16L22 22",
                Msg::Go(Page::Discover),
                self.page == Page::Discover
            ),
            tool(
                "Sync & backups",
                "M4 10A8 8 0 0 1 18 6L20 9M20 4V9H15M20 14A8 8 0 0 1 6 18L4 15M4 20V15H9",
                Msg::Go(Page::Connections),
                self.page == Page::Connections
            ),
            tool(
                "Settings",
                "M3 6H21M3 12H21M3 18H21M8 4V8M16 10V14M10 16V20",
                Msg::Go(Page::Settings),
                self.page == Page::Settings
            )
        ]
        .spacing(8);
        row![
            container(logo).width(Fill),
            container(tabs)
                .padding(4)
                .style(|_| bg(CARD).border(iced::border::rounded(30))),
            container(tools).align_right(Fill)
        ]
        .padding([0, if small { 20 } else { 32 }])
        .height(72)
        .align_y(Center)
        .into()
    }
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
        let main = match self.page {
            Page::Library | Page::Discover => self.gallery(),
            Page::Connections => self.connections(),
            Page::Transfers => self.transfers(),
            _ if self.backlog => self.backlog_view(),
            _ => self.calendar(),
        };
        let mut content = column![self.toolbar()].height(Fill).width(Fill);
        if let Some(error) = &self.error {
            content = content.push(
                container(
                    row![
                        text(error).width(Fill).size(14),
                        ghost("Dismiss", Msg::Dismiss)
                    ]
                    .align_y(Center),
                )
                .padding([3, 20])
                .style(|_| bg(color!(0xfbeae2))),
            )
        }
        let mut split = row![main].height(Fill).width(Fill);
        if self.has_drawer() {
            split = split.push(
                container(
                    container(self.drawer())
                        .height(Fill)
                        .width(Fill)
                        .padding(18)
                        .style(|_| bg(CARD).border(iced::border::rounded(28))),
                )
                .width(360)
                .height(Fill)
                .padding(iced::Padding {
                    top: 12.,
                    right: 16.,
                    bottom: 16.,
                    left: 0.,
                }),
            )
        }
        content.push(split).into()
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
                if active { LAGOON } else { CONTROL },
                INK,
            )
            .padding([7, 10])
        };
        let mut item = column![].spacing(7);
        if self.selection != Some(show.id) {
            item = item.push(ghost(&show.name, Msg::Select(show.id)).padding(0));
        }
        item.push(
            row![
                text(&ep.title).size(16).font(SEMIBOLD).width(Fill),
                tooltip(
                    button(icon("M12 3V15M7 10L12 15L17 10M4 16V20H20V16", "#1a1817"))
                        .on_press(msg(Service::Link(show.id, ep.id)))
                        .padding(3)
                        .style(|_, s| paint(CLEAR, INK, s)),
                    text("Link a transfer"),
                    tooltip::Position::Left
                )
            ]
            .align_y(Center)
            .spacing(8),
        )
        .push(meta(format!("{}   ·   {air}", ep.code())))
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
                container(title(&truncate(&heading, 38)).size(23)).width(Fill),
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
                        (ACCENT, PAPER)
                    } else {
                        (CONTROL, INK)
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
            list=list.push(action("Sync & backups",Some(Msg::Go(Page::Connections)),CONTROL,INK).width(Fill))
                .push(action("Downloads",Some(Msg::Go(Page::Transfers)),CONTROL,INK).width(Fill))
                .push(toggler(self.library.monday_first).label("Start weeks on Monday").on_toggle(Msg::Monday))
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
                            INK
                        ),
                        ghost("Remove", Msg::Confirm(true))
                    ]
                    .spacing(8),
                );
            }
            content = content.push(
                toggler(!self.library.hidden.contains(&show.id))
                    .label("Show on calendar")
                    .on_toggle(move |v| msg(Service::Visible(show.id, v))),
            );
            if self.services.connected && self.services.source.validate().is_ok() {
                content = content.push(
                    toggler(self.services.automatic.contains(&show.id))
                        .label("Auto-download this session")
                        .on_toggle(move |v| msg(Service::Allow(show.id, v))),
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
                    ))
                    .text_size(14)
                    .padding([9, 12])
                    .style(|_, _| menu_style()),
                    checkbox(self.unwatched)
                        .text_size(14)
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
                    INK,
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
                scroll_area(list.width(Fill).padding(iced::Padding::default().right(16)))
                    .width(Fill)
                    .id("episodes")
                    .height(Fill),
            )
            .height(Fill)
            .into()
    }
    fn backlog_view(&self) -> Ui<'_> {
        let mut list = column![].spacing(16);
        let mut count = 0;
        let now = Utc::now();
        for day in self.library.days::<31, _>(self.start, &Local) {
            let mut items = column![].spacing(14);
            let mut heading = None;
            for (show, ep) in day {
                if let Some(t) = ep
                    .airs
                    .filter(|t| *t <= now && t.with_timezone(&Local).month() == self.start.month())
                    && ep.marks.watched_at.is_none()
                {
                    if heading.is_none() {
                        heading = Some(t.with_timezone(&Local).date_naive())
                    } else {
                        items = items
                            .push(container(space().height(1).width(Fill)).style(|_| bg(CONTROL)));
                    }
                    items = items.push(self.details(show, ep));
                    count += 1;
                }
            }
            if let Some(date) = heading {
                let heading = row![
                    text(date.format("%A, %b %-d").to_string())
                        .font(SEMIBOLD)
                        .size(17),
                    space().width(Fill),
                    action("Mark day watched", Some(Msg::MarkDay(date)), CONTROL, INK)
                ]
                .align_y(Center);
                list = list.push(
                    container(column![heading, items].spacing(14))
                        .width(Fill)
                        .padding(22)
                        .style(|_| bg(CARD).border(iced::border::rounded(28))),
                );
            }
        }
        if count == 0 {
            list = list.push(
                container(note("No unwatched episodes this month."))
                    .width(Fill)
                    .padding(24)
                    .style(|_| bg(CARD).border(iced::border::rounded(28))),
            );
        }
        let header = row![
            title("Unwatched").size(if self.selection.is_some() { 24 } else { 32 }),
            space().width(Fill),
            meta(self.start.format("%B %Y").to_string())
        ]
        .align_y(Center);
        container(
            column![header, scroll_area(list.width(Fill)).height(Fill)]
                .spacing(20)
                .max_width(752),
        )
        .center_x(Fill)
        .padding([20, 24])
        .height(Fill)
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
