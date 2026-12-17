use super::*;
use crate::integrations::Scope;
use iced::widget::column;
// A single raised surface keeps the calendar and the inspector usable together.
fn hairline<'a>() -> Ui<'a> {
    container(space().height(1).width(Fill))
        .style(|t| bg(Colors::of(t).ink.scale_alpha(0.095)))
        .into()
}

fn quiet(t: &Theme, state: button::Status) -> button::Style {
    let p = Colors::of(t);
    let fill = match state {
        button::Status::Hovered => p.ink.scale_alpha(0.08),
        button::Status::Pressed => p.ink.scale_alpha(0.15),
        _ => Color::TRANSPARENT,
    };
    button::Style {
        text_color: p.ink,
        border: iced::border::rounded(8),
        ..Default::default()
    }
    .with_background(fill)
}

impl App {
    pub(super) fn inspector(&self) -> Ui<'_> {
        let p = self.colors();
        let card = container(self.drawer())
            .id("inspector")
            .width(Fill)
            .height(Fill)
            .padding(
                iced::Padding::default()
                    .left(18)
                    .right(8)
                    .top(16)
                    .bottom(12),
            )
            .style(move |_| {
                bg(if p.dark { p.sheet } else { p.card })
                    .border(
                        iced::border::rounded(20)
                            .width(1)
                            .color(p.ink.scale_alpha(0.10)),
                    )
                    .shadow(iced::Shadow {
                        color: Color::BLACK.scale_alpha(if p.dark { 0.26 } else { 0.055 }),
                        offset: iced::Vector::new(0., 4.),
                        blur_radius: 14.,
                    })
            });
        container(card)
            .width(INSPECTOR)
            .height(Fill)
            .padding(iced::Padding::default().right(16).top(8).bottom(16))
            .into()
    }

    pub(super) fn inspector_icon<'a>(
        &self,
        id: impl Into<iced::widget::Id>,
        label: &'static str,
        path: &str,
        event: Msg,
    ) -> Ui<'a> {
        let control = button(container(icon(path).width(16).height(16)).center(30).id(id))
            .padding(0)
            .on_press(event)
            .style(quiet);
        self.hint(control, label.into())
    }

    pub(super) fn details<'a>(&self, show: &'a Show, ep: &'a Episode) -> Ui<'a> {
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
                if self.selection == Some(show.id) {
                    format!("{}  {}", lang.date(d.date_naive()), d.format("%H:%M"))
                } else {
                    d.format("%H:%M").to_string()
                }
            })
            .unwrap_or_else(|| lang.label("Time unknown").to_string());
        let p = self.colors();
        let toggle = |label: &'static str, active: bool, kind| {
            let tint = if active { p.ink } else { p.muted };
            let symbol = if active {
                "M21 12A9 9 0 1 1 3 12A9 9 0 0 1 21 12M8 12L11 15L16 9"
            } else {
                "M21 12A9 9 0 1 1 3 12A9 9 0 0 1 21 12"
            };
            let mark = icon(symbol)
                .width(15)
                .height(15)
                .style(move |_, _| svg::Style { color: Some(tint) });
            button(
                row![
                    mark,
                    text(label)
                        .size(12)
                        .color(tint)
                        .font(BODY)
                        .shaping(text::Shaping::Auto)
                ]
                .align_y(Center)
                .spacing(4),
            )
            .padding([6, 4])
            .on_press(Msg::Toggle(show.id, ep.id, kind))
            .style(quiet)
        };
        let mut item = column![].spacing(4).width(Fill);
        let in_series = self.selection == Some(show.id);
        let heading = if in_series { ep_name } else { &show.name };
        let full = if heading.is_empty() {
            ep.code()
        } else {
            heading.to_string()
        };
        let label = text(single_line(&full, 318., 15., SEMIBOLD))
            .font(SEMIBOLD)
            .size(15)
            .shaping(text::Shaping::Auto)
            .width(Fill)
            .wrapping(text::Wrapping::None);
        let heading: Ui = if in_series {
            label.into()
        } else {
            button(label)
                .padding(0)
                .width(Fill)
                .style(quiet)
                .on_press(Msg::Select(show.id))
                .into()
        };
        item = item.push(self.hint(heading, full));
        if !in_series && !ep_name.is_empty() {
            item = item.push(
                self.hint(
                    note(single_line(ep_name, 318., 13., BODY))
                        .size(13)
                        .shaping(text::Shaping::Auto)
                        .wrapping(text::Wrapping::None),
                    ep_name.to_owned(),
                ),
            );
        }
        item = item.push(
            row![
                meta(ep.code()),
                note(air).size(12.5).shaping(text::Shaping::Auto)
            ]
            .spacing(12)
            .align_y(Center),
        );
        if in_series
            && self.expanded_show
            && let Some(translated) = translation
            && !translated.summary.is_empty()
        {
            item = item.push(note(&translated.summary).shaping(text::Shaping::Advanced));
        }
        let controls = row![
            toggle(
                lang.label("Watched"),
                ep.marks.watched_at.is_some(),
                Toggle::Watched
            ),
            toggle(
                lang.label("Downloaded"),
                ep.marks.downloaded,
                Toggle::Downloaded
            ),
            space().width(Fill),
            self.inspector_icon(
                format!("play-{}-{}", show.id, ep.id),
                lang.label("Playback & subtitles"),
                "M6 4L20 12L6 20Z",
                Msg::Media(Box::new(media::Event::Open(show.id, ep.id)))
            ),
            self.inspector_icon(
                format!("link-{}-{}", show.id, ep.id),
                "Find torrents for this episode",
                DL,
                msg(Service::Find(show.id, Scope::Episode(ep.id)))
            )
        ]
        .spacing(4)
        .align_y(Center);
        item.push(controls).into()
    }

    fn card_header<'a>(&self, selected: Option<&Show>, heading: String) -> Ui<'a> {
        let lang = self.display.language;
        let mut header = row![].spacing(11).width(Fill);
        if let Some(show) = selected
            && !self.library.hide_art
            && let Some(poster) = self
                .posters
                .get(&show.id)
                .cloned()
                .or_else(|| self.cached_cover(show.id))
        {
            header = header.push(
                image(poster)
                    .width(48)
                    .height(70)
                    .content_fit(ContentFit::Cover)
                    .border_radius(7),
            );
        }
        let title = text(truncate(&heading, 54))
            .font(DISPLAY)
            .size(19)
            .shaping(text::Shaping::Advanced)
            .width(Fill);
        let mut label = column![self.hint(title, heading)].spacing(5).width(Fill);
        if let Some(show) = selected {
            let (watched, aired) = self.aired_progress(show, Utc::now());
            let link = button(
                row![
                    text(lang.label(if self.expanded_show {
                        "Hide"
                    } else {
                        "Details"
                    }))
                    .size(13)
                    .font(SEMIBOLD),
                    icon(if self.expanded_show {
                        "M6 15L12 9L18 15"
                    } else {
                        "M6 9L12 15L18 9"
                    })
                    .width(13)
                    .height(13)
                ]
                .align_y(Center)
                .spacing(4),
            )
            .padding([4, 0])
            .style(quiet)
            .on_press(Msg::ExpandShow);
            let mut facts = row![link].spacing(10).align_y(Center);
            if aired > 0 {
                facts = facts.push(note(lang.watched(watched, aired)).size(12));
            }
            label = label.push(facts);
        }
        let close = self.inspector_icon(
            "inspector-close",
            lang.label("Close"),
            "M6 6L18 18M18 6L6 18",
            Msg::ClosePanel,
        );
        header.push(label).push(close).into()
    }

    /// Compact episode rows are shared by the Library page and the calendar
    /// popover. Keep each action a separate target, even at minimum width.
    fn episode_strip<'a>(&'a self, show: &'a Show, ep: &'a Episode, day: bool) -> Ui<'a> {
        let lang = self.display.language;
        let p = self.colors();
        let watched = ep.marks.watched_at.is_some();
        let words = self.metadata.episode(show.id, ep);
        let name = words
            .map(|v| v.title.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&ep.title);
        let name = if name.is_empty() {
            ep.code()
        } else {
            name.to_string()
        };
        let when = ep
            .airs
            .map(|t| {
                let t = t.with_timezone(&Local);
                if day {
                    t.format("%H:%M").to_string()
                } else {
                    format!("{}  {}", lang.day(t.date_naive(), false), t.format("%H:%M"))
                }
            })
            .unwrap_or_else(|| lang.label("Time unknown").to_owned());
        let open = Msg::Preview(show.id, ep.id);
        let picture: Ui = if !self.library.hide_art
            && let Some(path) = self.cached("backdrop", show.id)
        {
            image(path)
                .width(96)
                .height(54)
                .border_radius(9)
                .content_fit(ContentFit::Cover)
                .into()
        } else {
            container(
                icon("M3 6H21V19H3ZM8 2L12 6L16 2").style(move |_, _| svg::Style {
                    color: Some(p.muted),
                }),
            )
            .center_x(96)
            .center_y(54)
            .style(move |_| bg(p.control).border(iced::border::rounded(9)))
            .into()
        };
        let mut labels = row![meta(ep.code())].spacing(8).align_y(Center);
        if day {
            labels = labels.push(
                button(
                    text(single_line(&show.name, 126., 12., BODY))
                        .size(12)
                        .wrapping(text::Wrapping::None)
                        .color(p.muted),
                )
                .padding(0)
                .style(quiet)
                .on_press(Msg::Select(show.id)),
            );
        }
        labels = labels.push(note(when).size(12).wrapping(text::Wrapping::None));
        let label = button(
            text(name.clone())
                .width(Fill)
                .font(SEMIBOLD)
                .size(15)
                .color(if watched { p.muted } else { p.ink })
                .shaping(text::Shaping::Auto)
                .wrapping(text::Wrapping::None),
        )
        .width(Fill)
        .padding(0)
        .style(quiet)
        .clip(true)
        .on_press(open.clone());
        let caption = column![labels, self.hint(label, name)]
            .width(Fill)
            .spacing(5);
        let watched_button = button(
            row![
                icon(if watched {
                    "M21 12A9 9 0 1 1 3 12A9 9 0 0 1 21 12M8 12L11 15L16 9"
                } else {
                    "M21 12A9 9 0 1 1 3 12A9 9 0 0 1 21 12"
                })
                .width(20)
                .height(20)
                .style(move |_, _| svg::Style {
                    color: Some(if watched { p.ink } else { p.muted })
                })
            ]
            .extend(day.then(|| note(lang.label("Watched")).size(12).into()))
            .spacing(3)
            .align_y(Center),
        )
        .style(quiet)
        .padding(5)
        .on_press(Msg::Toggle(show.id, ep.id, Toggle::Watched));
        let mut controls = row![].spacing(2).align_y(Center);
        if !day {
            controls = controls
                .push(self.inspector_icon(
                    format!("play-{}-{}", show.id, ep.id),
                    lang.label("Playback & subtitles"),
                    "M6 4L20 12L6 20Z",
                    Msg::Media(Box::new(media::Event::Open(show.id, ep.id))),
                ))
                .push(self.inspector_icon(
                    format!("downloaded-{}-{}", show.id, ep.id),
                    lang.label("Downloaded"),
                    if ep.marks.downloaded {
                        "M3 4H21V20H3ZM7 12L10 15L17 8"
                    } else {
                        "M3 4H21V20H3Z"
                    },
                    Msg::Toggle(show.id, ep.id, Toggle::Downloaded),
                ));
        }
        controls = controls
            .push(self.inspector_icon(
                format!("link-{}-{}", show.id, ep.id),
                "Find torrents for this episode",
                DL,
                msg(Service::Find(show.id, Scope::Episode(ep.id))),
            ))
            .push(
                self.hint(
                    watched_button,
                    lang.label(if watched {
                        "Mark unwatched"
                    } else {
                        "Mark watched"
                    })
                    .into(),
                ),
            );
        row![
            button(picture).padding(0).style(quiet).on_press(open),
            caption,
            controls
        ]
        .spacing(12)
        .align_y(Center)
        .width(Fill)
        .into()
    }

    pub(super) fn day_popover(&self, date: NaiveDate) -> Ui<'_> {
        let p = self.colors();
        let lang = self.display.language;
        let [entries] = self.filtered_days::<1>(date);
        let watched = entries
            .iter()
            .filter(|(_, ep)| ep.marks.watched_at.is_some())
            .count();
        let now = Utc::now();
        let mark = entries
            .iter()
            .any(|(_, ep)| ep.marks.watched_at.is_none() && ep.airs.is_some_and(|t| t <= now));
        let header = row![
            column![
                title(&lang.day(date, true)).size(16),
                note(lang.watched(watched, entries.len())).size(12)
            ]
            .spacing(5)
            .width(Fill),
            row![].extend(mark.then(|| {
                action(
                    lang.label("Mark all watched"),
                    Some(Msg::MarkDay(date)),
                    FIRE,
                )
                .padding([7, 12])
                .into()
            })),
            self.inspector_icon(
                "inspector-close",
                lang.label("Close"),
                "M6 6L18 18M18 6L6 18",
                Msg::ClosePanel
            )
        ]
        .spacing(8)
        .align_y(Center);
        let mut list = column![].width(Fill).spacing(18);
        if entries.is_empty() {
            list = list.push(note(lang.label("No episodes scheduled.")))
        }
        let available = self.window.height - 48.;
        let width = 488_f32.min(self.window.width - 36.);
        let height = (94. + (entries.len().max(1) as f32) * 72.).min(available - 28.);
        for (show, ep) in entries {
            list = list.push(self.episode_strip(show, ep, true));
        }
        let card = container(
            column![
                header,
                scroll_area(list.padding(iced::Padding::default().right(12)))
                    .id("episodes")
                    .height(Fill)
            ]
            .spacing(20),
        )
        .width(width)
        .height(height)
        .padding([20, 20])
        .style(move |_| {
            bg(p.sheet)
                .border(iced::border::rounded(20).width(1).color(p.line))
                .shadow(iced::Shadow {
                    color: Color::BLACK.scale_alpha(0.22),
                    offset: iced::Vector::new(0., 9.),
                    blur_radius: 30.,
                })
        });
        let origin = tv_time_core::calendar_origin(self.start, self.library.monday_first);
        let offset = (date - origin).num_days();
        let weekday = offset.rem_euclid(7) as f32;
        let cell = (self.window.width - 40.) / 7.;
        let left = if weekday <= 3. {
            20. + (weekday + 1.) * cell + 8.
        } else {
            20. + weekday * cell - width - 8.
        };
        let weeks = if (origin + Days::new(35)).month() == self.start.month() {
            6.
        } else if (origin + Days::new(28)).month() == self.start.month() {
            5.
        } else {
            4.
        };
        let center = if self.week.is_some() {
            available * 0.5
        } else {
            88. + (available - 88.) * (offset.div_euclid(7) as f32 + 0.5) / weeks
        };
        let top = (center - height * 0.5).clamp(12., (available - height - 12.).max(12.));
        let layer = stack![
            opaque(mouse_area(space().width(Fill).height(Fill)).on_press(Msg::ClosePanel)),
            container(opaque(card)).padding(
                iced::Padding::default()
                    .left(left.clamp(16., (self.window.width - width - 16.).max(16.)))
                    .top(top)
            )
        ]
        .width(Fill)
        .height(Fill);
        column![space().height(48), layer].into()
    }

    pub(super) fn show_page<'a>(&'a self, show: &'a Show) -> Ui<'a> {
        let lang = self.display.language;
        let p = self.colors();
        let id = show.id;
        let small = self.window.height < 720. || self.window.width < 980.;
        let margin = if small { 20. } else { 32. };
        let art_width = if small { 104. } else { 164. };
        let art_height = art_width * 1.5;
        let poster: Ui = if !self.library.hide_art
            && let Some(art) = self
                .posters
                .get(&id)
                .cloned()
                .or_else(|| self.cached_cover(id))
        {
            image(art)
                .width(art_width)
                .height(art_height)
                .content_fit(ContentFit::Cover)
                .border_radius(20)
                .into()
        } else {
            skeleton(art_width, art_height, 20.)
        };
        let back = button(
            container(
                row![
                    icon("M15 5L8 12L15 19").width(15).height(15),
                    text("Back").font(SEMIBOLD).size(13)
                ]
                .align_y(Center)
                .spacing(5),
            )
            .id("inspector-close")
            .padding([7, 12])
            .style(glass::surface),
        )
        .on_press(Msg::ClosePanel)
        .padding(0)
        .style(quiet);
        let seasons = show
            .episodes
            .iter()
            .map(|e| e.season)
            .collect::<std::collections::BTreeSet<_>>();
        let now = Utc::now();
        let visible: Vec<_> = show
            .episodes
            .iter()
            .filter(|e| {
                self.season.is_none_or(|s| e.season == s)
                    && (!e.special || self.library.includes_specials(id) || self.season == Some(0))
            })
            .collect();
        let next = visible
            .iter()
            .copied()
            .find(|ep| ep.airs.is_some_and(|t| t <= now) && ep.marks.watched_at.is_none());
        let (watched, total) = self.aired_progress(show, now);
        let detail = self.metadata.details(id);
        let facts = detail
            .map(|d| d.facts.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| lang.episodes(show.episodes.len()));
        let mut hero = column![
            note(facts).size(13),
            title(&show.name)
                .size(if small { 24 } else { 30 })
                .shaping(text::Shaping::Auto)
        ]
        .spacing(if small { 6 } else { 10 });
        if let Some(detail) = detail
            && !detail.summary.is_empty()
        {
            hero = hero.push(
                scroll_area(note(&detail.summary).size(15).shaping(text::Shaping::Auto))
                    .height(if small { 40 } else { 78 }),
            );
        } else if self.metadata.loading {
            hero = hero.push(column![skeleton(Fill, 10, 6.), skeleton(230, 10, 6.)].spacing(9));
        }
        let mut actions = row![].spacing(10).align_y(Center);
        if let Some(ep) = next {
            actions = actions.push(
                action(
                    &format!("Mark {} watched", ep.code()),
                    Some(Msg::Toggle(id, ep.id, Toggle::Watched)),
                    FIRE,
                )
                .padding([8, 14]),
            );
        } else if total > 0 && watched == total {
            actions = actions.push(note(lang.label("Caught up")));
        }
        let scope = self.season.map_or(Scope::Show, Scope::Season);
        let mut menu = Vec::new();
        if next.is_some() {
            menu.push(if self.season.is_some() {
                "Mark season watched"
            } else {
                "Mark all watched"
            });
        }
        menu.push("Find a file");
        if id < migration::TRAKT_BASE {
            menu.push("Open on TVmaze");
        }
        menu.push("Unfollow");
        actions = actions.push(
            pick_list(menu, None::<&str>, move |choice| match choice {
                "Find a file" => msg(Service::Find(id, scope)),
                "Open on TVmaze" => Msg::OpenShow(id),
                "Unfollow" => Msg::Confirm(true),
                _ => Msg::ConfirmWatch(true),
            })
            .placeholder("Following")
            .text_size(13)
            .padding([8, 12])
            .width(174)
            .style(move |_, state| pick_list::Style {
                text_color: p.ink,
                placeholder_color: p.ink,
                handle_color: p.muted,
                border: iced::border::rounded(99),
                background: if matches!(state, pick_list::Status::Hovered) {
                    p.ink.scale_alpha(0.17)
                } else {
                    p.control
                }
                .into(),
            }),
        );
        if total > 0 {
            actions = actions
                .push(gallery::progress_ring(watched, total))
                .push(note(lang.watched(watched, total)).size(13));
        }
        hero = hero.push(actions);
        let header = row![poster, container(hero).width(Fill).max_width(650)]
            .spacing(if small { 20 } else { 32 })
            .align_y(Center);
        let mut filters = row![].spacing(6).align_y(Center);
        let mut choices = vec![SeasonChoice(None, lang)];
        choices.extend(seasons.iter().map(|&n| SeasonChoice(Some(n), lang)));
        let required = choices
            .iter()
            .map(|c| measure(&c.to_string(), 13., SEMIBOLD) + 34.)
            .sum::<f32>();
        if required < self.window.width - 2. * margin - 220. {
            for choice in choices {
                filters = filters.push(
                    container(glass::segment(
                        &choice.to_string(),
                        self.season == choice.0,
                        Msg::Season(choice.0),
                    ))
                    .style(glass::surface),
                );
            }
        } else {
            filters = filters.push(
                pick_list(choices, Some(SeasonChoice(self.season, lang)), |s| {
                    Msg::Season(s.0)
                })
                .text_size(13)
                .padding([7, 12])
                .style(|t, _| menu_style(t)),
            );
        }
        filters = filters.push(space().width(Fill)).push(
            checkbox(self.unwatched)
                .size(15)
                .text_size(13)
                .label(lang.label("Unwatched"))
                .on_toggle(Msg::Unwatched),
        );
        let mut episodes = column![].width(Fill).spacing(18);
        let mut count = 0;
        for ep in visible
            .iter()
            .filter(|ep| !self.unwatched || ep.marks.watched_at.is_none())
        {
            if count < self.limit {
                episodes = episodes.push(self.episode_strip(show, ep, false));
            }
            count += 1;
        }
        if count == 0 {
            episodes = episodes.push(note(lang.label(if show.episodes.is_empty() {
                "No episodes listed yet."
            } else {
                "No matching episodes."
            })))
        }
        if count > self.limit {
            episodes = episodes.push(ghost(lang.label("Show earlier episodes"), Msg::More));
        }
        let mut about = column![
            row![
                title("About this show").size(16).width(Fill),
                ghost(
                    lang.label(if self.expanded_show {
                        "Hide"
                    } else {
                        "Details"
                    }),
                    Msg::ExpandShow
                )
                .padding([5, 8])
            ]
            .align_y(Center)
        ]
        .spacing(12);
        let mark = if next.is_none() {
            lang.label("Caught up")
        } else if self.season.is_some() {
            lang.label("Mark season watched")
        } else {
            lang.label("Mark all watched")
        };
        let tools: Ui = if self.confirm_watch && next.is_some() {
            row![
                ghost(lang.label("Cancel"), Msg::ConfirmWatch(false)),
                action(
                    lang.label("Mark watched"),
                    Some(Msg::MarkSeason(id, self.season)),
                    FIRE
                )
            ]
            .align_y(Center)
            .spacing(6)
            .into()
        } else {
            row![
                action(mark, next.map(|_| Msg::ConfirmWatch(true)), CONTROL).padding([8, 10]),
                self.top_icon(
                    "show-refresh",
                    lang.label("Refresh"),
                    "M20 11A8 8 0 1 0 19 16M20 4V11H13",
                    false,
                    (!self.pending).then(|| Msg::Load(id, show.name.clone()))
                ),
                self.inspector_icon(
                    "show-download",
                    "Find a file",
                    DL,
                    msg(Service::Find(id, scope))
                )
            ]
            .align_y(Center)
            .spacing(4)
            .into()
        };
        if self.expanded_show || self.confirming {
            about = about.push(self.show_settings(show));
        }
        about = about.push(tools);
        if self.pending {
            about = about.push(skeleton(Fill, 5, 3.));
        }
        let field = |key: &'static str, value: String| {
            column![
                row![
                    note(key).size(13).width(88),
                    text(value)
                        .size(13)
                        .width(Fill)
                        .shaping(text::Shaping::Auto)
                ]
                .spacing(10),
                hairline()
            ]
            .spacing(10)
        };
        about = about.push(field(
            "Seasons",
            seasons.iter().filter(|&&n| n > 0).count().to_string(),
        ));
        if let Some(v) = self.genres.get(id).filter(|v| !v.is_empty()) {
            about = about.push(field("Genres", v.join(", ")))
        }
        if let Some(v) = self.metadata.runtime(id) {
            about = about.push(field("Runtime", format!("{v} min")))
        }
        if let Some(d) = detail
            && !d.title.is_empty()
            && d.title != show.name
        {
            about = about.push(field("Title", d.title.clone()));
        }
        if let Some(d) = detail
            && !d.cast.is_empty()
        {
            about = about.push(field("Cast", d.cast.clone()))
        }
        if id < migration::TRAKT_BASE {
            about = about.push(
                button(note("Open on TVmaze  ·  CC BY-SA").size(12))
                    .on_press(Msg::OpenShow(id))
                    .style(button::text)
                    .padding(0),
            );
        }
        if !self.metadata.detail_status.is_empty() {
            about = about.push(note(&self.metadata.detail_status))
        }
        if !self.metadata.episode_status.is_empty() {
            about = about.push(note(&self.metadata.episode_status))
        }
        let body = row![
            scroll_area(episodes.padding(iced::Padding::default().right(14).bottom(12)))
                .id("episodes")
                .width(iced::Length::FillPortion(58))
                .height(Fill),
            scroll_area(about.padding(iced::Padding::default().right(12).bottom(12)))
                .width(iced::Length::FillPortion(42))
                .height(Fill)
        ]
        .spacing(if small { 18 } else { 48 });
        let panel = column![back, header, filters, body]
            .spacing(if small { 12 } else { 20 })
            .height(Fill);
        container(panel)
            .id("inspector")
            .padding([12., margin])
            .width(Fill)
            .height(Fill)
            .style(move |_| bg(p.paper))
            .into()
    }

    fn show_settings<'a>(&'a self, show: &'a Show) -> Ui<'a> {
        let lang = self.display.language;
        let mut list = column![].width(Fill).spacing(12);
        if self.confirming {
            list = list
                .push(text(lang.label("Remove this show and its history?")).size(14))
                .push(
                    row![
                        ghost(lang.label("Cancel"), Msg::Confirm(false)),
                        button(lang.label("Remove"))
                            .style(button::danger)
                            .on_press(Msg::Remove(show.id))
                    ]
                    .spacing(8)
                    .align_y(Center),
                );
        } else {
            list = list.push(
                row![
                    space().width(Fill),
                    ghost(lang.label("Remove"), Msg::Confirm(true)).padding([7, 12])
                ]
                .align_y(Center),
            );
        }
        let id = show.id;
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
        if show.episodes.iter().any(|e| {
            self.season.is_none_or(|s| s == e.season)
                && (!e.special || self.library.includes_specials(id) || self.season == Some(0))
                && !e.marks.downloaded
                && e.airs.is_some_and(|t| t <= now)
        }) {
            list = list.push(action(
                lang.label("Mark aired as downloaded"),
                Some(Msg::DownloadSeason(id, self.season)),
                CONTROL,
            ));
        }
        list.into()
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
        fn padded(el: Ui<'_>) -> Container<'_, Msg> {
            container(el)
                .padding(iced::Padding::default().right(10))
                .width(Fill)
        }
        let mut content = column![padded(self.card_header(selected, heading))].spacing(12);
        let mut list = column![].spacing(12);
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
            if self.expanded_show {
                let id = show.id;
                list = list.push(self.show_settings(show));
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
            let now = Utc::now();
            let remaining = show
                .episodes
                .iter()
                .filter(|e| {
                    self.season.is_none_or(|n| n == e.season)
                        && (!e.special
                            || self.library.includes_specials(show.id)
                            || self.season == Some(0))
                        && e.marks.watched_at.is_none()
                        && e.airs.is_some_and(|t| t <= now)
                })
                .count();
            let scope = self.season.map_or(Scope::Show, Scope::Season);
            let filters = row![
                pick_list(choices, Some(SeasonChoice(self.season, lang)), |s| {
                    Msg::Season(s.0)
                })
                .text_size(13)
                .padding([7, 9])
                .style(|t, _| menu_style(t)),
                space().width(Fill),
                checkbox(self.unwatched)
                    .size(15)
                    .spacing(6)
                    .text_size(13)
                    .label(lang.label("Unwatched"))
                    .text_shaping(text::Shaping::Auto)
                    .on_toggle(Msg::Unwatched)
            ]
            .align_y(Center)
            .spacing(6);
            content = content.push(padded(filters.into()));
            if self.confirm_watch && remaining > 0 {
                content = content.push(padded(
                    row![
                        note(lang.mark(remaining)).size(13).width(Fill),
                        ghost(lang.label("Cancel"), Msg::ConfirmWatch(false)).padding([6, 7]),
                        action(
                            lang.label("Mark watched"),
                            Some(Msg::MarkSeason(show.id, self.season)),
                            FIRE
                        )
                        .padding([6, 8])
                    ]
                    .align_y(Center)
                    .spacing(4)
                    .into(),
                ));
            } else {
                let mark = if remaining == 0 {
                    lang.label("Caught up")
                } else if self.season.is_some() {
                    lang.label("Mark season watched")
                } else {
                    lang.label("Mark all watched")
                };
                let action_row = row![
                    button(
                        row![
                            icon("M4 12L9 17L20 6").width(15).height(15),
                            text(mark).size(13).font(SEMIBOLD)
                        ]
                        .spacing(5)
                        .align_y(Center)
                    )
                    .padding([6, 4])
                    .style(quiet)
                    .on_press_maybe((remaining > 0).then_some(Msg::ConfirmWatch(true))),
                    space().width(Fill),
                    self.top_icon(
                        "show-refresh",
                        lang.label("Refresh"),
                        "M20 11A8 8 0 1 0 19 16M20 4V11H13",
                        false,
                        (!self.pending).then(|| Msg::Load(show.id, show.name.clone()))
                    ),
                    self.inspector_icon(
                        "show-download",
                        if self.season.is_some() {
                            "Find a season pack"
                        } else {
                            "Find the complete series"
                        },
                        DL,
                        msg(Service::Find(show.id, scope))
                    )
                ]
                .spacing(4)
                .align_y(Center);
                content = content.push(padded(action_row.into()));
            }
            if self.pending {
                content = content.push(skeleton(Fill, 4, 2.));
            }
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
            for (index, ep) in visible.iter().take(self.limit).enumerate() {
                if index > 0 || self.expanded_show {
                    list = list.push(hairline());
                }
                list = list.push(self.details(show, ep));
            }
            if visible.len() > self.limit {
                list = list.push(ghost(lang.label("Show earlier episodes"), Msg::More));
            }
        } else if let Some(date) = self.day {
            let days = self.filtered_days::<1>(date);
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
                list = list.push(note(lang.label("No episodes scheduled.")));
            }
            for (index, (show, ep)) in days[0].iter().enumerate() {
                if index > 0 {
                    list = list.push(hairline());
                }
                list = list.push(self.details(show, ep));
            }
        }
        content
            .push(padded(hairline()))
            .push(
                scroll_area(
                    list.width(Fill)
                        .padding(iced::Padding::default().right(12).bottom(4)),
                )
                .width(Fill)
                .id("episodes")
                .height(Fill),
            )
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

#[cfg(test)]
mod tests {
    use super::*;
    use iced_test::Simulator;

    #[test]
    fn library_show_navigation_and_episode_actions_stay_accessible() {
        let (_profile, mut app) = crate::ui_tests::fixture();
        app.page = Page::Library;
        let _ = app.update(Msg::Select(1));
        for (w, h) in [(820., 590.), (1280., 860.)] {
            app.window = Size::new(w, h);
            for lang in Language::ALL {
                app.display.language = lang;
                for id in [
                    "inspector-close",
                    "show-refresh",
                    "show-download",
                    "link-1-1",
                    "play-1-1",
                    "downloaded-1-1",
                ] {
                    let mut sim = Simulator::with_size(Default::default(), app.window, app.view());
                    let target = iced::widget::Id::new(id);
                    let bounds = sim.find(target.clone()).unwrap().visible_bounds().unwrap();
                    assert!(
                        bounds.width > 12. && bounds.height > 12.,
                        "{lang:?} {id} {bounds:?}"
                    );
                    sim.click(target).unwrap();
                    assert!(sim.into_messages().any(|event|match id{
                        "inspector-close"=>matches!(event,Msg::ClosePanel),
                        "show-refresh"=>matches!(event,Msg::Load(1,_)),
                        "show-download"=>matches!(event,Msg::Service(e) if matches!(*e,Service::Find(1,Scope::Show))),
                        "link-1-1"=>matches!(event,Msg::Service(e) if matches!(*e,Service::Find(1,Scope::Episode(1)))),
                        "play-1-1"=>matches!(event,Msg::Media(_)),
                        _=>matches!(event,Msg::Toggle(1,1,Toggle::Downloaded)),
                    }),"{lang:?} {id}");
                }
            }
        }
    }
}
