use super::synology::{Action, State, event};
use super::{App, Event, Kind, Language, Msg, Player, message};
use crate::appearance::Colors;
use crate::view::skeleton;
use iced::{
    Alignment::Center,
    Element, Fill, Font, font,
    widget::{
        Column, button, column, container, pick_list, row, scrollable, space, text, text_input,
    },
};

const STRONG: Font = Font {
    weight: font::Weight::Semibold,
    ..Font::with_name("Geist")
};
type Ui<'a> = Element<'a, Msg>;

fn card<'a>(p: Colors, items: Column<'a, Msg>) -> Ui<'a> {
    container(items.spacing(14).width(Fill))
        .padding(22)
        .style(move |_| {
            container::Style::default()
                .background(p.card)
                .border(iced::border::rounded(28))
        })
        .into()
}
fn action<'a>(
    p: Colors,
    label: &'static str,
    event: Event,
    enabled: bool,
    primary: bool,
) -> Ui<'a> {
    button(text(label).size(14).font(STRONG))
        .on_press_maybe(enabled.then(|| message(event)))
        .padding([10, 16])
        .style(move |_, status| {
            let (base, ink) = match status {
                button::Status::Disabled => (p.control, p.muted),
                button::Status::Pressed => (p.ink, p.paper),
                button::Status::Hovered if primary => (p.ink, p.paper),
                button::Status::Hovered => (p.line, p.ink),
                _ if primary => (p.ink, p.paper),
                _ => (p.control, p.ink),
            };
            button::Style {
                border: iced::border::rounded(24),
                text_color: ink,
                ..Default::default()
            }
            .with_background(base)
        })
        .into()
}

impl App {
    pub fn media_view(&self) -> Ui<'_> {
        let p = self.colors();
        let state = &self.media;
        let back = action(p, "Back", Event::Back, true, false);
        let context = state.episode.and_then(|(s, e)| {
            let show = self.library.show(s)?;
            let ep = show.episodes.iter().find(|ep| ep.id == e)?;
            Some((show, ep, state.prefs.as_ref()?))
        });
        let Some((show, ep, prefs)) = context else {
            return container(column![text("Episode unavailable."), back].spacing(16))
                .center(Fill)
                .into();
        };
        let title = self
            .metadata
            .episode(show.id, ep)
            .map(|localized| localized.title.as_str())
            .filter(|title| !title.is_empty())
            .unwrap_or(&ep.title);
        let files = prefs.links.get(&format!("{}-{}", show.id, ep.id));
        let video = files.and_then(|f| f.video.as_deref());
        let sub = files.and_then(|f| f.subtitle.as_deref());
        let idle = state.busy.is_none();
        let heading = row![
            column![
                text(format!("{}   ·   {}", show.name, ep.code()))
                    .size(14)
                    .font(STRONG)
                    .color(p.muted),
                text(title).size(28).font(STRONG)
            ]
            .spacing(4)
            .width(Fill),
            back
        ]
        .align_y(Center)
        .spacing(12);
        let note = move |v: &'static str| text(v).size(14).color(p.muted);
        let menu = move |_: &iced::Theme, _| pick_list::Style {
            background: p.control.into(),
            text_color: p.ink,
            placeholder_color: p.muted,
            handle_color: p.muted,
            border: iced::border::rounded(16),
        };
        let mut playback = column![
            row![
                text("Video").size(17).font(STRONG),
                space().width(Fill),
                action(
                    p,
                    if state.synology.expanded {
                        "Close Synology"
                    } else {
                        "Synology"
                    },
                    event(Action::Toggle),
                    true,
                    false
                ),
                space().width(10),
                pick_list(Player::ALL, Some(prefs.player), |v| message(Event::Player(
                    v
                )))
                .text_size(14)
                .padding([9, 14])
                .style(menu)
            ]
            .align_y(Center)
        ];
        if let Some(path) = video {
            playback = playback.push(
                text(
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                )
                .size(15),
            );
        }
        let mut actions = row![action(
            p,
            if video.is_some() {
                "Change video…"
            } else {
                "Choose video…"
            },
            Event::Choose(Kind::Video),
            idle,
            video.is_none()
        )]
        .spacing(10);
        if video.is_some() {
            actions = actions
                .push(action(p, "Unlink", Event::Unlink(Kind::Video), idle, false))
                .push(space().width(Fill))
                .push(action(p, "Play", Event::Play, idle, true))
        }
        playback = playback.push(actions);

        let mut subs = column![
            row![
                text("Subtitles").size(17).font(STRONG),
                space().width(Fill),
                pick_list(Language::ALL, Some(prefs.language), |v| message(
                    Event::Language(v)
                ))
                .text_size(14)
                .padding([9, 14])
                .style(menu)
            ]
            .align_y(Center)
        ];
        if let Some(path) = sub {
            subs = subs.push(
                text(
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                )
                .size(15),
            );
            if prefs.player == Player::System {
                subs = subs.push(note(if cfg!(target_os = "macos") {
                    "Select VLC or IINA to include this file, or load it in your default player."
                } else {
                    "Select VLC to include this file, or load it in your default player."
                }));
            }
        } else {
            subs = subs.push(note(
                "TV Time looks beside the video for matching subtitles in your preferred language.",
            ));
        }
        let mut choices = row![action(
            p,
            if sub.is_some() {
                "Change file…"
            } else {
                "Choose file…"
            },
            Event::Choose(Kind::Subtitle),
            idle,
            false
        )]
        .spacing(10);
        if sub.is_some() {
            choices = choices
                .push(action(
                    p,
                    "Unlink",
                    Event::Unlink(Kind::Subtitle),
                    idle,
                    false,
                ))
                .push(action(p, "Folder", Event::Folder, idle, false))
        }
        subs = subs.push(choices.push(space().width(Fill)).push(action(
            p,
            if state.expanded {
                "Hide search"
            } else {
                "Find online"
            },
            Event::Online,
            idle,
            false,
        )));
        if state.expanded {
            let ready = idle && !state.key.trim().is_empty() && !state.query.trim().is_empty();
            let input = move |_: &iced::Theme, _| text_input::Style {
                background: p.control.into(),
                border: iced::border::rounded(14),
                icon: p.muted,
                placeholder: p.muted,
                value: p.ink,
                selection: p.line,
            };
            let api_key = text_input("OpenSubtitles API key", &state.key)
                .secure(true)
                .size(15)
                .padding(10)
                .style(input)
                .on_input_maybe(idle.then_some(|v| message(Event::Key(v))));
            let query = text_input("Show title or filename", &state.query)
                .size(15)
                .padding(10)
                .style(input)
                .on_input_maybe(idle.then_some(|v| message(Event::Query(v))))
                .on_submit_maybe(ready.then(|| message(Event::Search)));
            let mut search = row![query].spacing(10).align_y(Center);
            if let Some(name) = video.and_then(|v| v.file_stem()).and_then(|s| s.to_str()) {
                let (label, value) = if state.query == name {
                    ("Show title", &show.name[..])
                } else {
                    ("Use filename", name)
                };
                search = search.push(action(p, label, Event::Query(value.into()), idle, false))
            }
            let help = "OpenSubtitles receives the search text, episode number and language. Your API key stays in this session. Downloads count toward your quota.";
            subs = subs.push(note(help)).push(api_key).push(search.push(action(
                p,
                "Search",
                Event::Search,
                ready,
                false,
            )));
        }
        if let Some(status) = state.busy {
            if state.expanded && state.matches.is_empty() && status == super::SEARCHING {
                for width in [258., 192., 232.] {
                    subs = subs.push(
                        row![
                            skeleton(width, 13, 6.),
                            space().width(Fill),
                            skeleton(82, 32, 16.)
                        ]
                        .spacing(10)
                        .align_y(Center),
                    );
                }
            } else {
                subs = subs.push(note(status)).push(skeleton(Fill, 4, 2.));
            }
        } else if !state.status.is_empty() {
            subs = subs.push(text(&state.status).size(14).color(p.muted));
        }
        if state.expanded {
            for item in &state.matches {
                subs = subs.push(
                    row![
                        text(&item.label).size(14).width(Fill),
                        action(p, "Download", Event::Download(item.id), idle, false)
                    ]
                    .spacing(12)
                    .align_y(Center),
                );
            }
        }
        let mut body = column![card(p, playback)].spacing(18).width(Fill);
        if state.synology.expanded {
            body = body.push(nas(p, &state.synology, idle));
        }
        let body = body.push(card(p, subs));
        let ui = column![heading, scrollable(body).height(Fill)]
            .spacing(18)
            .width(Fill)
            .max_width(752);
        container(ui)
            .center_x(Fill)
            .padding([24, 32])
            .height(Fill)
            .into()
    }
}

fn nas<'a>(p: Colors, state: &'a State, idle: bool) -> Ui<'a> {
    let ready = !state.pending;
    let control = |label, a, enabled| action(p, label, event(a), ready && enabled, false);
    let mut heading = row![
        text("Video Station").font(STRONG).size(17),
        space().width(Fill)
    ]
    .align_y(Center);
    if state.browser.is_some() {
        heading = heading.push(control("Disconnect", Action::Disconnect, true));
    }
    let mut content = column![heading];
    if state.pending {
        content = content.push(if state.browser.is_some() {
            skeleton(Fill, 4, 2.)
        } else {
            row![skeleton(Fill, 34, 10.), skeleton(Fill, 34, 10.)]
                .spacing(10)
                .into()
        });
    }
    if !state.notice.is_empty() {
        content = content.push(text(&state.notice).size(14).color(p.muted))
    }
    if let Some(browser) = &state.browser {
        let menu = move |_: &iced::Theme, _| pick_list::Style {
            background: p.control.into(),
            text_color: p.ink,
            placeholder_color: p.muted,
            handle_color: p.muted,
            border: iced::border::rounded(14),
        };
        let mut choices = row![
            pick_list(browser.devices.as_slice(), browser.device.clone(), |d| {
                message(event(Action::Device(d)))
            })
            .placeholder("Choose a player")
            .width(Fill)
            .text_size(14)
            .padding(10)
            .style(menu)
        ]
        .spacing(8);
        if browser.libraries.len() > 1 {
            choices = choices.push(
                pick_list(browser.libraries.as_slice(), browser.library.clone(), |v| {
                    message(event(Action::Library(v)))
                })
                .width(Fill)
                .text_size(14)
                .padding(10)
                .style(menu),
            );
        }
        content = content.push(choices);
        if let Some(last) = browser.trail.last() {
            content = content.push(
                row![
                    control("Up", Action::Up, true),
                    text(&last.title).size(14).width(Fill)
                ]
                .align_y(Center)
                .spacing(10),
            );
        }
        if browser.entries.is_empty() {
            content = content.push(
                text("No more videos in this folder.")
                    .color(p.muted)
                    .size(14),
            )
        }
        for (i, v) in browser.entries.iter().enumerate() {
            let link = if v.folder {
                control("Open", Action::Folder(i), true)
            } else {
                control("Play on device", Action::Play(i), browser.device.is_some())
            };
            content = content.push(
                row![text(&v.title).size(14).width(Fill), link]
                    .align_y(Center)
                    .spacing(10),
            );
        }
        if browser.offset > 0 || browser.entries.len() == 100 {
            content = content.push(row![
                control("Previous", Action::Prev, browser.offset > 0),
                space().width(Fill),
                control("Next", Action::Next, browser.entries.len() == 100)
            ]);
        }
    } else {
        let field = move |hint: &str, value: &str, edit: fn(String) -> Action| {
            text_input(hint, value)
                .on_input_maybe(ready.then_some(move |v| message(event(edit(v)))))
                .size(14)
                .padding(10)
                .style(move |_, _| text_input::Style {
                    background: p.control.into(),
                    border: iced::border::rounded(14),
                    icon: p.muted,
                    placeholder: p.muted,
                    value: p.ink,
                    selection: p.line,
                })
        };
        let ready_to_connect = !state.host.trim().is_empty()
            && !state.account.trim().is_empty()
            && !state.password.is_empty();
        let help = "Connect to a Synology server with Video Station. Credentials stay in memory.";
        let credentials = row![
            field("Account", &state.account, Action::Account),
            field("Password", &state.password, Action::Password).secure(true),
            field("Code, if required", &state.otp, Action::Otp).secure(true)
        ]
        .spacing(8);
        let actions = row![
            control("Connect", Action::Connect, ready_to_connect),
            space().width(Fill),
            action(
                p,
                "Use mounted folder…",
                Event::Mounted,
                idle && ready,
                false
            )
        ];
        content = content
            .push(text(help).size(14).color(p.muted))
            .push(field("https://nas.example:5001", &state.host, Action::Host))
            .push(credentials)
            .push(actions);
    }
    card(p, content)
}
