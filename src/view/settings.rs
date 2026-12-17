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
/// Keep captions and optional explanations together while the trailing
/// control always stays aligned with the right edge of the sheet.
impl App {
    pub(crate) fn setting_row<'a>(
        label: impl Into<String>,
        detail: impl Into<String>,
        control: impl Into<Ui<'a>>,
    ) -> Ui<'a> {
        let detail = detail.into();
        let mut caption = column![text(label.into()).size(13).shaping(text::Shaping::Auto)]
            .spacing(3)
            .width(Fill);
        if !detail.is_empty() {
            caption = caption.push(note(detail).size(12).shaping(text::Shaping::Auto));
        }
        row![caption, control.into()]
            .align_y(Center)
            .width(Fill)
            .spacing(14)
            .into()
    }

    pub(crate) fn setting_rule<'a>() -> Ui<'a> {
        container(space().height(1).width(Fill))
            .style(|t| bg(Colors::of(t).line))
            .into()
    }

    pub(super) fn preferences(&self, page: Section) -> Ui<'_> {
        let lang = self.display.language;
        let p = self.colors();
        let mut body = column![].width(Fill).spacing(12);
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
                icon(path).width(16).height(16),
                text(label)
                    .size(13)
                    .font(if active { SEMIBOLD } else { BODY })
                    .shaping(text::Shaping::Auto)
                    .width(Fill)
            ]
            .spacing(10)
            .align_y(Center);
            rail = rail.push(
                button(label)
                    .width(Fill)
                    .padding([7, 10])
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
            ghost(lang.label("Close"), Msg::DismissSettings).padding([6, 8])
        ]
        .align_y(Center);
        let toggle = |name, value, event: fn(bool) -> Msg| {
            Self::setting_row(
                lang.label(name),
                "",
                toggler(value).size(20).on_toggle(event),
            )
        };
        match page {
            Section::Home => {
                let mut modes = row![].spacing(2);
                for (mode, name) in [
                    (Appearance::Light, "Light"),
                    (Appearance::Dark, "Dark"),
                    (Appearance::System, "System"),
                ] {
                    modes = modes.push(
                        glass::segment(
                            lang.label(name),
                            self.display.appearance == mode,
                            Msg::Display(Change::Theme(mode)),
                        )
                        .width(Fill),
                    );
                }
                body = body
                    .push(Self::setting_row(
                        lang.label("Theme"),
                        "",
                        container(modes).padding(3).width(274).style(glass::surface),
                    ))
                    .push(Self::setting_row(
                        lang.label("Interface language"),
                        "",
                        pick_list(Language::ALL, Some(lang), |v| {
                            Msg::Display(Change::Language(v))
                        })
                        .text_shaping(text::Shaping::Advanced)
                        .text_size(13)
                        .padding([6, 10])
                        .style(|t, _| menu_style(t)),
                    ))
                    .push(Self::setting_rule())
                    .push(toggle(
                        "Show artwork",
                        !self.library.hide_art,
                        Msg::ArtworkEnabled,
                    ));
                if !self.library.hide_art {
                    body = body.push(Self::setting_row(
                        lang.label("Artwork intensity"),
                        "",
                        slider(0..=55, self.display.intensity, |v| {
                            Msg::Display(Change::Intensity(v))
                        })
                        .width(240),
                    ));
                    if self.display.intensity > 0 {
                        body = body.push(toggle("Rotate artwork", self.display.rotate, |v| {
                            Msg::Display(Change::Rotate(v))
                        }));
                    }
                }
            }
            Section::Calendar => {
                body=body
                    .push(toggle("Start weeks on Monday",self.library.monday_first,Msg::Monday))
                    .push(toggle("Show specials",self.library.specials,Msg::Specials))
                    .push(toggle("Show episode numbers",self.display.codes,|v|Msg::Display(Change::Codes(v))))
                    .push(toggle("Group same-day episodes",self.display.group,|v|Msg::Display(Change::Group(v))))
                    .push(toggle("Highlight downloads",self.display.show_downloads,|v|Msg::Display(Change::Downloads(v))))
                    .push(Self::setting_rule())
                    .push(note(lang.label("Dates and times follow this device. Arrow keys move through the calendar.")).size(12))
                    .push(action(lang.label("Unwatched this month"),Some(Msg::Backlog),CONTROL).padding([7,14]));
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
                .text_size(13)
                .padding([6, 10])
                .style(|t, _| menu_style(t));
                let layout = container(row![
                    glass::segment(
                        lang.label("Posters"),
                        !self.display.list,
                        Msg::Display(Change::List(false))
                    ),
                    glass::segment(
                        lang.label("List"),
                        self.display.list,
                        Msg::Display(Change::List(true))
                    )
                ])
                .padding(3)
                .style(glass::surface);
                let pairing = lang.label("Watching marks an episode downloaded. Clearing its download also clears its watched status.");
                let translations=lang.label("Translated descriptions use Trakt when available. Original titles remain searchable.");
                body = body
                    .spacing(9)
                    .push(Self::setting_row(lang.label("Library"), "", layout))
                    .push(Self::setting_row(lang.label("Sort by"), "", order))
                    .push(Self::setting_rule())
                    .push(Self::setting_row(
                        lang.label("Link watches and downloads"),
                        pairing,
                        toggler(self.library.paired).size(20).on_toggle(Msg::Pair),
                    ))
                    .push(Self::setting_rule())
                    .push(toggle("Refresh every 12 hours", m.auto, |v| {
                        metadata_msg(M::Auto(v))
                    }))
                    .push(Self::setting_row(
                        lang.label("Show language"),
                        translations,
                        pick_list(metadata::Language::ALL.as_slice(), Some(m.language), |l| {
                            metadata_msg(M::Language(l))
                        })
                        .text_size(13)
                        .padding([6, 10])
                        .style(|t, _| menu_style(t)),
                    ))
                    .push(
                        row![
                            action(
                                if m.refreshing {
                                    lang.label("Cancel refresh")
                                } else {
                                    lang.label("Refresh library")
                                },
                                Some(metadata_msg(M::RefreshAll)),
                                CONTROL
                            )
                            .padding([7, 14]),
                            space().width(Fill),
                            ghost("TVmaze  ·  CC BY-SA", Msg::Credit).padding([7, 6])
                        ]
                        .align_y(Center),
                    );
                if m.refreshing {
                    body = body.push(skeleton(Fill, 4, 2.));
                }
                if !m.status.is_empty() {
                    body = body.push(note(&m.status).size(12));
                }
            }
            Section::Downloads => {
                body = body.push(
                    row![
                        action(
                            lang.label("Open downloads"),
                            Some(Msg::Go(Page::Downloads)),
                            FIRE
                        )
                        .padding([7, 14]),
                        ghost("External client", Msg::Go(Page::Transfers)).padding([7, 12])
                    ]
                    .spacing(8),
                );
                if let Some(error) = &self.downloads.error {
                    body = body.push(note(error).size(13));
                }
                body = body
                    .push(self.download_options(if lang == Language::English {
                        460.
                    } else {
                        442.
                    }))
                    .push(Self::setting_rule())
                    .push(self.client_fields().spacing(10));
            }
            Section::Sync => body = body.push(self.connections()),
        }
        let pane = scroll_area(container(body).padding(iced::Padding::default().right(10)))
            .id("settings-body")
            .height(Fill)
            .width(Fill);
        let mut right = column![header].spacing(18);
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
                .padding(iced::Padding::default().left(8).right(8).top(34).bottom(8))
                .height(Fill)
                .style(
                    move |_| bg(p.sheet).border(iced::border::rounded(16).width(1).color(p.line))
                ),
            container(right.push(pane))
                .width(Fill)
                .height(Fill)
                .padding(
                    iced::Padding::default()
                        .top(16)
                        .left(24)
                        .right(15)
                        .bottom(16)
                )
        ];
        container(panel)
            .padding(8)
            .id("settings-modal")
            .width((self.window.width - 52.).min(744.))
            .height((self.window.height - 80.).min(
                if matches!(page, Section::Downloads | Section::Sync) {
                    460.
                } else {
                    400.
                },
            ))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downloads::Event as D;
    use iced_test::Simulator;

    #[test]
    fn compact_settings_edit_the_embedded_queue_without_a_client() {
        let (dir, mut app) = crate::ui_tests::fixture();
        app.settings = Some(Section::Downloads);
        app.downloads.folder = dir.path().join("Videos");
        app.downloads.down = "1200".into();
        app.downloads.up = "48".into();
        assert!(!app.services.connected);
        let mut ui = Simulator::with_size(Default::default(), app.window, app.view());
        ui.click("Apply").unwrap();
        let action = ui
            .into_messages()
            .find(|event| matches!(event,Msg::Download(e) if matches!(**e,D::Apply)))
            .unwrap();
        let _ = app.update(action);
        assert_eq!(app.downloads.error, None);
        assert_eq!(app.settings, Some(Section::Downloads));
        drop(app);
        let app = App::with_store(Store::at(dir.path().to_owned()));
        assert_eq!(app.downloads.down, "1200");
        assert_eq!(app.downloads.up, "48");
    }

    #[test]
    fn desktop_sheet_keeps_zoom_controls_and_download_notices_accessible() {
        let (_dir, mut app) = crate::ui_tests::fixture();
        app.settings = Some(Section::Desktop);
        crate::ui_tests::snapshot(&app, "desktop-alerts");
        let mut ui = Simulator::with_size(Default::default(), app.window, app.view());
        ui.find("Notify when downloads finish").unwrap();
        ui.click("+").unwrap();
        assert!(ui.into_messages().any(
            |event| matches!(event, Msg::Desktop(e) if matches!(*e, desktop::Event::Zoom(1)))
        ));
    }
}
