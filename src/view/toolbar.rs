//! Three independent title-bar groups. Equal side columns keep the tabs
//! centered even when the active page gains tools or an inspector opens.
use super::*;
use iced::widget::row;

const LENS: &str = "M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21";
const PREV: &str = "M15 5L8 12L15 19";
const NEXT: &str = "M9 5L16 12L9 19";
const FUNNEL: &str = "M3 5H21L14 13V19L10 21V13Z";
const SETUP: &str = "M9.5 4L10 2H14L14.5 4L16 5L18.5 4L21 7.5L19.5 9.5L20 12L22 13L21 17L18.5 17L17 19L17 21L13 22L12 20H10L8 21L5 19L5.5 16.5L4 15L2 14.5V10L4 9L5 7L4.5 5L8 3Z M15.5 12A3.5 3.5 0 1 1 8.5 12A3.5 3.5 0 1 1 15.5 12";
const MONTH: &str = "M5 4H19Q21 4 21 6V19Q21 21 19 21H5Q3 21 3 19V6Q3 4 5 4M7 2V6M17 2V6M3 9H21M9 9V21M15 9V21M3 15H21";
const WEEK: &str = "M5 4H19Q21 4 21 6V19Q21 21 19 21H5Q3 21 3 19V6Q3 4 5 4M7 2V6M17 2V6M3 9H21M7 13V17M12 13V17M17 13V17";

fn floating(t: &Theme) -> container::Style {
    let p = Colors::of(t);
    bg(p.card)
        .border(
            iced::border::rounded(24)
                .width(1)
                .color(p.ink.scale_alpha(0.08)),
        )
        .shadow(iced::Shadow {
            color: Color::BLACK.scale_alpha(if p.dark { 0.23 } else { 0.065 }),
            offset: iced::Vector::new(0., 2.),
            blur_radius: 8.,
        })
}

fn split<'a>() -> Ui<'a> {
    container(space().width(1).height(15))
        .style(|t| bg(Colors::of(t).line))
        .into()
}

impl App {
    pub(super) fn top_icon<'a>(
        &self,
        id: &'static str,
        label: &str,
        path: &str,
        active: bool,
        event: Option<Msg>,
    ) -> Ui<'a> {
        let p = self.colors();
        let enabled = event.is_some();
        let glyph = icon(path)
            .width(17)
            .height(17)
            .style(move |_, _| svg::Style {
                color: Some(if active {
                    p.paper
                } else if enabled {
                    p.ink
                } else {
                    p.muted.scale_alpha(0.46)
                }),
            });
        let target = button(container(glyph).center(32).id(id))
            .padding(0)
            .on_press_maybe(event)
            .style(move |_, s| {
                let alpha = match s {
                    button::Status::Pressed => 0.18,
                    button::Status::Hovered => 0.09,
                    _ => 0.,
                };
                button::Style {
                    border: iced::border::rounded(16),
                    ..Default::default()
                }
                .with_background(if active {
                    p.ink.scale_alpha(1. - alpha)
                } else {
                    p.ink.scale_alpha(alpha)
                })
            });
        if self.settings.is_some()
            || self.browse.menu
            || self.services.finder.is_some() && id != "find-torrents"
        {
            return target.into();
        }
        tooltip(
            target,
            text(label.to_owned()).size(13).color(p.paper),
            tooltip::Position::Bottom,
        )
        .delay(std::time::Duration::from_millis(350))
        .gap(7)
        .padding(8)
        .style(move |_| bg(p.ink).border(iced::border::rounded(9)))
        .into()
    }

    fn top_search(&self) -> Ui<'_> {
        let lang = self.display.language;
        let services = &self.services;
        let (id, placeholder, query, edit, submit): (_, _, _, fn(String) -> Msg, _) =
            match self.page {
                Page::Schedule => (
                    "calendar-filter",
                    lang.label("Filter shows"),
                    &self.calendar_filter,
                    Msg::CalendarFilter,
                    None,
                ),
                Page::Library => (
                    "filter",
                    lang.label("Filter shows"),
                    &self.filter,
                    Msg::Filter,
                    None,
                ),
                Page::Discover if self.charts.visible => (
                    "chart-filter",
                    lang.label("Search"),
                    &self.charts.filter,
                    |v| Msg::Chart(charts::Event::Filter(v)),
                    None,
                ),
                Page::Discover => (
                    "search",
                    lang.label("Find a show"),
                    &self.query,
                    Msg::Query,
                    (!self.pending && !self.query.trim().is_empty()).then_some(Msg::Search),
                ),
                Page::Transfers if services.show_source => (
                    "indexer-search",
                    "Show or episode",
                    &services.term,
                    |v| msg(Service::SourceEdit("term", v)),
                    self.index_search(),
                ),
                _ => return space().width(Fill).into(),
            };
        let p = self.colors();
        let mut field = row![
            icon(LENS)
                .width(16)
                .height(16)
                .style(move |_, _| svg::Style {
                    color: Some(p.muted)
                }),
            text_input(placeholder, query)
                .id(id)
                .on_input(edit)
                .on_submit_maybe(submit)
                .size(14)
                .line_height(iced::Pixels(20.))
                .padding([6, 1])
                .width(Fill)
                .style(|t, state| {
                    let p = Colors::of(t);
                    text_input::Style {
                        background: Color::TRANSPARENT.into(),
                        border: Default::default(),
                        placeholder: if matches!(state, text_input::Status::Focused { .. }) {
                            p.ink
                        } else {
                            p.muted
                        },
                        value: p.ink,
                        icon: p.muted,
                        selection: p.ink.scale_alpha(0.18),
                    }
                })
        ]
        .align_y(Center)
        .spacing(6);
        if !query.is_empty() {
            field = field.push(
                button(
                    container(icon("M6 6L18 18M18 6L6 18").width(13).height(13))
                        .center(24)
                        .id("clear-search"),
                )
                .padding(0)
                .on_press(edit(String::new()))
                .style(|t, s| paint(t, CLEAR, s)),
            );
        }
        container(field)
            .padding(iced::Padding::default().left(13).right(8).top(3).bottom(3))
            .max_width(268)
            .width(Fill)
            .style(floating)
            .into()
    }
    fn index_search(&self) -> Option<Msg> {
        let s = &self.services;
        (!s.job_pending && !s.searching && s.source.configured() && !s.term.trim().is_empty())
            .then(|| msg(Service::Search))
    }
    fn top_actions(&self) -> Ui<'_> {
        let lang = self.display.language;
        let tool = |id, label: &str, path, active, event| {
            self.top_icon(id, label, path, active, Some(event))
        };
        let mut tools =
            row![]
                .align_y(Center)
                .spacing(if self.window.width < 980. { 1 } else { 4 });
        match self.page {
            Page::Schedule if !self.backlog => {
                let weekly = self.week.is_some();
                tools=tools.push(tool("previous",lang.label(if weekly {"Previous week"} else {"Previous month"}),PREV,false,Msg::Month(-1)))
                    .push(tool("today",lang.label("Today"),"M20 12A8 8 0 1 1 4 12A8 8 0 1 1 20 12M12 1V5M12 19V23M1 12H5M19 12H23M14 12A2 2 0 1 1 10 12A2 2 0 1 1 14 12",false,Msg::MonthHome))
                    .push(tool("next",lang.label(if weekly {"Next week"} else {"Next month"}),NEXT,false,Msg::Month(1)))
                    .push(split())
                    .push(self.top_icon("month",lang.label("Month"),MONTH,!weekly,weekly.then_some(Msg::SwitchWeek)))
                    .push(self.top_icon("week",lang.label("Week"),WEEK,weekly,(!weekly).then_some(Msg::SwitchWeek)));
            }
            Page::Schedule => {
                tools = tools.push(tool(
                    "back",
                    lang.label("Library"),
                    PREV,
                    false,
                    Msg::Go(Page::Library),
                ))
            }
            Page::Library | Page::Discover if !self.charts.visible => {
                if self.page == Page::Library {
                    let current = self.watch_filter;
                    let icon = match current {
                        WatchFilter::All => "M3 6H21M6 12H18M9 18H15",
                        WatchFilter::Unwatched => "M21 12A9 9 0 1 1 3 12A9 9 0 0 1 21 12",
                        WatchFilter::Watched => "M20 6L9 17L4 12",
                    };
                    let hint = format!(
                        "{} → {}",
                        lang.label(current.label()),
                        lang.label(current.next().label())
                    );
                    tools = tools.push(tool(
                        "watch-filter",
                        &hint,
                        icon,
                        current != WatchFilter::All,
                        Msg::WatchFilter(current.next()),
                    ));
                } else {
                    if !self.services.client_id.trim().is_empty() {
                        let (label, go) = if self.metadata.trending {
                            (
                                if self.browse.genre.is_some() {
                                    "Browse"
                                } else {
                                    "On TV this week"
                                },
                                Msg::Query(String::new()),
                            )
                        } else {
                            ("Trending", metadata::msg(metadata::Event::Trending))
                        };
                        tools = tools.push(tool(
                            "trending",
                            lang.label(label),
                            "M3 17L10 10L14 14L21 6M15 6H21V12",
                            self.metadata.trending,
                            go,
                        ));
                    }
                    tools = tools.push(tool(
                        "chart",
                        lang.label("Weekly movie chart"),
                        "M4 20V13H7V20ZM11 20V4H14V20ZM18 20V9H21V20Z",
                        false,
                        Msg::Chart(charts::Event::Open),
                    ));
                }
                tools = tools.push(tool(
                    "genre-button",
                    self.current_genre().unwrap_or(lang.label("Genre")),
                    FUNNEL,
                    self.browse.menu || self.current_genre().is_some(),
                    Msg::GenreMenu(true),
                ));
            }
            Page::Discover | Page::Library => {
                use charts::Event::*;
                let chart = &self.charts;
                tools = tools
                    .push(tool(
                        "back",
                        lang.label("Discover"),
                        PREV,
                        false,
                        Msg::Chart(Back),
                    ))
                    .push(split())
                    .push(self.top_icon(
                        "older",
                        lang.label("Previous week"),
                        PREV,
                        false,
                        (chart.current > 0).then_some(Msg::Chart(Older)),
                    ))
                    .push(self.top_icon(
                        "newer",
                        lang.label("Next week"),
                        NEXT,
                        false,
                        (chart.current + 1 < chart.archive.len()).then_some(Msg::Chart(Newer)),
                    ))
                    .push(self.top_icon(
                        "chart-refresh",
                        lang.label("Refresh"),
                        "M20 11A8 8 0 1 0 19 16M20 4V11H13",
                        false,
                        (!chart.loading).then_some(Msg::Chart(Load)),
                    ));
            }
            Page::Transfers => {
                let s = &self.services;
                tools = tools.push(tool(
                    "indexer",
                    if s.show_source {
                        "Use magnet or file"
                    } else {
                        "Search indexer"
                    },
                    "M4 6H11M4 11H9M4 16H7M18 13A4 4 0 1 1 10 13A4 4 0 1 1 18 13M17 16L21 20",
                    s.show_source,
                    msg(Service::Indexer),
                ));
                if s.show_source {
                    tools = tools
                        .push(tool(
                            "transfer-filters",
                            "Filters",
                            FUNNEL,
                            s.filters,
                            msg(Service::Filters),
                        ))
                        .push(self.top_icon(
                            "submit-indexer",
                            lang.label("Search"),
                            LENS,
                            false,
                            self.index_search(),
                        ));
                }
                tools = tools.push(tool(
                    "done",
                    "Done",
                    "M20 6L9 17L4 12",
                    false,
                    Msg::Go(Page::Schedule),
                ));
            }
            Page::Media => {
                tools = tools.push(tool(
                    "back",
                    "Back",
                    PREV,
                    false,
                    Msg::Media(Box::new(media::Event::Back)),
                ))
            }
        }
        tools = tools.push(split()).push(tool(
            "settings",
            lang.label("Settings"),
            SETUP,
            self.settings.is_some(),
            Msg::Setting(Section::Home),
        ));
        container(tools).padding(3).style(floating).into()
    }
    pub(super) fn toolbar(&self) -> Ui<'_> {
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
        // Leave clear space for the native traffic lights at every UI zoom.
        let inset = if cfg!(target_os = "macos") {
            82. / self.desktop_scale()
        } else {
            16.
        };
        let bar = row![
            container(self.top_search())
                .width(Fill)
                .padding(iced::Padding::default().left(inset).right(10)),
            container(tabs).padding(3).style(floating).id("tabs"),
            container(self.top_actions()).align_right(Fill)
        ]
        .align_y(Center)
        .height(58)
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
}
