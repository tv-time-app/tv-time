mod connections;
mod gallery;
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
    Success,
}
use Surface::{Card as CARD, Fire as FIRE, Plain as CLEAR, Soft as CONTROL, Success as LAGOON};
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
        (button::Status::Pressed, _) | (button::Status::Hovered, FIRE | LAGOON) => (p.ink, p.paper),
        (button::Status::Hovered, _) => (p.ink.scale_alpha(0.12), p.ink),
        (_, FIRE) => (p.ink, p.paper),
        (_, LAGOON) => (p.lagoon, if p.dark { p.paper } else { p.card }),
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
fn tool<'a>(label: &'static str, path: &str, msg: Msg) -> Ui<'a> {
    tooltip(
        button(container(icon(path)).center(36))
            .padding(0)
            .on_press(msg)
            .style(|t, s| paint(t, CLEAR, s)),
        container(text(label).size(13))
            .padding(8)
            .style(|t| bg(Colors::of(t).card).border(iced::border::rounded(10))),
        tooltip::Position::Bottom,
    )
    .gap(5)
    .into()
}
const DL: &str = "M12 3V15M7 10L12 15L17 10M4 16V20H20V16";
const INSPECTOR: f32 = 360.;
impl App {
    fn toolbar(&self) -> Ui<'_> {
        let lang = self.display.language;
        let p = self.colors();
        let compact = self.window.width < 980.;
        let tab = |label: &'static str, active: bool, go| {
            let caption = text(lang.label(label))
                .font(SEMIBOLD)
                .shaping(text::Shaping::Auto)
                .wrapping(text::Wrapping::None)
                .size(if compact { 12 } else { 14 });
            button(container(caption).center_y(32))
                .padding([0, if compact { 9 } else { 15 }])
                .on_press(go)
                .style(move |_, state| {
                    let fill = match state {
                        button::Status::Pressed => p.ink.scale_alpha(0.24),
                        _ if active => p.ink,
                        button::Status::Hovered => p.ink.scale_alpha(0.10),
                        _ => Color::TRANSPARENT,
                    };
                    button::Style {
                        text_color: if active && state != button::Status::Pressed {
                            p.paper
                        } else if state == button::Status::Active {
                            p.muted
                        } else {
                            p.ink
                        },
                        border: iced::border::rounded(18),
                        ..Default::default()
                    }
                    .with_background(fill)
                })
        };
        let tabs = row![
            tab(
                "Calendar",
                self.page == Page::Schedule && !self.backlog,
                Msg::Go(Page::Schedule)
            ),
            tab(
                "Library",
                self.page == Page::Library || self.backlog,
                Msg::Go(Page::Library)
            ),
            tab(
                "Discover",
                self.page == Page::Discover,
                Msg::Go(Page::Discover)
            ),
        ]
        .spacing(if compact { 0 } else { 4 });
        let tools = row![tab(
            "Settings",
            self.settings.is_some(),
            Msg::Setting(Section::Home)
        ),];
        // Leave clear space for the native traffic lights at every UI zoom.
        let inset = if cfg!(target_os = "macos") {
            90. / self.desktop_scale()
        } else {
            16.
        };
        let bar = row![
            container(space().width(inset)).width(Fill),
            tabs,
            container(tools).align_right(Fill)
        ]
        .align_y(Center)
        .height(48)
        .padding([0, 12]);
        // Let ordinary clicks complete before entering the native drag loop.
        // Waiting for motion keeps the second click available for zoom.
        let toolbar = mouse_area(bar)
            .on_press(Msg::TitlePress(true))
            .on_release(Msg::TitlePress(false))
            .on_exit(Msg::TitlePress(false))
            .on_double_click(Msg::ZoomWindow);
        if self.title_pressed {
            toolbar.on_move(|_| Msg::DragWindow).into()
        } else {
            toolbar.into()
        }
    }
    fn background(&self) -> Ui<'_> {
        let p = self.colors();
        if self.library.hide_art
            || self.display.intensity == 0
            || self.backlog
            || self.page != Page::Schedule
        {
            return container(space().width(Fill).height(Fill))
                .style(move |_| bg(p.paper))
                .into();
        }
        let art = self
            .selection
            .and_then(|id| self.cached("backdrop", id))
            .or_else(|| {
                self.backdrop
                    .filter(|&id| {
                        self.library.show(id).is_some() && !self.library.hidden.contains(&id)
                    })
                    .and_then(|id| self.cached("backdrop", id))
            });
        let opacity =
            f32::from(self.display.intensity.min(55)) * if p.dark { 0.01 } else { 0.0047 };
        if let Some(path) = art {
            image(path)
                .content_fit(ContentFit::Cover)
                .width(Fill)
                .height(Fill)
                .opacity(opacity)
                .into()
        } else {
            space().width(Fill).height(Fill).into()
        }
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
        let main = match self.page {
            Page::Media => self.media_view(),
            Page::Library | Page::Discover => self.gallery(),
            Page::Transfers => self.transfers(),
            _ if self.backlog => self.backlog_view(),
            _ => self.calendar(),
        };
        let mut content = column![].height(Fill).width(Fill);
        if let Some(error) = &self.error
            && self.settings.is_none()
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
        if self.has_drawer() {
            let p = self.colors();
            split = split
                .push(container(space().width(1).height(Fill)).style(move |_| bg(p.line)))
                .push(
                    container(self.drawer())
                        .width(INSPECTOR - 1.)
                        .height(Fill)
                        .padding(18)
                        .style(move |_| bg(p.sheet)),
                );
        }
        let modal = self.settings;
        let workspace: Ui<'_> = column![self.toolbar(), content.push(split)].into();
        let mut layers = stack![
            self.background(),
            workspace.map(move |msg| { if modal.is_some() { Msg::Redraw } else { msg } })
        ]
        .width(Fill)
        .height(Fill)
        .clip(true);
        if let Some(section) = modal {
            let shade = Color::BLACK.scale_alpha(if self.colors().dark { 0.58 } else { 0.22 });
            layers = layers
                .push(
                    mouse_area(
                        container(space().width(Fill).height(Fill)).style(move |_| bg(shade)),
                    )
                    .on_press(Msg::DismissSettings),
                )
                .push(container(opaque(self.preferences(section))).center(Fill));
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
    fn details<'a>(&self, show: &'a Show, ep: &'a Episode) -> Ui<'a> {
        let lang = self.display.language;
        let translation = self.metadata.episode(show.id, ep);
        let ep_name = translation
            .map(|v| v.title.as_str())
            .filter(|v| !v.is_empty())
            .unwrap_or(&ep.title);
        let air = ep
            .airs
            .map(|d| {
                let d = d.with_timezone(&Local);
                format!("{}  {}", lang.date(d.date_naive()), d.format("%H:%M"))
            })
            .unwrap_or_else(|| lang.label("Time unknown").to_string());
        let toggle = |label: &str, active, kind| {
            action(
                label,
                Some(Msg::Toggle(show.id, ep.id, kind)),
                if active { LAGOON } else { CONTROL },
            )
            .padding([7, 10])
        };
        let mut item = column![].spacing(7);
        if self.selection != Some(show.id) {
            item = item.push(ghost(&show.name, Msg::Select(show.id)).padding(0));
        }
        item = item
            .push(
                row![
                    text(ep_name.to_owned())
                        .size(16)
                        .font(SEMIBOLD)
                        .shaping(text::Shaping::Advanced)
                        .width(Fill),
                    tool(
                        lang.label("Playback & subtitles"),
                        "M6 4L20 12L6 20Z",
                        Msg::Media(Box::new(media::Event::Open(show.id, ep.id)))
                    ),
                    tooltip(
                        button(icon(DL))
                            .on_press(msg(Service::Link(show.id, ep.id)))
                            .padding(3)
                            .style(|t, s| paint(t, CLEAR, s)),
                        text(lang.label("Link a transfer")),
                        tooltip::Position::Left
                    )
                ]
                .align_y(Center)
                .spacing(8),
            )
            .push(meta(format!("{}   ·   {air}", ep.code())));
        if self.expanded_show
            && let Some(translated) = translation
            && !translated.summary.is_empty()
        {
            item = item.push(note(&translated.summary).shaping(text::Shaping::Advanced));
        }
        item.push(
            row![
                toggle(
                    if ep.marks.downloaded {
                        lang.label("✓ Downloaded")
                    } else {
                        lang.label("Downloaded")
                    },
                    ep.marks.downloaded,
                    Toggle::Downloaded
                ),
                toggle(
                    if ep.marks.watched_at.is_some() {
                        lang.label("✓ Watched")
                    } else {
                        lang.label("Watched")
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
        let lang = self.display.language;
        let selected = self.selection.and_then(|id| self.library.show(id));
        let heading = if self.month_picker.is_some() {
            lang.label("Jump to month").into()
        } else if let Some(show) = selected {
            show.name.clone()
        } else if let Some(date) = self.day {
            lang.day(date, false)
        } else {
            lang.label("Settings").into()
        };
        let mut content = column![
            row![
                container(title(&truncate(&heading, 38)).size(23)).width(Fill),
                ghost(lang.label("Close"), Msg::ClosePanel)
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
                    let c = if date == self.start { FIRE } else { CONTROL };
                    months = months
                        .push(action(lang.short(date), Some(Msg::Jump(month)), c).width(Fill));
                }
                list = list.push(months);
            }
            list = list.push(ghost(lang.label("Return to today"), Msg::MonthHome));
        } else if let Some(show) = selected {
            if self.confirming {
                content = content
                    .push(text(lang.label("Remove this show and its history?")))
                    .push(row![
                        ghost(lang.label("Cancel"), Msg::Confirm(false)),
                        button(lang.label("Remove"))
                            .style(button::danger)
                            .on_press(Msg::Remove(show.id))
                    ]);
            } else {
                content = content.push(
                    row![
                        action(
                            if self.pending {
                                lang.label("Updating…")
                            } else {
                                lang.label("Refresh")
                            },
                            (!self.pending).then(|| Msg::Load(show.id, show.name.clone())),
                            CONTROL
                        )
                        .padding([10, 8]),
                        ghost(
                            if self.expanded_show {
                                lang.label("Hide")
                            } else {
                                lang.label("Details")
                            },
                            Msg::ExpandShow
                        )
                        .padding([10, 8]),
                        ghost(lang.label("Remove"), Msg::Confirm(true)).padding([10, 8])
                    ]
                    .spacing(8),
                );
            }
            if self.expanded_show {
                let id = show.id;
                if let Some(detail) = self.metadata.details(id) {
                    if detail.title != show.name && !detail.title.is_empty() {
                        list = list.push(
                            text(&detail.title)
                                .font(SEMIBOLD)
                                .shaping(text::Shaping::Advanced),
                        )
                    }
                    for line in [&detail.facts, &detail.summary, &detail.cast] {
                        if !line.is_empty() {
                            list = list.push(text(line).size(14).shaping(text::Shaping::Advanced));
                        }
                    }
                }
                if self.metadata.loading {
                    if self.metadata.details(id).is_none() {
                        list = list.push(
                            column![
                                skeleton(194, 12, 6.),
                                skeleton(Fill, 10, 5.),
                                skeleton(Fill, 10, 5.),
                                skeleton(235, 10, 5.)
                            ]
                            .spacing(10),
                        )
                    } else {
                        list = list.push(skeleton(Fill, 4, 2.))
                    }
                }
                if !self.metadata.detail_status.is_empty() {
                    list = list.push(note(&self.metadata.detail_status))
                }
                list = list.push(
                    toggler(!self.library.hidden.contains(&id))
                        .label(lang.label("Show on calendar"))
                        .text_size(15)
                        .on_toggle(move |v| msg(Service::Visible(id, v))),
                );
                let override_value = self.library.specials_by_show.get(&id).copied();
                list = list.push(
                    row![
                        text(lang.label("Specials")).size(15),
                        space().width(Fill),
                        pick_list(
                            [
                                Choice(None, lang.label("Default")),
                                Choice(Some(true), lang.label("Show")),
                                Choice(Some(false), lang.label("Hide"))
                            ],
                            Some(Choice(
                                override_value,
                                match override_value {
                                    None => lang.label("Default"),
                                    Some(true) => lang.label("Show"),
                                    Some(false) => lang.label("Hide"),
                                }
                            )),
                            move |choice| Msg::ShowSpecials(id, choice.0)
                        )
                        .text_shaping(text::Shaping::Advanced)
                        .text_size(14)
                        .padding(8)
                        .style(|t, _| menu_style(t))
                    ]
                    .align_y(Center),
                );
                if self.services.connected && self.services.source.validate().is_ok() {
                    list = list.push(
                        toggler(self.services.automatic.contains(&id))
                            .label(lang.label("Auto-download this session"))
                            .text_size(15)
                            .on_toggle(move |v| msg(Service::Allow(id, v))),
                    );
                }
                let now = Utc::now();
                let eligible = show
                    .episodes
                    .iter()
                    .filter(|e| {
                        self.season.is_none_or(|s| s == e.season)
                            && (!e.special || self.library.includes_specials(id))
                            && e.marks.watched_at.is_none()
                            && e.airs.is_some_and(|t| t <= now)
                    })
                    .count();
                if eligible > 0 {
                    list = list.push(action(
                        &lang.mark(eligible),
                        Some(Msg::MarkSeason(id, self.season)),
                        CONTROL,
                    ));
                }
                if show.episodes.iter().any(|e| {
                    self.season.is_none_or(|s| s == e.season)
                        && (!e.special || self.library.includes_specials(id))
                        && !e.marks.downloaded
                        && e.airs.is_some_and(|t| t <= now)
                }) {
                    list = list.push(action(
                        lang.label("Mark aired as downloaded"),
                        Some(Msg::DownloadSeason(id, self.season)),
                        CONTROL,
                    ));
                }
            }
            let seasons: std::collections::BTreeSet<_> =
                show.episodes.iter().map(|e| e.season).collect();
            let mut choices = vec![SeasonChoice(None, lang)];
            choices.extend(
                seasons
                    .into_iter()
                    .rev()
                    .map(|s| SeasonChoice(Some(s), lang)),
            );
            content = content.push(
                row![
                    pick_list(choices, Some(SeasonChoice(self.season, lang)), |s| {
                        Msg::Season(s.0)
                    })
                    .text_size(14)
                    .padding([9, 12])
                    .style(|t, _| menu_style(t)),
                    checkbox(self.unwatched)
                        .text_size(14)
                        .label(lang.label("Unwatched"))
                        .text_shaping(text::Shaping::Auto)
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
                        && (!ep.special
                            || self.library.includes_specials(show.id)
                            || self.season == Some(0))
                        && (!self.unwatched || ep.marks.watched_at.is_none())
                })
                .collect();
            if !self.metadata.episode_status.is_empty() {
                list = list.push(note(&self.metadata.episode_status))
            }
            if visible.is_empty() {
                list = list.push(note(if show.episodes.is_empty() {
                    lang.label("No episodes listed yet.")
                } else {
                    lang.label("No matching episodes.")
                }));
            }
            for ep in visible.iter().take(self.limit) {
                list = list.push(self.details(show, ep));
            }
            if visible.len() > self.limit {
                list = list.push(ghost(lang.label("Show earlier episodes"), Msg::More));
            }
        } else if let Some(date) = self.day {
            let days = self.library.days::<1, _>(date, &Local);
            if days[0].iter().any(|(_, ep)| {
                ep.airs.is_some_and(|t| t <= Utc::now()) && ep.marks.watched_at.is_none()
            }) {
                list = list.push(action(
                    lang.label("Mark aired episodes watched"),
                    Some(Msg::MarkDay(date)),
                    CONTROL,
                ));
            }
            if days[0].is_empty() {
                list = list
                    .push(note(lang.label("No episodes scheduled.")))
                    .push(ghost(lang.label("+  Add a show"), Msg::Go(Page::Discover)));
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
        let lang = self.display.language;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SeasonChoice(Option<u32>, Language);
impl std::fmt::Display for SeasonChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let lang = self.1;
        match self.0 {
            Some(0) => f.write_str(lang.label("Specials")),
            Some(n) => write!(f, "{} {n}", lang.label("Season")),
            None => f.write_str(lang.label("All seasons")),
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
