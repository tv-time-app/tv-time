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
                if show.episodes.iter().any(|e| {
                    self.season.is_none_or(|s| s == e.season)
                        && (!e.special
                            || self.library.includes_specials(id)
                            || self.season == Some(0))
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
                list = list
                    .push(note(lang.label("No episodes scheduled.")))
                    .push(ghost(lang.label("+  Add a show"), Msg::Go(Page::Discover)));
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
