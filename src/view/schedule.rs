use super::*;
use iced::widget::column;
const LINE: Color = color!(0xe8e6e3);
fn series(id: u64) -> Color {
    [color!(0x7461b0), color!(0x3d6696), LAGOON, color!(0xa46923)][id as usize % 4]
}
fn event_slots(height: f32, error: bool) -> usize {
    let cell = (height - 208. - if error { 58. } else { 0. }) / 6.;
    ((cell - 38.) / 19.).clamp(1., 10.) as usize
}
impl App {
    pub(crate) fn upcoming(&self) -> Vec<(&Show, &Episode)> {
        let now = Local::now();
        let days = self.library.days::<62, _>(self.today, &Local);
        days.into_iter()
            .flatten()
            .filter(|(_, e)| {
                e.marks.watched_at.is_none()
                    && e.airs
                        .is_some_and(|t| now.date_naive() != self.today || t >= now.to_utc())
            })
            .take(5)
            .collect()
    }
    fn next_panel(&self) -> Ui<'_> {
        let upcoming = self.upcoming();
        let heading = row![
            title("Up next").size(26),
            space().width(Fill),
            meta("LOCAL TIME")
        ]
        .height(44)
        .align_y(Center);
        let mut list = column![].width(Fill).spacing(20);
        let scene = || {
            svg(svg::Handle::from_memory(
                include_bytes!("../../assets/afterglow.svg").as_slice(),
            ))
            .width(Fill)
            .height(174)
            .content_fit(ContentFit::Cover)
        };
        if let Some(&(show, ep)) = upcoming.first() {
            let date = ep.airs.unwrap().with_timezone(&Local);
            let time = if date.date_naive() == self.today {
                format!("TODAY  /  {}", date.format("%H:%M"))
            } else {
                date.format("%b %-d  /  %H:%M").to_string().to_uppercase()
            };
            let banner: Ui = match self
                .cached("backdrop", show.id)
                .filter(|_| !self.library.hide_art)
            {
                Some(p) => image(p)
                    .width(Fill)
                    .height(174)
                    .content_fit(ContentFit::Cover)
                    .border_radius(iced::border::Radius::from(28).bottom(0))
                    .into(),
                None => scene().into(),
            };
            let ticket = column![
                banner,
                column![
                    meta(time),
                    title(&truncate(&show.name, 34)).size(25),
                    note(format!("{}  ·  {}", ep.code(), truncate(&ep.title, 26)))
                ]
                .spacing(6)
                .padding(20)
            ];
            list = list.push(
                button(ticket)
                    .width(Fill)
                    .clip(true)
                    .padding(0)
                    .on_press(Msg::Pick(date.date_naive()))
                    .style(|_, s| button::Style {
                        border: iced::border::rounded(28),
                        ..paint(CARD, INK, s)
                    }),
            );
            if upcoming.len() > 1 {
                list = list.push(title("Coming up").size(22));
                let mut future = column![].padding([4, 14]);
                for (index, (s, e)) in upcoming.iter().copied().skip(1).enumerate() {
                    if index > 0 {
                        future = future
                            .push(container(space().width(Fill).height(1)).style(|_| bg(LINE)))
                    }
                    let local = e.airs.unwrap().with_timezone(&Local);
                    let time = local
                        .format(if local.date_naive() == self.today {
                            "%H:%M"
                        } else {
                            "%b %-d"
                        })
                        .to_string();
                    let bar = container(space().width(4).height(30))
                        .style(move |_| bg(series(s.id)).border(iced::border::rounded(4)));
                    let item = row![
                        bar,
                        column![
                            text(truncate(&s.name, 22)).size(15).font(SEMIBOLD),
                            meta(e.code())
                        ]
                        .spacing(3)
                        .width(Fill),
                        meta(time)
                    ]
                    .spacing(12)
                    .align_y(Center)
                    .height(68);
                    future = future.push(
                        button(item)
                            .padding([0, 5])
                            .on_press(Msg::Pick(local.date_naive()))
                            .style(|_, s| button::Style {
                                border: iced::border::rounded(14),
                                ..paint(CLEAR, INK, s)
                            }),
                    )
                }
                list = list.push(
                    container(future)
                        .width(Fill)
                        .style(|_| bg(CARD).border(iced::border::rounded(28))),
                );
            }
        } else {
            let empty = self.library.shows.is_empty();
            list=list.push(container(column![scene(),column![title(if empty{"Your first show"}else{"No upcoming episodes"}).size(24),note(if empty{"Follow a show to see its next episode here, or bring your library over from Trakt."}else{"Nothing scheduled in the next two months. Open a show in your library to refresh its schedule."}),action("Add a show",Some(Msg::Go(Page::Discover)),CONTROL,INK),ghost(if empty{"Sync & backups"}else{"View library"},Msg::Go(if empty{Page::Connections}else{Page::Library}))].padding(20).spacing(12)]).style(|_|bg(CARD).border(iced::border::rounded(28))));
        }
        column![heading, scroll_area(list).height(Fill)]
            .width(320)
            .spacing(24)
            .into()
    }
    pub(super) fn calendar(&self) -> Ui<'_> {
        let origin = airlume_core::calendar_origin(self.start, self.library.monday_first);
        let days = self.library.days::<42, _>(origin, &Local);
        let total: usize = days
            .iter()
            .enumerate()
            .filter(|(i, _)| (origin + Days::new(*i as u64)).month() == self.start.month())
            .map(|(_, e)| e.len())
            .sum();
        let side = !self.has_drawer() && self.window.width >= 1100.;
        let compact = self.window.height < 710. || self.window.width < 980.;
        let x = if compact { 20. } else { 32. };
        let wide = self.window.width
            - x * 2.
            - if self.has_drawer() {
                360.
            } else if side {
                348.
            } else {
                0.
            };
        let mut header = row![
            button(
                row![
                    title(&self.start.format("%B %Y").to_string()).size(if wide < 550. {
                        22
                    } else {
                        32
                    }),
                    icon("M6 9L12 15L18 9", "#1a1817")
                ]
                .spacing(10)
                .align_y(Center)
            )
            .padding(0)
            .on_press(Msg::ChooseMonth)
            .style(|_, _| paint(CLEAR, INK, button::Status::Active))
        ]
        .spacing(12)
        .height(44)
        .align_y(Center);
        if wide > 570. {
            header = header.push(meta(format!(
                "{total} episode{}",
                if total == 1 { "" } else { "s" }
            )))
        }
        let arrows = row![
            tool("Previous month", "M15 6L9 12L15 18", Msg::Month(-1), false),
            tool("Next month", "M9 6L15 12L9 18", Msg::Month(1), false)
        ];
        header = header.push(space().width(Fill));
        if !side && self.library.shows.is_empty() && wide > 520. {
            header = header.push(action(
                "Add a show",
                Some(Msg::Go(Page::Discover)),
                FIRE,
                CARD,
            ))
        }
        if wide > 395. {
            header = header.push(action("Today", Some(Msg::Month(0)), CARD, INK))
        }
        header =
            header.push(container(arrows).style(|_| bg(CARD).border(iced::border::rounded(24))));
        let mut labels = row![].height(if compact { 32 } else { 46 }).align_y(Center);
        for i in 0..7 {
            labels = labels.push(
                container(meta(
                    (origin + Days::new(i))
                        .format("%a")
                        .to_string()
                        .to_uppercase(),
                ))
                .width(Fill)
                .padding([0, if wide < 630. { 7 } else { 15 }]),
            )
        }
        let mut month =
            column![
                container(labels).style(|_| bg(CARD).border(iced::border::rounded(
                    iced::border::Radius::from(28).bottom(0)
                )))
            ]
            .spacing(1)
            .height(Fill);
        let slots = event_slots(self.window.height, self.error.is_some());
        for w in 0..6 {
            let mut week = row![].spacing(1).height(Fill);
            for i in 0..7 {
                let index = w * 7 + i;
                let date = origin + Days::new(index as u64);
                let today = date == self.today;
                let selected = self.day == Some(date);
                let entries = &days[index];
                let compact_cell = wide < 680. || slots == 1;
                let num = container(text(date.day().to_string()).size(14).font(SEMIBOLD).color(
                    if today {
                        CARD
                    } else if date.month() != self.start.month() {
                        MUTED
                    } else {
                        INK
                    },
                ))
                .center(if compact_cell { 22 } else { 26 })
                .style(move |_| {
                    bg(if today { FIRE } else { CLEAR }).border(iced::border::rounded(20))
                });
                let mut content = column![num]
                    .spacing(if compact_cell { 1 } else { 3 })
                    .width(Fill)
                    .height(Fill);
                let visible = if wide < 520. {
                    0
                } else if entries.len() > slots {
                    slots - 1
                } else {
                    slots
                };
                for (show, ep) in entries.iter().copied().take(visible) {
                    let watched = ep.marks.watched_at.is_some();
                    let mark: Ui = if watched {
                        svg(svg::Handle::from_memory(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="none" stroke="#6b655f" stroke-width="2" d="M1 8L6 13L15 3"/></svg>"##.as_slice())).width(10).height(10).into()
                    } else {
                        container(space().width(6).height(6))
                            .style(move |_| bg(series(show.id)).border(iced::border::rounded(6)))
                            .into()
                    };
                    let label = truncate(&show.name, ((wide / 7. - 28.) / 6.6).max(3.) as usize);
                    content = content.push(
                        row![
                            mark,
                            text(label)
                                .size(12)
                                .color(if watched {
                                    MUTED
                                } else if ep.marks.downloaded {
                                    LAGOON
                                } else {
                                    INK
                                })
                                .wrapping(text::Wrapping::None)
                        ]
                        .spacing(5)
                        .align_y(Center)
                        .padding([0, 2]),
                    );
                }
                if entries.len() > visible {
                    let count = entries.len() - visible;
                    let caption = if wide < 520. {
                        format!("+{count}")
                    } else if visible == 0 {
                        format!("{count} episode{}", if count == 1 { "" } else { "s" })
                    } else {
                        format!("+{count} more")
                    };
                    content = content.push(
                        text(caption)
                            .size(12)
                            .color(MUTED)
                            .wrapping(text::Wrapping::None),
                    );
                }
                let base = if selected {
                    CONTROL
                } else if today {
                    color!(0xfbeae2)
                } else {
                    CARD
                };
                week = week.push(
                    button(content)
                        .width(Fill)
                        .height(Fill)
                        .clip(true)
                        .padding(if compact_cell { 5 } else { 9 })
                        .on_press(Msg::Pick(date))
                        .style(move |_, s| button::Style {
                            border: iced::border::rounded(
                                iced::border::Radius::from(0)
                                    .bottom_left(if index == 35 { 26 } else { 0 })
                                    .bottom_right(if index == 41 { 26 } else { 0 }),
                            ),
                            ..paint(
                                base,
                                INK,
                                if s == button::Status::Pressed {
                                    button::Status::Hovered
                                } else {
                                    s
                                },
                            )
                        }),
                );
            }
            month = month.push(week)
        }
        let card = container(month)
            .height(Fill)
            .width(Fill)
            .style(|_| bg(LINE).border(iced::border::rounded(28)));
        let mut body = row![
            column![header, card]
                .spacing(if compact { 12 } else { 24 })
                .width(Fill)
        ]
        .spacing(28);
        if side {
            body = body.push(self.next_panel())
        }
        body.padding(iced::Padding {
            top: if compact { 6. } else { 16. },
            left: x,
            right: if self.has_drawer() { 16. } else { x },
            bottom: if compact { 16. } else { 28. },
        })
        .height(Fill)
        .width(Fill)
        .into()
    }
}
#[test]
fn overflow_stays_accessible() {
    assert_eq!(event_slots(590., true), 1);
    assert!(event_slots(740., false) >= 2);
    assert!(event_slots(1100., false) > event_slots(740., false));
    assert_eq!(truncate("きょうは晴れ", 4), "きょう…");
}
