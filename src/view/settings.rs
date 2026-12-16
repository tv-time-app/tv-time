use super::*;
use iced::widget::column;
use metadata::{Event as M, msg as metadata_msg};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Home,
    Calendar,
    Data,
    Desktop,
    Sync,
    Downloads,
    About,
}
impl App {
    pub(super) fn preferences(&self, page: Section) -> Ui<'_> {
        let lang = self.display.language;
        let p = self.colors();
        let mut body = column![].width(Fill).spacing(16);
        let sections = [
            (
                Section::Home,
                "Appearance",
                "M12 3A9 9 0 1 0 12 21A9 9 0 1 0 12 3ZM12 3V21M15 5V19M18 7V17",
            ),
            (
                Section::Calendar,
                "Calendar options",
                "M4 5H20V21H4ZM4 10H20M8 3V7M16 3V7M8 14H9M13 14H14M8 17H9",
            ),
            (
                Section::Data,
                "Library & metadata",
                "M4 4V20M9 4V20M14 5L20 19",
            ),
            (Section::Downloads, "Downloads", DL),
            (
                Section::Sync,
                "Sync & backups",
                "M4 10A8 8 0 0 1 18 6L20 9M20 4V9H15M20 14A8 8 0 0 1 6 18L4 15M4 20V15H9",
            ),
            (
                Section::Desktop,
                "Desktop & alerts",
                "M3 4H21V17H3ZM12 17V21M8 21H16",
            ),
            (
                Section::About,
                "About",
                "M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12M12 11V16M12 8V8.1",
            ),
        ];
        let mut rail = column![].spacing(2);
        let mut heading = "";
        for (section, name, path) in sections {
            let active = page == section;
            let label = lang.label(name);
            if active {
                heading = label;
            }
            let label = row![
                icon(path).width(17).height(17),
                text(label)
                    .size(14)
                    .font(if active { SEMIBOLD } else { BODY })
                    .shaping(text::Shaping::Auto)
                    .width(Fill)
            ]
            .spacing(10)
            .align_y(Center);
            rail = rail.push(
                button(label)
                    .width(Fill)
                    .padding([8, 10])
                    .on_press(Msg::Setting(section))
                    .style(move |_, state| {
                        let alpha = match state {
                            button::Status::Pressed => 0.21,
                            _ if active => 0.12,
                            button::Status::Hovered => 0.06,
                            _ => 0.,
                        };
                        button::Style {
                            text_color: p.ink,
                            border: iced::border::rounded(9),
                            ..Default::default()
                        }
                        .with_background(p.ink.scale_alpha(alpha))
                    }),
            );
        }
        let header = row![
            title(heading).size(23).width(Fill),
            ghost(lang.label("Close"), Msg::DismissSettings).padding([10, 8])
        ]
        .align_y(Center);
        let line = || container(space().height(1).width(Fill)).style(move |_| bg(p.line));
        match page {
            Section::Home => {
                let mut modes = row![].spacing(3);
                for (mode, name) in [
                    (Appearance::Light, "Light"),
                    (Appearance::Dark, "Dark"),
                    (Appearance::System, "System"),
                ] {
                    let selected = self.display.appearance == mode;
                    modes = modes.push(
                        button(
                            container(text(lang.label(name)).size(14).font(SEMIBOLD))
                                .center_x(Fill)
                                .center_y(32),
                        )
                        .on_press(Msg::Display(Change::Theme(mode)))
                        .width(Fill)
                        .padding(0)
                        .style(move |_, state| {
                            let base = if selected {
                                p.ink.scale_alpha(0.14)
                            } else if state == button::Status::Hovered {
                                p.line
                            } else {
                                Color::TRANSPARENT
                            };
                            button::Style {
                                text_color: p.ink,
                                border: iced::border::rounded(99),
                                ..Default::default()
                            }
                            .with_background(base)
                        }),
                    );
                }
                let modes = container(modes).padding(3).style(glass::surface);
                let modes = row![
                    note("Theme"),
                    space().width(Fill),
                    container(modes).width(276)
                ]
                .align_y(Center);
                let language = row![
                    text(lang.label("Interface language")).size(15).width(Fill),
                    pick_list(Language::ALL, Some(lang), |v| Msg::Display(
                        Change::Language(v)
                    ))
                    .text_shaping(text::Shaping::Advanced)
                    .padding([8, 12])
                    .style(|t, _| menu_style(t))
                ]
                .align_y(Center)
                .padding([0, 6]);
                body = body.push(modes).push(language).push(line()).push(
                    row![
                        text(lang.label("Show artwork")).size(14).width(Fill),
                        toggler(!self.library.hide_art).on_toggle(Msg::ArtworkEnabled)
                    ]
                    .align_y(Center),
                );
                if !self.library.hide_art {
                    body = body.push(
                        row![
                            text(lang.label("Artwork intensity")).size(14).width(Fill),
                            slider(0..=55, self.display.intensity, |v| Msg::Display(
                                Change::Intensity(v)
                            ))
                            .width(240)
                        ]
                        .align_y(Center),
                    );
                    if self.display.intensity > 0 {
                        body = body.push(
                            row![
                                text(lang.label("Rotate artwork")).size(14).width(Fill),
                                toggler(self.display.rotate)
                                    .on_toggle(|v| Msg::Display(Change::Rotate(v)))
                            ]
                            .align_y(Center),
                        );
                    }
                }
            }
            Section::Calendar => {
                body = body
                    .push(
                        toggler(self.library.monday_first)
                            .label(lang.label("Start weeks on Monday"))
                            .text_size(15)
                            .on_toggle(Msg::Monday),
                    )
                    .push(
                        toggler(self.library.specials)
                            .label(lang.label("Show specials"))
                            .text_size(15)
                            .on_toggle(Msg::Specials),
                    )
                    .push(
                        toggler(self.display.codes)
                            .label(lang.label("Show episode numbers"))
                            .text_size(15)
                            .on_toggle(|v| Msg::Display(Change::Codes(v))),
                    )
                    .push(
                        toggler(self.display.group)
                            .label(lang.label("Group same-day episodes"))
                            .text_size(15)
                            .on_toggle(|v| Msg::Display(Change::Group(v))),
                    )
                    .push(
                        toggler(self.display.show_downloads)
                            .label(lang.label("Highlight downloads"))
                            .text_size(15)
                            .on_toggle(|v| Msg::Display(Change::Downloads(v))),
                    )
                    .push(note(lang.label(
                        "Dates and times follow this device. Arrow keys move through the calendar.",
                    )))
                    .push(action(
                        lang.label("Unwatched this month"),
                        Some(Msg::Backlog),
                        CONTROL,
                    ));
            }
            Section::About => body = body.push(self.about_settings()),
            Section::Desktop => body = body.push(self.desktop_settings()),
            Section::Data => {
                let m = &self.metadata;
                let choice = |order| {
                    Choice(
                        order,
                        lang.label(match order {
                            Order::Name => "Title",
                            Order::Recent => "Last watched",
                            Order::Remaining => "Unwatched",
                            Order::Progress => "Progress",
                        }),
                    )
                };
                let order = pick_list(
                    [
                        Order::Name,
                        Order::Recent,
                        Order::Remaining,
                        Order::Progress,
                    ]
                    .map(choice),
                    Some(choice(self.display.sort)),
                    |order| Msg::Display(Change::Sort(order.0)),
                )
                .text_shaping(text::Shaping::Advanced)
                .text_size(14)
                .padding([9, 12])
                .style(|t, _| menu_style(t));
                body = body
                    .push(
                        row![text(lang.label("Sort by")).width(Fill).size(15), order]
                            .align_y(Center),
                    )
                    .push(
                        row![
                            action(
                                lang.label("Posters"),
                                Some(Msg::Display(Change::List(false))),
                                if self.display.list { CONTROL } else { FIRE }
                            )
                            .width(Fill),
                            action(
                                lang.label("List"),
                                Some(Msg::Display(Change::List(true))),
                                if self.display.list { FIRE } else { CONTROL }
                            )
                            .width(Fill)
                        ]
                        .spacing(6),
                    )
                    .push(line());

                let pairing = lang.label("Watching marks an episode downloaded. Clearing its download also clears its watched status.");
                let translations=lang.label("Translated descriptions use Trakt when available. Original titles remain searchable.");
                body = body
                    .push(
                        toggler(self.library.paired)
                            .label(lang.label("Link watches and downloads"))
                            .text_size(15)
                            .on_toggle(Msg::Pair),
                    )
                    .push(note(pairing))
                    .push(line())
                    .push(
                        toggler(m.auto)
                            .label(lang.label("Refresh every 12 hours"))
                            .text_size(15)
                            .on_toggle(|v| metadata_msg(M::Auto(v))),
                    )
                    .push(action(
                        if m.refreshing {
                            lang.label("Cancel refresh")
                        } else {
                            lang.label("Refresh library")
                        },
                        Some(metadata_msg(M::RefreshAll)),
                        CONTROL,
                    ));
                if m.refreshing {
                    body = body.push(skeleton(Fill, 4, 2.));
                }
                if !m.status.is_empty() {
                    body = body.push(note(&m.status));
                }
                body = body
                    .push(
                        row![
                            text(lang.label("Show language")).size(15).width(Fill),
                            pick_list(metadata::Language::ALL.as_slice(), Some(m.language), |l| {
                                metadata_msg(M::Language(l))
                            })
                            .padding(10)
                            .style(|t, _| menu_style(t))
                        ]
                        .align_y(Center),
                    )
                    .push(note(translations))
                    .push(ghost("TVmaze  ·  CC BY-SA", Msg::Credit));
            }
            Section::Downloads => {
                body = body
                    .push(row![action(lang.label("Open downloads"),Some(Msg::Go(Page::Downloads)),FIRE),
                            ghost("External client",Msg::Go(Page::Transfers))].spacing(10))
                    .push(note("TV Time downloads files directly. Change the folder, speed limits and seeding in Downloads → Options."))
                    .push(line())
                    .push(self.client_fields().spacing(14));
            }
            Section::Sync => body = body.push(self.connections()),
        }
        let pane = scroll_area(container(body).padding(iced::Padding::default().right(10)))
            .id("settings-body")
            .height(Fill)
            .width(Fill);
        let mut right = column![header].spacing(16);
        if let Some(error) = &self.error {
            right = right.push(
                row![
                    text(error).size(13).width(Fill),
                    ghost(lang.label("Dismiss"), Msg::Dismiss)
                ]
                .align_y(Center),
            );
        }
        let panel = row![
            container(rail)
                .width(if lang == Language::English { 219 } else { 237 })
                .padding([16, 8])
                .height(Fill)
                .style(
                    move |_| bg(p.sheet).border(iced::border::rounded(16).width(1).color(p.line))
                ),
            container(right.push(pane))
                .width(Fill)
                .height(Fill)
                .padding(
                    iced::Padding::default()
                        .top(21)
                        .left(24)
                        .right(15)
                        .bottom(22)
                )
        ];
        container(panel)
            .padding(8)
            .id("settings-modal")
            .width((self.window.width - 52.).min(744.))
            .height((self.window.height - 80.).min(400.))
            .style(move |_| container::Style {
                background: Some(p.paper.into()),
                border: iced::border::rounded(22).width(1).color(p.line),
                shadow: iced::Shadow {
                    color: Color::BLACK.scale_alpha(0.25),
                    offset: iced::Vector::new(0., 14.),
                    blur_radius: 40.,
                },
                ..Default::default()
            })
            .into()
    }
}
