use super::*;
use chrono::Duration;
use iced::widget::column;

pub(super) fn chrome(t: &Theme) -> container::Style {
    if native() {
        container::Style::default()
    } else {
        surface(t)
    }
}
pub(super) fn surface(t: &Theme) -> container::Style {
    let p = Colors::of(t);
    bg(p.sheet.scale_alpha(0.92))
        .border(iced::border::rounded(99).width(1).color(p.line))
        .shadow(iced::Shadow {
            color: Color::BLACK.scale_alpha(if p.dark { 0.12 } else { 0.04 }),
            blur_radius: 9.,
            offset: iced::Vector::new(0., 2.),
        })
}
pub(super) fn segment<'a>(label: &str, on: bool, event: Msg) -> Button<'a, Msg> {
    button(
        container(
            text(label.to_string())
                .size(13)
                .font(SEMIBOLD)
                .wrapping(text::Wrapping::None),
        )
        .center_y(30),
    )
    .padding([0, 14])
    .on_press(event)
    .style(move |t, s| {
        let p = Colors::of(t);
        let a = match s {
            button::Status::Pressed => 0.21,
            _ if on => {
                if p.dark {
                    0.15
                } else {
                    0.09
                }
            }
            button::Status::Hovered => 0.07,
            _ => 0.,
        };
        button::Style {
            text_color: p.ink,
            border: iced::border::rounded(99),
            ..Default::default()
        }
        .with_background(p.ink.scale_alpha(a))
    })
}
impl App {
    pub(crate) fn week_start(&self) -> NaiveDate {
        let d = self.week.unwrap_or(self.today);
        let offset = if self.library.monday_first {
            d.weekday().num_days_from_monday()
        } else {
            d.weekday().num_days_from_sunday()
        };
        d - Duration::days(i64::from(offset))
    }
    pub(crate) fn week_images(&self) -> iced::Task<Msg> {
        if self.week.is_none() || self.library.hide_art || self.display.intensity == 0 {
            return iced::Task::none();
        }
        let mut seen = std::collections::HashSet::new();
        iced::Task::batch(
            self.filtered_days::<7>(self.week_start())
                .into_iter()
                .flatten()
                .filter(|(s, _)| seen.insert(s.id))
                .map(|(s, _)| self.cover(s.id, true).map(|_| Msg::Redraw))
                .take(28),
        )
    }
    pub(super) fn page_header(&self) -> Ui<'_> {
        let lang = self.display.language;
        let compact = self.window.width < 980.;
        let size = if compact { 23 } else { 30 };
        let calendar = self.page == Page::Schedule && !self.backlog;
        let label = match self.page {
            Page::Schedule if self.backlog => "Unwatched".into(),
            Page::Schedule if self.week.is_some() => {
                let a = self.week_start();
                let b = a + Duration::days(6);
                if a.month() == b.month() {
                    format!(
                        "{} to {} {}",
                        a.day(),
                        b.day(),
                        lang.month(b).split_whitespace().next().unwrap_or("")
                    )
                } else {
                    format!("{} – {}", a.format("%d %b"), b.format("%d %b"))
                }
            }
            Page::Schedule => lang.month(self.start),
            Page::Library => lang.label("Library").into(),
            Page::Discover if self.charts.visible => "Movies".into(),
            Page::Discover => lang.label("Discover").into(),
            _ => return space().height(0).into(),
        };
        let mut left = row![].align_y(Center).spacing(12);
        if calendar {
            left = left.push(
                button(title(&label).size(size))
                    .padding(0)
                    .on_press(Msg::ChooseMonth)
                    .style(|t, s| paint(t, CLEAR, s)),
            );
        } else {
            left = left.push(title(&label).size(size));
        }
        if self.page == Page::Library && !compact {
            left = left.push(meta(lang.shows(self.library.shows.len())));
        }
        let mut right = row![].spacing(8).align_y(Center);
        let mut mid = row![].align_y(Center);
        if calendar {
            mid = mid.push(
                container(row![
                    segment("Month", self.week.is_none(), Msg::Week(false)),
                    segment("Week", self.week.is_some(), Msg::Week(true))
                ])
                .padding(3)
                .id("mode-glass")
                .style(chrome),
            );
            right = right.push(
                container(
                    row![
                        self.top_icon(
                            "previous",
                            "Previous",
                            "M15 5L8 12L15 19",
                            false,
                            Some(Msg::Month(-1))
                        ),
                        segment(lang.label("Today"), false, Msg::MonthHome),
                        self.top_icon(
                            "next",
                            "Next",
                            "M9 5L16 12L9 19",
                            false,
                            Some(Msg::Month(1))
                        )
                    ]
                    .align_y(Center),
                )
                .padding(2)
                .id("dates-glass")
                .style(chrome),
            );
        } else {
            if self.page == Page::Library {
                right = right.push(
                    container(row![
                        segment(
                            "All",
                            self.watch_filter == WatchFilter::All,
                            Msg::WatchFilter(WatchFilter::All)
                        ),
                        segment(
                            "To watch",
                            self.watch_filter == WatchFilter::Unwatched,
                            Msg::WatchFilter(WatchFilter::Unwatched)
                        ),
                        segment(
                            "Up to date",
                            self.watch_filter == WatchFilter::Watched,
                            Msg::WatchFilter(WatchFilter::Watched)
                        )
                    ])
                    .padding(3)
                    .id("watch-glass")
                    .style(chrome),
                );
            }
            right = right
                .push(self.top_actions())
                .push(container(self.top_search()).width(if compact { 160 } else { 236 }));
        }
        let mut bar = row![container(left).width(Fill), mid].align_y(Center);
        if calendar {
            bar = bar.push(container(right).align_right(Fill))
        } else {
            bar = bar.push(right)
        }
        bar.height(if compact { 55 } else { 68 })
            .padding([0, if calendar || compact { 20 } else { 32 }])
            .into()
    }
    fn landscape(&self, id: u64, w: f32, h: f32) -> Ui<'static> {
        if !self.library.hide_art
            && let Some(path) = self.cached("backdrop", id)
        {
            image(path)
                .width(w)
                .height(h)
                .border_radius(10)
                .content_fit(ContentFit::Cover)
                .into()
        } else {
            skeleton(w, h, 10.)
        }
    }
    pub(super) fn week_board(&self) -> Ui<'_> {
        let start = self.week_start();
        let p = self.colors();
        let width =
            ((self.window.width - 48. - if self.has_drawer() { INSPECTOR } else { 0. }) / 7. - 9.)
                .max(38.);
        let mut board = row![].spacing(8);
        for (i, entries) in self.filtered_days::<7>(start).into_iter().enumerate() {
            let date = start + Duration::days(i as i64);
            let mut day = column![
                button(
                    row![
                        note(self.display.language.weekday(date)).size(13),
                        container(
                            text(date.day().to_string())
                                .font(SEMIBOLD)
                                .size(14)
                                .color(if date == self.today { p.paper } else { p.ink })
                        )
                        .center(26)
                        .style(move |_| bg(if date == self.today {
                            p.ink
                        } else {
                            Color::TRANSPARENT
                        })
                        .border(iced::border::rounded(99)))
                    ]
                    .align_y(Center)
                    .spacing(5)
                )
                .padding(0)
                .on_press(Msg::Pick(date))
                .style(|t, s| paint(t, CLEAR, s)),
                container(space().height(1).width(Fill)).style(move |_| bg(p.line))
            ]
            .spacing(12)
            .width(Fill);
            for (s, e) in entries {
                let mark = self.top_icon(
                    "week-watch",
                    "Toggle watched",
                    if e.marks.watched_at.is_some() {
                        "M4 12L9 17L20 6"
                    } else {
                        "M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12"
                    },
                    e.marks.watched_at.is_some(),
                    Some(Msg::Toggle(s.id, e.id, Toggle::Watched)),
                );
                let open = Msg::Preview(s.id, e.id);
                let info = column![
                    text(single_line(&s.name, width - 36., 13., SEMIBOLD))
                        .font(SEMIBOLD)
                        .size(13),
                    note(single_line(&e.title, width - 36., 12., BODY)).size(12),
                    meta(e.code()).size(11)
                ]
                .spacing(3);
                day = day.push(
                    column![
                        button(self.landscape(s.id, width, width * 0.5625))
                            .padding(0)
                            .style(button::text)
                            .on_press(open.clone()),
                        row![
                            button(info)
                                .width(Fill)
                                .style(|t, s| paint(t, CLEAR, s))
                                .padding(0)
                                .on_press(open),
                            mark
                        ]
                    ]
                    .spacing(6),
                );
            }
            board = board.push(day);
        }
        scroll_area(board.padding([6, 24])).height(Fill).into()
    }
    pub(super) fn episode_overlay(&self) -> Option<Ui<'_>> {
        let (id, eid) = self.preview?;
        let show = self.library.show(id)?;
        let ep = show.episodes.iter().find(|e| e.id == eid)?;
        let p = self.colors();
        let close = Msg::ClosePreview;
        let summary = self
            .metadata
            .episode(id, ep)
            .map(|v| v.summary.as_str())
            .filter(|v| !v.is_empty())
            .or_else(|| self.scene.as_ref().map(|s| s.summary.as_str()))
            .unwrap_or("");
        let mut card = column![
            if let Some(img) = self
                .scene
                .as_ref()
                .and_then(|s| s.image.clone())
                .filter(|_| !self.library.hide_art)
            {
                Ui::from(
                    image(img)
                        .width(528)
                        .height((self.window.height * 0.34).min(296.))
                        .content_fit(ContentFit::Cover)
                        .border_radius(12),
                )
            } else {
                self.landscape(id, 528., (self.window.height * 0.34).min(296.))
            },
            row![
                button(
                    text(single_line(
                        &format!("{}  ·  {}", show.name, ep.code()),
                        460.,
                        13.,
                        BODY
                    ))
                    .size(13)
                )
                .padding(0)
                .style(|t, s| paint(t, CLEAR, s))
                .on_press(Msg::Select(id)),
                space().width(Fill),
                self.inspector_icon(
                    "close-episode",
                    "Close",
                    "M6 6L18 18M6 18L18 6",
                    close.clone()
                )
            ]
            .align_y(Center),
            title(&single_line(&ep.title, 520., 22., DISPLAY)).size(22)
        ]
        .spacing(8);
        if let Some(t) = ep.airs {
            card = card.push(note(
                t.with_timezone(&Local)
                    .format("%A, %d %B  ·  %H:%M")
                    .to_string(),
            ))
        }
        if self.scene.as_ref().is_some_and(|v| v.url.is_some()) {
            card = card.push(
                button(note("Open episode on TVmaze  ·  CC BY-SA").size(12))
                    .padding(0)
                    .on_press(Msg::OpenEpisode)
                    .style(button::text),
            );
        }
        if !summary.is_empty() {
            card = card.push(scroll_area(text(summary).size(14)).height(86));
        }
        card = card.push(
            row![
                action(
                    if ep.marks.watched_at.is_some() {
                        "Mark unwatched"
                    } else {
                        "Mark watched"
                    },
                    Some(Msg::Toggle(id, eid, Toggle::Watched)),
                    FIRE
                ),
                ghost("Show details", Msg::Select(id)),
                ghost(
                    "Find torrent",
                    msg(Service::Find(id, integrations::Scope::Episode(eid)))
                )
            ]
            .spacing(6),
        );
        let panel = container(card)
            .padding(16)
            .width(560)
            .style(move |_| bg(p.sheet).border(iced::border::rounded(24).width(1).color(p.line)));
        Some(
            stack![
                mouse_area(
                    container(space().width(Fill).height(Fill))
                        .style(|_| bg(Color::BLACK.scale_alpha(0.6)))
                )
                .on_press(close),
                container(opaque(panel)).center(Fill)
            ]
            .into(),
        )
    }
}

impl App {
    pub(super) fn queue_view(&self) -> Ui<'_> {
        let now = Utc::now();
        let p = self.colors();
        let mut rows = column![].spacing(4).padding([8, 32]);
        let mut total = 0;
        for show in self.visible_shows() {
            let (seen, n) = self.aired_progress(show, now);
            let next = show
                .episodes
                .iter()
                .filter(|ep| {
                    (!ep.special || self.library.includes_specials(show.id))
                        && ep.marks.watched_at.is_none()
                        && ep.airs.is_some_and(|t| t <= now)
                })
                .min_by_key(|ep| ep.airs);
            if let Some(ep) = next {
                total += 1;
                let selected = self.selected_watch.contains(&(show.id, ep.id));
                let photo: Ui = if let Some(handle) = self.cached_cover(show.id) {
                    image(handle)
                        .width(40)
                        .height(60)
                        .content_fit(ContentFit::Cover)
                        .border_radius(8)
                        .into()
                } else {
                    skeleton(40, 60, 8.)
                };
                let date = ep.airs.unwrap().with_timezone(&Local).date_naive();
                let entry = row![
                    photo,
                    column![
                        text(&show.name).font(SEMIBOLD).size(15),
                        note(format!("{}  {}", ep.code(), ep.title)).size(13)
                    ]
                    .spacing(4)
                    .width(Fill),
                    note(self.display.language.date(date)).size(13),
                    gallery::progress_ring(seen, n),
                    icon(if selected {
                        "M4 12L9 17L20 6"
                    } else {
                        "M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12"
                    })
                ]
                .spacing(16)
                .align_y(Center);
                rows = rows.push(
                    row![
                        button(entry)
                            .width(Fill)
                            .padding(8)
                            .on_press(Msg::SelectWatch(show.id, ep.id))
                            .style(move |t, status| {
                                let mut style =
                                    paint(t, if selected { CONTROL } else { CLEAR }, status);
                                style.border = iced::border::rounded(10);
                                style
                            }),
                        self.top_icon(
                            "episode-info",
                            "Episode details",
                            "M9 5L16 12L9 19",
                            false,
                            Some(Msg::Preview(show.id, ep.id))
                        )
                    ]
                    .align_y(Center),
                );
            }
        }
        if total == 0 {
            rows = rows.push(
                container(note("No episodes to watch."))
                    .center_x(Fill)
                    .padding(32),
            );
        }
        let mut body =
            column![scroll_area(rows).height(Fill).width(Fill).id("gallery")].spacing(10);
        let mut controls = row![].spacing(12).align_y(Center);
        if !self.selected_watch.is_empty() {
            controls = controls
                .push(text(format!("{} selected", self.selected_watch.len())).size(14))
                .push(ghost("Clear", Msg::ClearWatch))
                .push(action("Mark watched", Some(Msg::ApplyWatch), FIRE));
        } else if !self.undo_watch.is_empty() {
            controls = controls
                .push(
                    text(format!("Marked {} watched", self.undo_watch.len()))
                        .color(p.ink)
                        .size(14),
                )
                .push(ghost("Undo", Msg::UndoWatch));
        }
        if !self.selected_watch.is_empty() || !self.undo_watch.is_empty() {
            body = body.push(
                container(container(controls).padding([6, 14]).style(surface))
                    .center_x(Fill)
                    .padding(12),
            );
        }
        body.into()
    }
}
