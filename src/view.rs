pub fn native() -> bool {
    #[cfg(target_os = "macos")]
    {
        crate::native_glass::ready()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}
mod welcome;
pub(crate) use welcome::{Intro, Welcome};
mod connections;
mod downloads;
mod finder;
mod gallery;
mod glass;
mod inspector;
mod toolbar;
mod typography;
use typography::{measure, single_line};
mod schedule;
mod settings;
use super::*;
use crate::integrations::{Event as Service, msg};
use chrono::Days;
use iced::{
    Alignment::Center,
    Color, ContentFit, Element, Fill, Font, Theme, font,
    widget::{column, *},
};
pub use settings::Section;
use tv_time_core::Episode;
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
use crate::appearance::Colors;
use crate::locale::{Choice, Language};
#[derive(Clone, Copy)]
enum Surface {
    Plain,
    Card,
    Soft,
    Fire,
}
use Surface::{Card as CARD, Fire as FIRE, Plain as CLEAR, Soft as CONTROL};
pub fn theme(app: &App) -> Theme {
    app.colors().theme()
}
fn menu_style(theme: &Theme) -> pick_list::Style {
    let p = Colors::of(theme);
    pick_list::Style {
        background: p.control.into(),
        border: iced::border::rounded(14),
        text_color: p.ink,
        placeholder_color: p.muted,
        handle_color: p.muted,
    }
}
fn scroll_area<'a>(body: impl Into<Ui<'a>>) -> Scrollable<'a, Msg> {
    scrollable(body)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new().width(9).scroller_width(5),
        ))
        .style(|theme, state| {
            let opacity = if matches!(state, scrollable::Status::Active { .. }) {
                0.22
            } else {
                0.55
            };
            let mut style = scrollable::default(theme, state);
            style.vertical_rail.background = None;
            style.vertical_rail.scroller.background =
                Colors::of(theme).ink.scale_alpha(opacity).into();
            style.vertical_rail.scroller.border = iced::border::rounded(5);
            style
        })
}
// Placeholders are deliberately static. They cost no redraw cycle while a
// provider is slow and remain comfortable with Reduce Motion enabled.
pub(crate) fn skeleton<'a>(
    width: impl Into<iced::Length>,
    height: impl Into<iced::Length>,
    radius: f32,
) -> Ui<'a> {
    container(space().width(width).height(height))
        .style(move |t| {
            let p = Colors::of(t);
            let fill = iced::gradient::Linear::new(iced::Radians(std::f32::consts::FRAC_PI_2))
                .add_stop(0., p.ink.scale_alpha(0.08))
                .add_stop(0.55, p.ink.scale_alpha(0.14))
                .add_stop(1., p.ink.scale_alpha(0.08));
            container::Style::default()
                .background(fill)
                .border(iced::border::rounded(radius))
        })
        .into()
}
fn bg(c: Color) -> container::Style {
    container::Style::default().background(c)
}
fn paint(theme: &Theme, base: Surface, state: button::Status) -> button::Style {
    let p = Colors::of(theme);
    let (base, fg) = match (state, base) {
        (button::Status::Disabled, _) => (p.control, p.muted),
        (button::Status::Pressed, _) | (button::Status::Hovered, FIRE) => (p.ink, p.paper),
        (button::Status::Hovered, _) => (p.ink.scale_alpha(0.12), p.ink),
        (_, FIRE) => (p.ink, p.paper),
        (_, CARD) => (p.card, p.ink),
        (_, CONTROL) => (p.control, p.ink),
        (_, CLEAR) => (Color::TRANSPARENT, p.ink),
    };
    button::Style {
        text_color: fg,
        border: iced::border::rounded(99),
        ..Default::default()
    }
    .with_background(base)
}
fn action<'a>(label: &str, msg: Option<Msg>, base: Surface) -> Button<'a, Msg> {
    button(
        text(label.to_owned())
            .shaping(text::Shaping::Auto)
            .font(SEMIBOLD)
            .size(14)
            .align_x(Center),
    )
    .padding([10, 15])
    .on_press_maybe(msg)
    .style(move |t, s| paint(t, base, s))
}
fn ghost<'a>(label: &str, msg: Msg) -> Button<'a, Msg> {
    action(label, Some(msg), CLEAR)
}
fn title<'a>(value: &str) -> Text<'a> {
    text(value.to_owned())
        .shaping(text::Shaping::Auto)
        .font(DISPLAY)
        .size(30)
}
fn note<'a>(value: impl Into<String>) -> Text<'a> {
    text(value.into()).size(14).style(|t| text::Style {
        color: Some(Colors::of(t).muted),
    })
}
fn meta<'a>(value: impl Into<String>) -> Text<'a> {
    note(value).size(12).font(MONO)
}
fn icon<'a>(path: &str) -> Svg<'a> {
    let markup = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.8" d="{path}"/></svg>"#
    );
    svg(svg::Handle::from_memory(markup.into_bytes()))
        .width(18)
        .height(18)
        .style(|t, _| svg::Style {
            color: Some(Colors::of(t).ink),
        })
}
const DL: &str = "M12 3V15M7 10L12 15L17 10M4 16V20H20V16";
const INSPECTOR: f32 = 378.;
impl App {
    pub(crate) fn calendar_art(&self) -> Option<std::path::PathBuf> {
        if self.page != Page::Schedule
            || self.backlog
            || self.welcome.active
            || self.library.hide_art
            || self.display.intensity == 0
        {
            return None;
        }
        let id = self.backdrop?;
        if self.library.hidden.contains(&id) || self.library.show(id).is_none() {
            return None;
        }
        self.cached("backdrop", id)
    }

    fn background(&self, scene: Option<std::path::PathBuf>) -> Ui<'_> {
        if let Some(path) = scene {
            // One neutral shade across the entire window. Keep the original
            // image opaque so a light system theme can't bleach its colors.
            let shade = 1. - f32::from(self.display.intensity.min(55)) / 100.;
            let overlay = iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                .add_stop(0., Color::BLACK.scale_alpha((shade + 0.14).min(1.)))
                .add_stop(0.3, Color::BLACK.scale_alpha(shade))
                .add_stop(0.7, Color::BLACK.scale_alpha(shade))
                .add_stop(1., Color::BLACK.scale_alpha((shade + 0.1).min(1.)));
            return stack![
                image(path)
                    .content_fit(ContentFit::Cover)
                    .width(Fill)
                    .height(Fill),
                container(space().width(Fill).height(Fill))
                    .style(move |_| container::Style::default().background(overlay))
            ]
            .width(Fill)
            .height(Fill)
            .into();
        }
        // Only plain pages expose the native material underneath the header.
        let paper = self.colors().paper;
        let inset = if !native() {
            0
        } else if self.window.width < 980. {
            103
        } else {
            116
        };
        column![
            space().height(inset),
            container(space().width(Fill).height(Fill)).style(move |_| bg(paper))
        ]
        .into()
    }

    pub fn view(&self) -> Ui<'_> {
        let lang = self.display.language;
        if self.store.is_none() {
            return container(
                column![
                    title(lang.label("Cannot open your library")),
                    text(self.error.as_deref().unwrap_or_default())
                ]
                .spacing(14)
                .max_width(540),
            )
            .center(Fill)
            .into();
        }
        let detail = self
            .selection
            .and_then(|id| self.library.show(id))
            .filter(|_| self.page == Page::Library);
        let scene = self.calendar_art();
        let on_art = scene.is_some();
        let calendar_colors = if on_art {
            Colors {
                muted: iced::color!(0xd6d6d6),
                card: Color::TRANSPARENT,
                line: Color::WHITE.scale_alpha(0.19),
                ..Colors::new(true)
            }
        } else {
            self.colors()
        };
        let main = match self.page {
            Page::Library if detail.is_some() => self.show_page(detail.unwrap()),
            _ if self.welcome.active => self.welcome_view(),
            Page::Media => self.media_view(),
            Page::Downloads => self.downloads_view(),
            Page::Library | Page::Discover => self.gallery(),
            Page::Transfers => self.transfers(),
            _ if self.backlog => self.backlog_view(),
            _ if self.week.is_some() => self.week_board(calendar_colors),
            _ => self.calendar(calendar_colors, on_art),
        };
        let mut content = column![].height(Fill).width(Fill);
        if let Some(error) = &self.error
            && self.settings.is_none()
            && !self.welcome.active
            && !(self.page == Page::Discover && self.results.is_none() && !self.charts.visible)
        {
            content = content.push(
                container(
                    row![
                        text(error).width(Fill).size(14),
                        ghost(lang.label("Dismiss"), Msg::Dismiss)
                    ]
                    .align_y(Center),
                )
                .padding([3, 20])
                .style(|t| bg(Colors::of(t).blush)),
            )
        }
        let mut split = row![main].height(Fill).width(Fill);
        if self.has_drawer() && !self.welcome.active && detail.is_none() && self.day.is_none() {
            split = split.push(self.inspector());
        }
        let modal = self.settings;
        let blocked = modal.is_some() || self.services.finder.is_some();
        let header = column![
            self.toolbar(on_art),
            if detail.is_none() && !self.welcome.active {
                self.page_header(on_art)
            } else {
                space().height(0).into()
            }
        ];
        let workspace: Ui<'_> = column![
            themer(on_art.then(|| calendar_colors.theme()), header)
                .text_color(|t| t.palette().text),
            content.push(split)
        ]
        .into();
        let mut layers = stack![
            self.background(scene),
            workspace.map(move |msg| { if blocked { Msg::Redraw } else { msg } })
        ]
        .width(Fill)
        .height(Fill)
        .clip(true);
        if self.page == Page::Schedule
            && !blocked
            && self.preview.is_none()
            && let Some((_, _, marks)) = self.undo_watch.first()
        {
            let toast = container(
                row![
                    text(if marks.watched_at.is_none() {
                        "Marked watched"
                    } else {
                        "Marked unwatched"
                    })
                    .size(14),
                    ghost("Undo", Msg::UndoWatch)
                ]
                .spacing(14)
                .align_y(Center),
            )
            .padding([4, 14])
            .style(glass::surface);
            layers = layers.push(
                container(opaque(toast))
                    .center_x(Fill)
                    .align_bottom(Fill)
                    .padding(18),
            );
        }
        if self.page == Page::Schedule
            && !blocked
            && !self.has_drawer()
            && self.preview.is_none()
            && !self.downloads.popover
            && !self.search_open
            && !self.backlog
        {
            let p = self.colors();
            let style = move |_: &Theme| {
                bg(p.sheet)
                    .border(iced::border::rounded(18).width(1.).color(p.line))
                    .shadow(iced::Shadow {
                        color: Color::BLACK.scale_alpha(0.18),
                        blur_radius: 18.,
                        offset: iced::Vector::new(0., 6.),
                    })
            };
            let dismiss = || {
                self.top_icon(
                    "dismiss-banner",
                    "Dismiss",
                    "M6 6L18 18M18 6L6 18",
                    false,
                    Some(Msg::DismissBanner),
                )
            };
            if let Some((id, eid)) = self.banner
                && let Some(show) = self.library.show(id)
                && let Some(ep) = show
                    .episodes
                    .iter()
                    .find(|e| e.id == eid && e.marks.watched_at.is_none())
            {
                let mut line = row![].spacing(9).align_y(Center);
                if let Some(handle) = self.cached_cover(id) {
                    line = line.push(
                        image(handle)
                            .width(37)
                            .height(54)
                            .border_radius(8)
                            .content_fit(ContentFit::Cover),
                    )
                }
                let line = line
                    .push(
                        column![
                            text(single_line(&show.name, 170., 14., SEMIBOLD))
                                .size(14)
                                .font(SEMIBOLD),
                            note(format!("{} · Now airing", ep.code())).size(12)
                        ]
                        .spacing(4)
                        .width(Fill),
                    )
                    .push(ghost("Mark watched", Msg::Toggle(id, eid, Toggle::Watched)).padding(6))
                    .push(dismiss());
                layers = layers.push(
                    container(opaque(container(line).width(416).padding(12).style(style)))
                        .align_right(Fill)
                        .padding(iced::Padding::default().right(16).top(54)),
                );
            } else if self.metadata.unavailable
                && !self.metadata.refreshing
                && self.undo_watch.is_empty()
            {
                let line = row![
                    column![
                        text("Updates unavailable").font(SEMIBOLD).size(14),
                        note("Showing your saved calendar.").size(13)
                    ],
                    ghost("Try again", metadata::msg(metadata::Event::RefreshAll)),
                    dismiss()
                ]
                .spacing(8)
                .align_y(Center);
                layers = layers.push(
                    container(opaque(container(line).padding(13).style(style)))
                        .center_x(Fill)
                        .align_bottom(Fill)
                        .padding(14),
                );
            }
        }
        if self.browse.menu && modal.is_none() {
            layers = layers
                .push(opaque(
                    mouse_area(space().width(Fill).height(Fill)).on_press(Msg::GenreMenu(false)),
                ))
                .push(
                    container(opaque(self.genre_menu(self.window.height - 74.)))
                        .padding(
                            iced::Padding::default()
                                .right(if self.window.width < 980. { 180. } else { 276. })
                                .top(102),
                        )
                        .align_right(Fill),
                );
        }
        if let Some(date) = self.day
            && self.page == Page::Schedule
        {
            layers = layers.push(self.day_popover(date));
        }
        if !blocked
            && self.page == Page::Schedule
            && self.search_open
            && !self.calendar_filter.trim().is_empty()
            && !self.downloads.popover
        {
            layers = layers.push(
                container(opaque(self.search_results()))
                    .align_right(Fill)
                    .padding(iced::Padding::default().top(53).right(16)),
            );
        }
        if !blocked && let Some(panel) = self.episode_overlay() {
            layers = layers.push(panel);
        }
        if self.downloads.popover && !blocked {
            layers = layers.push(self.download_popover())
        }
        if blocked {
            let shade = Color::BLACK.scale_alpha(if self.colors().dark { 0.58 } else { 0.22 });
            layers = layers.push(
                mouse_area(container(space().width(Fill).height(Fill)).style(move |_| bg(shade)))
                    .on_press(if modal.is_some() {
                        Msg::DismissSettings
                    } else {
                        msg(Service::CloseFinder)
                    }),
            );
            if let Some(section) = modal {
                layers = layers.push(container(opaque(self.preferences(section))).center(Fill));
            } else if let Some(f) = &self.services.finder {
                layers = layers.push(container(opaque(self.finder_view(f))).center(Fill));
            }
        }
        layers.into()
    }
    fn cached(&self, kind: &str, id: u64) -> Option<std::path::PathBuf> {
        let path = self.store.as_ref()?.dir.join(format!("{kind}-{id}.jpg"));
        path.is_file().then_some(path)
    }
    pub(crate) fn has_drawer(&self) -> bool {
        self.day.is_some() || self.selection.is_some() || self.month_picker.is_some()
    }
    fn hint<'a>(&self, control: impl Into<Ui<'a>>, words: String) -> Ui<'a> {
        // The mark and episode are siblings. Never open two opposing
        // tooltips or reveal content through an open settings sheet.
        if self.settings.is_some() || self.services.finder.is_some() {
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

    fn backlog_view(&self) -> Ui<'_> {
        let lang = self.display.language;
        let mut list = column![].spacing(16);
        let mut count = 0;
        let now = Utc::now();
        for day in self.filtered_days::<31>(self.start) {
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
                        items = items.push(
                            container(space().height(1).width(Fill))
                                .style(|t| bg(Colors::of(t).control)),
                        );
                    }
                    items = items.push(self.details(show, ep));
                    count += 1;
                }
            }
            if let Some(date) = heading {
                let heading = row![
                    text(lang.day(date, true)).font(SEMIBOLD).size(17),
                    space().width(Fill),
                    action(
                        lang.label("Mark day watched"),
                        Some(Msg::MarkDay(date)),
                        CONTROL
                    )
                ]
                .align_y(Center);
                list = list.push(
                    container(column![heading, items].spacing(14))
                        .width(Fill)
                        .padding(22)
                        .style(|t| bg(Colors::of(t).card).border(iced::border::rounded(28))),
                );
            }
        }
        if count == 0 {
            list = list.push(
                container(note(lang.label("No unwatched episodes this month.")))
                    .width(Fill)
                    .padding(24)
                    .style(|t| bg(Colors::of(t).card).border(iced::border::rounded(28))),
            );
        }
        let header = row![
            title(lang.label("Unwatched")).size(if self.selection.is_some() { 24 } else { 32 }),
            space().width(Fill),
            meta(lang.month(self.start))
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
