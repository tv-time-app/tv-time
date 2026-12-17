use super::*;
use chrono::Duration;
use iced::widget::column;

pub(super) fn toolbar_surface(t: &Theme, on_art: bool) -> container::Style {
    if on_art {
        // The full-bleed scene sits above AppKit's native material views.
        return bg(Color::BLACK.scale_alpha(0.32)).border(
            iced::border::rounded(99)
                .width(1)
                .color(Color::WHITE.scale_alpha(0.16)),
        );
    }
    chrome(t)
}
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
    pub(super) fn page_header(&self, on_art: bool) -> Ui<'_> {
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
                .style(move |t| toolbar_surface(t, on_art)),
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
                .style(move |t| toolbar_surface(t, on_art)),
            );
        } else {
            if self.page == Page::Library {
                mid = mid.push(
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
        // Match the equal-width side columns of the navigation row above.
        if calendar || self.page == Page::Library {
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
    pub(super) fn week_board(&self, p: Colors) -> Ui<'_> {
        let start = self.week_start();
        let lang = self.display.language;
        let available = self.window.width
            - if self.has_drawer() && self.day.is_none() {
                INSPECTOR
            } else {
                0.
            };
        let compact = available < 960.;
        let inset = if compact { 12. } else { 24. };
        let gap = if compact { 6. } else { 8. };
        // Share a fixed title baseline and cover ratio across all seven columns.
        let width = ((available - inset * 2. - gap * 6. - 10.) / 7.).max(36.);
        let mut board = row![].spacing(gap);
        let mut labels = row![].spacing(gap);
        for (i, entries) in self.filtered_days::<7>(start).into_iter().enumerate() {
            let date = start + Duration::days(i as i64);
            let today = date == self.today;
            let day_label = row![
                note(lang.weekday(date))
                    .color(p.muted)
                    .size(if width < 75. { 11 } else { 13 })
                    .wrapping(text::Wrapping::None),
                container(
                    text(date.day().to_string())
                        .font(SEMIBOLD)
                        .size(14)
                        .color(if today { p.paper } else { p.ink })
                )
                .center(26)
                .style(move |_| bg(if today { p.ink } else { Color::TRANSPARENT })
                    .border(iced::border::rounded(99)))
            ]
            .spacing(4)
            .align_y(Center);
            labels = labels.push(
                column![
                    button(day_label)
                        .padding(0)
                        .clip(true)
                        .on_press(Msg::Pick(date))
                        .style(|t, s| paint(t, CLEAR, s)),
                    container(space().height(1).width(Fill)).style(move |_| bg(p.line))
                ]
                .spacing(4)
                .width(Fill),
            );
            let mut day = column![].spacing(if compact { 16 } else { 22 }).width(Fill);
            for (s, e) in entries {
                let watched = e.marks.watched_at.is_some();
                let mark = self.hint(
                    button(
                        container(
                            icon(if watched {
                                "M5 12L10 17L20 7"
                            } else {
                                "M21 12A9 9 0 1 1 3 12A9 9 0 0 1 21 12"
                            })
                            .width(if watched { 15 } else { 22 })
                            .height(if watched { 15 } else { 22 })
                            .style(move |_, _| svg::Style {
                                color: Some(if watched { p.paper } else { p.muted }),
                            }),
                        )
                        .center(21)
                        .id("week-watch"),
                    )
                    .padding(0)
                    .on_press(Msg::Toggle(s.id, e.id, Toggle::Watched))
                    .style(move |t, status| {
                        let mut style = paint(t, if watched { FIRE } else { CLEAR }, status);
                        style.border = iced::border::rounded(99);
                        style
                    }),
                    lang.label(if watched {
                        "Mark unwatched"
                    } else {
                        "Mark watched"
                    })
                    .into(),
                );
                let open = Msg::Preview(s.id, e.id);
                let episode = self
                    .metadata
                    .episode(s.id, e)
                    .map(|entry| entry.title.as_str())
                    .filter(|title| !title.is_empty())
                    .unwrap_or(&e.title);
                let line = |label: &str, size: f32, font: Font, max: f32, ink: Color| {
                    text(single_line(label, max, size, font))
                        .width(Fill)
                        .height(17)
                        .size(size)
                        .font(font)
                        .color(ink)
                        .wrapping(text::Wrapping::None)
                        .align_y(Center)
                };
                let code = e.code();
                let info = column![
                    row![
                        self.hint(
                            button(line(
                                &s.name,
                                if compact { 12. } else { 13. },
                                SEMIBOLD,
                                width - 25.,
                                if watched { p.muted } else { p.ink }
                            ))
                            .width(Fill)
                            .padding(0)
                            .on_press(open.clone())
                            .style(|t, s| paint(t, CLEAR, s)),
                            format!("{}\n{code}  ·  {episode}", s.name)
                        ),
                        mark
                    ]
                    .spacing(3)
                    .align_y(Center),
                    button(column![
                        line(episode, 12., BODY, width, p.muted),
                        line(&code, 11., MONO, width, p.muted)
                    ])
                    .padding(0)
                    .width(Fill)
                    .on_press(open.clone())
                    .style(|t, s| paint(t, CLEAR, s))
                ];
                let mut card = column![].width(Fill).spacing(6);
                if !self.library.hide_art {
                    let photo = self.landscape(s.id, width, width * 9. / 16.);
                    let cover: Ui = if watched {
                        stack![
                            photo,
                            container(space().width(Fill).height(Fill))
                                .style(move |_| bg(p.paper.scale_alpha(0.36))
                                    .border(iced::border::rounded(10)))
                        ]
                        .into()
                    } else {
                        photo
                    };
                    card = card.push(button(cover).padding(0).style(button::text).on_press(open));
                }
                day = day.push(card.push(info));
            }
            board = board.push(day);
        }
        let pad = iced::Padding::default().left(inset).right(inset + 10.);
        column![
            labels.padding(pad.top(10.)),
            scroll_area(board.padding(pad.top(16.).bottom(56.))).height(Fill)
        ]
        .width(Fill)
        .height(Fill)
        .into()
    }
    pub(super) fn episode_overlay(&self) -> Option<Ui<'_>> {
        let (id, eid) = self.preview?;
        let show = self.library.show(id)?;
        let ep = show.episodes.iter().find(|e| e.id == eid)?;
        let p = self.colors();
        let lang = self.display.language;
        let translation = self.metadata.episode(id, ep);
        let summary = translation
            .map(|v| v.summary.as_str())
            .filter(|v| !v.is_empty())
            .or_else(|| self.scene.as_ref().map(|s| s.summary.as_str()))
            .unwrap_or("");
        let name = translation
            .map(|v| v.title.as_str())
            .filter(|v| !v.is_empty())
            .unwrap_or(&ep.title);
        let mut card = column![].spacing(8);
        if !self.library.hide_art {
            let height = (self.window.height - 270.).clamp(80., 297.);
            let photo: Ui = if let Some(img) = self.scene.as_ref().and_then(|s| s.image.clone()) {
                image(img)
                    .width(528)
                    .height(height)
                    .content_fit(ContentFit::Cover)
                    .border_radius(10)
                    .into()
            } else {
                self.landscape(id, 528., height)
            };
            card = card.push(photo);
        }
        let header = row![
            column![
                button(
                    text(single_line(
                        &format!("{}, {}", show.name, ep.code()),
                        467.,
                        13.,
                        BODY
                    ))
                    .size(13)
                    .wrapping(text::Wrapping::None)
                )
                .padding(0)
                .style(|t, s| paint(t, CLEAR, s))
                .on_press(Msg::Select(id)),
                title(&single_line(name, 464., 23., DISPLAY))
                    .size(23)
                    .wrapping(text::Wrapping::None)
            ]
            .spacing(4)
            .width(Fill),
            self.inspector_icon(
                "close-episode",
                "Close",
                "M6 6L18 18M6 18L18 6",
                Msg::ClosePreview
            )
        ];
        let mut content = column![header].spacing(8);
        let mut facts = Vec::new();
        if let Some(date) = ep.airs.map(|t| t.with_timezone(&Local)) {
            facts.push(format!(
                "{}  ·  {}",
                lang.day(date.date_naive(), true),
                date.format("%H:%M")
            ));
        }
        if let Some(n) = self
            .metadata
            .runtime(id)
            .or_else(|| self.metadata.details(id).and_then(|d| d.runtime))
        {
            facts.push(format!("{n} min"));
        }
        if !facts.is_empty() {
            content = content.push(note(facts.join("  ·  ")).size(13))
        }
        if !summary.is_empty() {
            content = content.push(
                scroll_area(text(summary).size(15).line_height(iced::Pixels(22.))).height(88),
            );
        }
        let mut controls = row![
            action(
                lang.label(if ep.marks.watched_at.is_some() {
                    "Mark unwatched"
                } else {
                    "Mark watched"
                }),
                Some(Msg::Toggle(id, eid, Toggle::Watched)),
                FIRE
            )
            .padding([7, 14]),
            ghost("Show details", Msg::Select(id)).padding([7, 8]),
            self.inspector_icon(
                "episode-download",
                "Find torrent",
                DL,
                msg(Service::Find(id, integrations::Scope::Episode(eid)))
            )
        ]
        .spacing(8)
        .align_y(Center);
        if self.scene.as_ref().is_some_and(|s| s.url.is_some()) {
            controls = controls.push(space().width(Fill)).push(
                button(note("TVmaze  ·  CC BY-SA").size(12))
                    .padding([6, 2])
                    .on_press(Msg::OpenEpisode)
                    .style(|t, s| paint(t, CLEAR, s)),
            )
        }
        content = content.push(controls);
        let panel = container(card.push(content.padding(4)))
            .padding(16)
            .width(560)
            .style(move |_| {
                bg(p.sheet)
                    .border(iced::border::rounded(24).width(1).color(p.line))
                    .shadow(iced::Shadow {
                        color: Color::BLACK.scale_alpha(0.18),
                        blur_radius: 38.,
                        offset: iced::Vector::new(0., 10.),
                    })
            });
        Some(
            stack![
                opaque(
                    mouse_area(
                        container(space().width(Fill).height(Fill)).style(move |_| bg(
                            Color::BLACK.scale_alpha(if p.dark { 0.57 } else { 0.26 })
                        ))
                    )
                    .on_press(Msg::ClosePreview)
                ),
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
        let lang = self.display.language;
        let width = self.window.width
            - if self.has_drawer() && self.day.is_none() {
                INSPECTOR
            } else {
                0.
            };
        let compact = width < 720.;
        let text_width = width - if compact { 192. } else { 344. };
        let mut rows = column![]
            .spacing(4)
            .padding([8, if compact { 16 } else { 32 }]);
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
                let photo: Ui = if self.library.hide_art {
                    space().into()
                } else if let Some(handle) = self.cached_cover(show.id) {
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
                let days = (self.today - date).num_days();
                let air = match (lang, days) {
                    (_, 0) => lang.label("Today").to_owned(),
                    (Language::English, 1) => "Yesterday".to_owned(),
                    (Language::English, 2..=30) => format!("{days} days ago"),
                    _ => lang.date(date),
                };
                let episode = self
                    .metadata
                    .episode(show.id, ep)
                    .map(|v| v.title.as_str())
                    .filter(|v| !v.is_empty())
                    .unwrap_or(&ep.title);
                let caption = format!("{}, {episode}", ep.code());
                let mut entry = row![
                    photo,
                    column![
                        text(single_line(&show.name, text_width, 15., SEMIBOLD))
                            .font(SEMIBOLD)
                            .size(15)
                            .wrapping(text::Wrapping::None),
                        note(single_line(&caption, text_width, 13., BODY))
                            .size(13)
                            .wrapping(text::Wrapping::None)
                    ]
                    .spacing(4)
                    .width(Fill)
                ]
                .spacing(if compact { 10 } else { 16 })
                .align_y(Center);
                if !compact {
                    entry = entry.push(note(air).size(13));
                }
                let entry = entry.push(gallery::progress_ring(seen, n)).push(
                    container(
                        icon(if selected {
                            "M5 12L10 17L20 7"
                        } else {
                            "M21 12A9 9 0 1 1 3 12A9 9 0 0 1 21 12"
                        })
                        .width(if selected { 15 } else { 23 })
                        .height(if selected { 15 } else { 23 })
                        .style(move |_, _| svg::Style {
                            color: Some(if selected { p.paper } else { p.muted }),
                        }),
                    )
                    .center(20)
                    .style(move |_| {
                        bg(if selected { p.ink } else { Color::TRANSPARENT })
                            .border(iced::border::rounded(99))
                    }),
                );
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
        let mut controls = row![].spacing(8).align_y(Center);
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
