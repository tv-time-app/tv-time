//! Month and week share one local-time projection and the same day inspector.
use super::*;
use iced::widget::column;

struct Listing<'a> {
    show: &'a Show,
    first: &'a Episode,
    count: usize,
    watched: bool,
    downloaded: bool,
}
fn listings<'a>(entries: &[(&'a Show, &'a Episode)], group: bool) -> Vec<Listing<'a>> {
    let mut out: Vec<Listing> = vec![];
    let mut ids = std::collections::HashMap::<u64, usize>::new();
    for &(show, e) in entries {
        if group && let Some(&i) = ids.get(&show.id) {
            let g = &mut out[i];
            g.count += 1;
            g.watched &= e.marks.watched_at.is_some();
            g.downloaded &= e.marks.downloaded;
        } else {
            ids.insert(show.id, out.len());
            out.push(Listing {
                show,
                first: e,
                count: 1,
                watched: e.marks.watched_at.is_some(),
                downloaded: e.marks.downloaded,
            });
        }
    }
    out
}
fn week_origin(day: NaiveDate, monday: bool) -> NaiveDate {
    let offset = if monday {
        day.weekday().num_days_from_monday()
    } else {
        day.weekday().num_days_from_sunday()
    };
    day - Days::new(u64::from(offset))
}
fn event_slots(height: f32, weeks: usize, error: bool) -> usize {
    let cell = (height - 166. - if error { 56. } else { 0. }) / weeks as f32;
    ((cell - 35.) / 22.).clamp(1., 14.) as usize
}
impl App {
    fn listing<'a>(&self, line: &Listing<'a>, date: NaiveDate, width: f32, weekly: bool) -> Ui<'a> {
        let lang = self.display.language;
        let p = self.colors();
        let show = line.show;
        let ep = line.first;
        let complete = line.downloaded && self.display.show_downloads;
        let checked = line.watched;
        let air = ep.airs.unwrap().with_timezone(&Local);
        let suffix = if line.count > 1 {
            format!("×{}", line.count)
        } else if self.display.codes && width >= 142. && !weekly {
            ep.code()
        } else {
            String::new()
        };
        let space_used = if suffix.is_empty() {
            0.
        } else {
            suffix.len() as f32 * 6.6 + 5.
        };
        let name = truncate(
            &show.name,
            ((width - 34. - space_used) / 6.5).max(4.) as usize,
        );
        let fg = if checked {
            p.ink.scale_alpha(0.84)
        } else if complete {
            p.lagoon
        } else {
            p.ink
        };
        let row_text = row![
            text(name)
                .width(Fill)
                .font(SEMIBOLD)
                .size(12)
                .wrapping(text::Wrapping::None),
            text(suffix).font(MONO).size(10).color(fg.scale_alpha(0.9))
        ]
        .align_y(Center)
        .spacing(3);
        let mut info = column![row_text].spacing(4);
        if weekly {
            info = info.push(
                text(truncate(&ep.title, ((width - 24.) / 6.8).max(4.) as usize))
                    .size(12)
                    .wrapping(text::Wrapping::None),
            );
            info = info.push(meta(if self.display.codes && width >= 121. {
                format!("{}  {}", ep.code(), air.format("%H:%M"))
            } else {
                air.format("%H:%M").to_string()
            }));
        }
        let region = button(info)
            .width(Fill)
            .padding([if weekly { 8 } else { 2 }, 5])
            .clip(true)
            .on_press(Msg::Pick(date))
            .style(move |_, s| {
                button::Style {
                    text_color: fg,
                    border: iced::border::rounded(6),
                    ..Default::default()
                }
                .with_background(if s == button::Status::Hovered {
                    p.ink.scale_alpha(0.1)
                } else {
                    Color::TRANSPARENT
                })
            });
        let mut strip = row![region].align_y(Center);
        if line.count == 1 && width >= 90. {
            let path = if checked {
                "M4 12L9 17L20 6"
            } else {
                "M21 12A9 9 0 1 1 3 12A9 9 0 0 1 21 12"
            };
            let mark = icon(path)
                .width(14)
                .height(14)
                .style(move |_, _| svg::Style {
                    color: Some(if checked {
                        p.lagoon
                    } else {
                        p.muted.scale_alpha(0.76)
                    }),
                });
            strip = strip.push(tooltip(
                button(mark)
                    .padding(3)
                    .on_press(Msg::Toggle(show.id, ep.id, Toggle::Watched))
                    .style(|t, s| paint(t, CLEAR, s)),
                text(if checked {
                    lang.label("Mark unwatched")
                } else {
                    lang.label("Mark watched")
                })
                .size(12),
                tooltip::Position::Top,
            ));
        }
        let fill = if checked {
            p.ink.scale_alpha(0.048)
        } else if complete {
            p.ink.scale_alpha(0.18)
        } else {
            p.ink.scale_alpha(0.095)
        };
        let details = format!(
            "{}   ·   {}   ·   {}",
            show.name,
            ep.code(),
            air.format("%H:%M")
        );
        tooltip(
            container(strip)
                .width(Fill)
                .style(move |_| bg(fill).border(iced::border::rounded(6))),
            container(text(details).size(13))
                .padding(8)
                .style(move |_| bg(p.card).border(iced::border::rounded(10))),
            tooltip::Position::Top,
        )
        .gap(4)
        .into()
    }
    pub(super) fn calendar(&self) -> Ui<'_> {
        let lang = self.display.language;
        let p = self.colors();
        let weekly = self.week.is_some();
        let origin = self
            .week
            .map(|d| week_origin(d, self.library.monday_first))
            .unwrap_or_else(|| {
                tv_time_core::calendar_origin(self.start, self.library.monday_first)
            });
        let days = self.library.days::<42, _>(origin, &Local);
        let wide = self.window.width - 40. - if self.has_drawer() { INSPECTOR } else { 0. };
        let cell_width = wide / 7. - 10.;
        let narrow = wide < 570.;
        let compact = self.window.height < 710. || narrow;
        let label = if weekly {
            lang.week(origin)
        } else {
            lang.month(self.start)
        };
        let prev = tool(
            if weekly {
                lang.label("Previous week")
            } else {
                lang.label("Previous month")
            },
            "M15 6L9 12L15 18",
            Msg::Month(-1),
        );
        let next = tool(
            if weekly {
                lang.label("Next week")
            } else {
                lang.label("Next month")
            },
            "M9 6L15 12L9 18",
            Msg::Month(1),
        );
        let picker = button(
            row![
                title(&label).size(if narrow {
                    17
                } else if compact {
                    23
                } else {
                    30
                }),
                icon("M6 9L12 15L18 9").width(14).height(14)
            ]
            .align_y(Center)
            .spacing(7),
        )
        .padding([4, 5])
        .on_press(Msg::ChooseMonth)
        .style(|t, s| paint(t, CLEAR, s));
        let segment = |name, active: bool| {
            button(
                container(text(lang.label(name)).size(13).font(SEMIBOLD))
                    .center_x(70)
                    .center_y(28),
            )
            .padding(0)
            .on_press_maybe((!active).then_some(Msg::SwitchWeek))
            .style(move |_, status| {
                let fill = if active {
                    p.card
                } else if status == button::Status::Hovered {
                    p.line
                } else {
                    Color::TRANSPARENT
                };
                button::Style {
                    text_color: if active { p.ink } else { p.muted },
                    border: iced::border::rounded(8),
                    ..Default::default()
                }
                .with_background(fill)
            })
        };
        let switch = container(row![segment("Month", !weekly), segment("Week", weekly)])
            .padding(3)
            .style(move |_| bg(p.ink.scale_alpha(0.075)).border(iced::border::rounded(11)));
        let today = ghost(lang.label("Today"), Msg::MonthHome).padding([8, 9]);
        let navigation = row![prev, today, next].align_y(Center);
        let bar = if narrow {
            row![picker, space().width(Fill), navigation]
        } else {
            row![
                container(picker).width(Fill),
                switch,
                container(navigation).align_right(Fill)
            ]
            .spacing(8)
        }
        .align_y(Center)
        .height(if compact { 48 } else { 62 });
        let mut labels = row![];
        for i in 0..7 {
            let date = origin + Days::new(i);
            labels = labels.push(
                container(
                    text(lang.weekday(date))
                        .size(13)
                        .font(SEMIBOLD)
                        .color(p.muted),
                )
                .align_right(Fill)
                .padding([7, 10]),
            );
        }
        let mut month = column![bar, labels].height(Fill).width(Fill);
        // Keep only the weeks that contain a day of the selected month.
        let weeks = if weekly {
            1
        } else if (origin + Days::new(35)).month() == self.start.month() {
            6
        } else if (origin + Days::new(28)).month() == self.start.month() {
            5
        } else {
            4
        };
        let slots = event_slots(self.window.height, weeks, self.error.is_some());
        for w in 0..weeks {
            let mut week = row![].height(Fill);
            for i in 0..7 {
                let idx = w * 7 + i;
                let date = origin + Days::new(idx as u64);
                let today = date == self.today;
                let selected = self.day == Some(date);
                let adjacent = !weekly && date.month() != self.start.month();
                let entries = &days[idx];
                let lines = listings(entries, self.display.group);
                let number = text(date.day().to_string())
                    .font(SEMIBOLD)
                    .size(if compact { 14 } else { 16 })
                    .color(if today {
                        p.paper
                    } else if adjacent {
                        p.muted.scale_alpha(0.68)
                    } else {
                        p.ink
                    });
                let badge = container(number)
                    .center(if compact { 23 } else { 27 })
                    .style(move |_| {
                        if today {
                            bg(p.ink).border(iced::border::rounded(20))
                        } else {
                            container::Style::default()
                        }
                    });
                let date_label = container(badge).align_right(Fill);
                let button = button(date_label)
                    .padding([4, 5])
                    .width(Fill)
                    .height(Fill)
                    .on_press(Msg::Pick(date))
                    .style(move |_, state| {
                        let color = if selected || state == button::Status::Hovered {
                            p.ink.scale_alpha(0.10)
                        } else if today {
                            p.ink.scale_alpha(0.045)
                        } else {
                            Color::TRANSPARENT
                        };
                        button::Style {
                            border: iced::border::rounded(8),
                            ..Default::default()
                        }
                        .with_background(color)
                    });
                let mut cell = stack![button].height(Fill).width(Fill).clip(true);
                let max = if weekly {
                    usize::MAX
                } else if compact {
                    1
                } else {
                    slots
                };
                let visible = if narrow {
                    0
                } else if lines.len() > max {
                    max - 1
                } else {
                    max
                };
                let mut list = column![]
                    .spacing(if weekly { 6 } else { 2 })
                    .padding([4, 3])
                    .width(Fill);
                for line in lines.iter().take(visible) {
                    list = list.push(self.listing(line, date, cell_width, weekly))
                }
                if lines.len() > visible {
                    let count = lines[visible..].iter().map(|l| l.count).sum::<usize>();
                    let caption = if narrow {
                        format!("+{count}")
                    } else if visible == 0 {
                        lang.episodes(count)
                    } else {
                        lang.more(count)
                    };
                    list = list.push(ghost(&caption, Msg::Pick(date)).padding([1, 5]).clip(true));
                }
                if !lines.is_empty() {
                    if weekly && !narrow {
                        cell = cell.push(
                            container(scroll_area(list).height(Fill))
                                .height(Fill)
                                .padding(iced::Padding::default().top(38)),
                        )
                    } else {
                        cell =
                            cell.push(container(list).padding(
                                iced::Padding::default().top(if compact { 26. } else { 31. }),
                            ))
                    }
                }
                week = week.push(cell);
            }
            month = month
                .push(container(space().height(1).width(Fill)).style(move |_| bg(p.line)))
                .push(week);
        }
        if self.library.shows.is_empty() && !narrow {
            month = month.push(
                row![action(
                    lang.label("+  Add a show"),
                    Some(Msg::Go(Page::Discover)),
                    FIRE
                ),]
                .align_y(Center)
                .spacing(6)
                .height(44),
            );
        } else if narrow {
            month = month.push(ghost(
                if weekly {
                    lang.label("Month")
                } else {
                    lang.label("Week")
                },
                Msg::SwitchWeek,
            ));
        }
        month
            .padding(
                iced::Padding::default()
                    .left(if narrow { 8 } else { 20 })
                    .right(if narrow { 8 } else { 20 })
                    .bottom(8),
            )
            .into()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crowded_calendar() {
        assert_eq!(event_slots(590., 6, true), 1);
        assert!(event_slots(860., 6, false) >= 3);
        assert_eq!(truncate("きょうは晴れ", 4), "きょう…");
    }
    #[test]
    fn week_boundaries() {
        let day = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        assert_eq!(
            week_origin(day, true),
            NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()
        );
        assert_eq!(
            week_origin(day, false),
            NaiveDate::from_ymd_opt(2026, 12, 27).unwrap()
        );
    }
}
