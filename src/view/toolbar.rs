//! Three independent title-bar groups. Equal side columns keep the tabs
//! centered even when the active page gains tools or an inspector opens.
use super::*;
use iced::widget::row;

const LENS: &str = "M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21";
const PREV: &str = "M15 5L8 12L15 19";
const FUNNEL: &str = "M3 5H21L14 13V19L10 21V13Z";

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
        // The gear spans 21.8 of 24 SVG units. Match the 14-point macOS buttons
        // independently of app zoom while retaining the full 32-point target.
        let size = if id == "settings" && cfg!(target_os = "macos") {
            (14.0 * 24.0 / 21.8 / self.desktop_scale()).min(30.)
        } else {
            17.
        };
        let glyph = icon(path)
            .width(size)
            .height(size)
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
        let placeholder = if self.window.width < 980. {
            lang.label("Search")
        } else {
            placeholder
        };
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
            .padding(iced::Padding::default().left(10).right(6).top(1).bottom(1))
            .max_width(200)
            .width(Fill)
            .style(|t| {
                let p = Colors::of(t);
                bg(p.ink.scale_alpha(0.065)).border(
                    iced::border::rounded(12)
                        .color(p.ink.scale_alpha(0.05))
                        .width(1),
                )
            })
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
                tools = tools.push(
                    button(
                        row![
                            text(lang.month(self.start))
                                .font(SEMIBOLD)
                                .size(14)
                                .wrapping(text::Wrapping::None),
                            icon("M6 9L12 15L18 9").width(13).height(13)
                        ]
                        .align_y(Center)
                        .spacing(5),
                    )
                    .padding([7, 8])
                    .on_press(Msg::ChooseMonth)
                    .style(|t, s| paint(t, CLEAR, s)),
                );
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
            Page::Library | Page::Discover => {
                if self.page == Page::Library {
                    let current = self.watch_filter;
                    let icon = match current {
                        WatchFilter::All => "M3 6H21M6 12H18M9 18H15",
                        WatchFilter::Unwatched => "M21 12A9 9 0 1 1 3 12A9 9 0 0 1 21 12",
                        WatchFilter::Watched => "M20 6L9 17L4 12",
                    };
                    let hint = format!(
                        "{}  ·  {} → {}",
                        lang.shows(self.library.shows.len()),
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
                        let (label, go) = if self.metadata.trending && !self.charts.visible {
                            (
                                if self.browse.genre.is_some() {
                                    "Browse"
                                } else {
                                    "On TV this week"
                                },
                                Msg::WeeklyShows,
                            )
                        } else {
                            ("Trending", metadata::msg(metadata::Event::Trending))
                        };
                        tools = tools.push(tool(
                            "trending",
                            lang.label(label),
                            "M3 17L10 10L14 14L21 6M15 6H21V12",
                            self.metadata.trending && !self.charts.visible,
                            go,
                        ));
                    }
                    let movies = self.charts.visible;
                    tools = tools.push(tool(
                        "movies",
                        if movies { "Back to shows" } else { "Movies" },
                        "M3 4H21V20H3ZM7 4V20M17 4V20M3 9H7M17 9H21M3 15H7M17 15H21M7 12H17",
                        movies,
                        Msg::Chart(if movies {
                            charts::Event::Back
                        } else {
                            charts::Event::Open
                        }),
                    ));
                }
                tools = tools.push(self.top_icon(
                    "genre-button",
                    self.current_genre().unwrap_or(lang.label("Genre")),
                    FUNNEL,
                    self.browse.menu || (!self.charts.visible && self.current_genre().is_some()),
                    (!self.charts.visible).then_some(Msg::GenreMenu(true)),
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
        tools.into()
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
            (69. / self.desktop_scale() - 12.).max(0.)
        } else {
            16.
        };
        let right: Ui = if self.page == Page::Media
            || self.page == Page::Transfers && !self.services.show_source
        {
            self.top_actions()
        } else {
            let reserved = match self.page {
                Page::Schedule if !self.backlog => {
                    measure(&lang.month(self.start), 14., SEMIBOLD).ceil() + 34.
                }
                _ => {
                    let count = match self.page {
                        Page::Schedule => 1,
                        Page::Library => 2,
                        Page::Discover => {
                            2 + usize::from(!self.services.client_id.trim().is_empty())
                        }
                        Page::Transfers => 4,
                        Page::Media => unreachable!(),
                    };
                    let gap = if compact { 1 } else { 4 };
                    (count * 32 + (count - 1) * gap) as f32
                }
            };
            container(
                row![self.top_actions(), self.top_search()]
                    .spacing(8)
                    .align_y(Center),
            )
            .max_width(208. + reserved)
            .width(Fill)
            .into()
        };
        let gear=self.top_icon("settings",lang.label("Settings"),
        "M9.5 2H14.5L15 5L17 6L20 5L22 9L19.5 11V13L22 15L20 19L17 18L15 19L14.5 22H9.5L9 19L7 18L4 19L2 15L4.5 13V11L2 9L4 5L7 6L9 5ZM16 12A4 4 0 1 1 8 12A4 4 0 1 1 16 12",self.settings.is_some(),Some(Msg::Setting(Section::Home)));
        let bar = row![
            container(gear)
                .width(Fill)
                .padding(iced::Padding::default().left(inset).right(10)),
            container(tabs).id("tabs"),
            container(right).align_right(Fill)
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
}
