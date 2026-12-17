use super::*;
use crate::integrations::OrderBy;
use crate::integrations::{Finder, Scope, Selection};
use crate::sources::Engine;
use iced::widget::column;

#[derive(Clone, PartialEq, Eq)]
struct Choice(Scope, String);
#[derive(Clone, Copy, Eq, PartialEq)]
struct Provider(Option<Engine>);
impl std::fmt::Display for Provider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            None => f.write_str("All sources"),
            Some(e) => write!(f, "{e}"),
        }
    }
}
impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

impl App {
    pub(super) fn finder_view<'a>(&'a self, finder: &'a Finder) -> Ui<'a> {
        let lang = self.display.language;
        let s = &self.services;
        let p = self.colors();
        let dismiss = msg(Service::CloseFinder);
        let series = finder.show.and_then(|id| self.library.show(id));
        let Some(_) = finder.title.as_ref().or_else(|| series.map(|s| &s.name)) else {
            return ghost(lang.label("Close"), dismiss).into();
        };
        let options = if let Some(show) = series {
            let id = show.id;
            let season = match finder.scope {
                Scope::Season(n) => Some(n),
                Scope::Episode(eid) => show
                    .episodes
                    .iter()
                    .find(|ep| ep.id == eid)
                    .map(|ep| ep.season),
                Scope::Show => None,
            };
            let mut scopes = vec![Choice(Scope::Show, "Complete series".into())];
            let seasons = show
                .episodes
                .iter()
                .map(|ep| ep.season)
                .collect::<std::collections::BTreeSet<_>>();
            scopes.extend(
                seasons
                    .into_iter()
                    .map(|n| Choice(Scope::Season(n), format!("{} {n}", lang.label("Season")))),
            );
            let current = scopes
                .iter()
                .find(|c| c.0 == season.map_or(Scope::Show, Scope::Season))
                .cloned();
            let mut options = row![
                pick_list(scopes, current, move |v| msg(Service::Find(id, v.0)))
                    .padding([8, 12])
                    .text_size(13)
                    .style(|t, _| menu_style(t))
            ]
            .align_y(Center)
            .spacing(8);
            if let Some(n) = season {
                let mut episodes = vec![Choice(Scope::Season(n), "Full season".into())];
                episodes.extend(
                    show.episodes
                        .iter()
                        .filter(|e| e.season == n)
                        .map(|ep| Choice(Scope::Episode(ep.id), ep.code())),
                );
                let current = episodes.iter().find(|c| c.0 == finder.scope).cloned();
                options = options.push(
                    pick_list(episodes, current, move |v| msg(Service::Find(id, v.0)))
                        .padding([8, 12])
                        .text_size(13)
                        .style(|t, _| menu_style(t)),
                );
            }
            options
        } else {
            row![]
        };
        let providers = std::iter::once(Provider(None))
            .chain(Engine::ALL.into_iter().map(|e| Provider(Some(e))))
            .collect::<Vec<_>>();
        let options = options
            .spacing(8)
            .align_y(Center)
            .push(
                pick_list(providers, Some(Provider(finder.engine)), |v| {
                    msg(Service::FindWith(v.0))
                })
                .padding([8, 12])
                .text_size(13)
                .style(|t, _| menu_style(t)),
            )
            .push(
                pick_list(
                    [
                        "All qualities",
                        "HDTV",
                        "WEB",
                        "720p",
                        "1080p",
                        "2160p",
                        "x265",
                    ],
                    Some(if finder.quality == "All" {
                        "All qualities"
                    } else {
                        finder.quality
                    }),
                    |tag| {
                        msg(Service::Quality(if tag == "All qualities" {
                            "All"
                        } else {
                            tag
                        }))
                    },
                )
                .padding([8, 12])
                .text_size(13)
                .style(|t, _| menu_style(t)),
            );
        let can_search =
            s.can_search() && !s.searching && !s.job_pending && !s.term.trim().is_empty();
        let search = row![
            connections::field("Movie, show or episode", &s.term)
                .id("finder-input")
                .padding([9, 14])
                .size(14)
                .on_input(|v| msg(Service::SourceEdit("term", v)))
                .on_submit_maybe(can_search.then(|| msg(Service::Search))),
            self.top_icon(
                "find-torrents",
                lang.label("Search"),
                "M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21",
                false,
                can_search.then(|| msg(Service::Search))
            ),
        ]
        .align_y(Center)
        .spacing(4);
        let header=row![title("Find a file").size(23).width(Fill),
            self.inspector_icon("finder-options","More options","M3 7H8M12 7H21M3 17H12M16 17H21M8 7a2 2 0 1 0 4 0a2 2 0 1 0 -4 0M12 17a2 2 0 1 0 4 0a2 2 0 1 0 -4 0",msg(Service::AdvancedFinder)),
            self.inspector_icon("finder-close",lang.label("Close"),"M6 6L18 18M18 6L6 18",dismiss)
        ].align_y(Center).spacing(6);
        let mut body = column![].spacing(4).width(Fill);
        if s.searching && s.results.is_empty() {
            for width in [318, 282, 375] {
                body = body.push(
                    container(column![skeleton(width, 11, 6.), skeleton(128, 9, 5.)].spacing(9))
                        .padding(12),
                );
            }
        } else if !s.can_search() {
            body = body.push(note(
                "Choose a source above or configure Torznab in More options.",
            ));
        } else if s.results.is_empty() && s.search_note.is_empty() {
            body = body.push(note("Press Return to search this source."));
        }
        let mut hits = s.results.iter().enumerate().collect::<Vec<_>>();
        hits.sort_by(|(_, a), (_, b)| {
            let order = match finder.order {
                OrderBy::Name => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
                OrderBy::Size => a.bytes.cmp(&b.bytes),
                OrderBy::Seeds => a.seeds.cmp(&b.seeds),
                OrderBy::Leeches => match (a.leeches, b.leeches) {
                    (None, Some(_)) => return std::cmp::Ordering::Greater,
                    (Some(_), None) => return std::cmp::Ordering::Less,
                    (a, b) => a.cmp(&b),
                },
            };
            if finder.descending {
                order.reverse()
            } else {
                order
            }
        });
        let action_width = if s.connected { 144. } else { 108. };
        for (index, hit) in hits {
            let size = match hit.bytes {
                0 => "Unknown size".to_string(),
                b if b >= 1_000_000_000 => format!("{:.2} GB", b as f64 / 1e9),
                b => format!("{:.1} MB", b as f64 / 1e6),
            };
            let active = finder.selected == Some(index);
            let line = row![
                column![
                    text(&hit.title)
                        .size(14)
                        .font(SEMIBOLD)
                        .wrapping(text::Wrapping::WordOrGlyph),
                    note(hit.label()).size(11)
                ]
                .width(Fill)
                .spacing(2),
                meta(size).width(86).align_x(iced::Alignment::End),
                meta(if hit.origin == Some(Engine::FreeFilms) {
                    "–".into()
                } else {
                    hit.seeds.to_string()
                })
                .width(61)
                .align_x(iced::Alignment::End),
                meta(hit.leeches.map_or_else(|| "–".into(), |n| n.to_string()))
                    .width(61)
                    .align_x(iced::Alignment::End),
                text("Choose files")
                    .size(13)
                    .font(SEMIBOLD)
                    .width(80)
                    .align_x(iced::Alignment::End)
            ]
            .spacing(10)
            .align_y(Center);
            let listing = button(container(line).id(format!("listing-{index}")))
                .width(Fill)
                .padding(11)
                .on_press_maybe(
                    (!s.searching
                        && !s.job_pending
                        && !self.downloads.busy
                        && s.share_hash.is_none())
                    .then(|| {
                        crate::downloads::msg(crate::downloads::Event::Start(
                            s.search_epoch,
                            Some(index),
                        ))
                    }),
                )
                .style(move |_, state| {
                    button::Style {
                        text_color: p.ink,
                        border: iced::border::rounded(10),
                        ..Default::default()
                    }
                    .with_background(p.ink.scale_alpha(if active {
                        0.11
                    } else if state == button::Status::Hovered {
                        0.055
                    } else {
                        0.
                    }))
                });
            let mut entry = row![listing].align_y(Center).spacing(4);
            if s.share_hash.is_none() {
                let pick = |kind| {
                    (!s.searching && !s.job_pending)
                        .then(|| msg(Service::ListingAction(s.search_epoch, index, kind)))
                };
                entry = entry
                    .push(
                        container(self.top_icon(
                            "external-action",
                            "Open in default downloader",
                            "M14 4H20V10M20 4L10 14M10 5H4V20H19V14",
                            false,
                            pick(Selection::OpenDefault),
                        ))
                        .id(format!("finder-open-{index}")),
                    )
                    .push(
                        container(self.top_icon(
                            "magnet-action",
                            "Open magnet",
                            "M4 4V14A8 8 0 0 0 20 14V4H15V14A3 3 0 0 1 9 14V4ZM4 9H9M15 9H20",
                            false,
                            pick(Selection::OpenMagnet),
                        ))
                        .id(format!("finder-magnet-{index}")),
                    )
                    .push(
                        container(self.top_icon(
                            "save-action",
                            "Save .torrent",
                            DL,
                            false,
                            pick(Selection::Save),
                        ))
                        .id(format!("finder-save-{index}")),
                    );
                if s.connected {
                    entry = entry.push(self.top_icon(
                        "finder-add",
                        "Add to client",
                        "M12 5V19M5 12H19",
                        false,
                        pick(Selection::Add),
                    ));
                }
            } else {
                entry = entry.push(space().width(action_width - 4.));
            }
            body = body.push(entry);
        }
        let auto = action(
            "Auto download",
            (!s.results.is_empty()
                && !s.searching
                && !s.job_pending
                && !self.downloads.busy
                && s.share_hash.is_none())
            .then(|| crate::downloads::msg(crate::downloads::Event::Start(s.search_epoch, None))),
            FIRE,
        )
        .padding([8, 12]);
        let mut sheet = column![
            header,
            row![search.width(Fill), auto].align_y(Center).spacing(9),
            row![container(options.wrap()).width(Fill)]
                .align_y(Center)
                .spacing(8)
        ]
        .spacing(8);
        if !s.search_note.is_empty() {
            let mut status = row![note(&s.search_note).size(13).width(Fill)].align_y(Center);
            if s.failed_search && finder.engine.is_some_and(Engine::supports_feed) {
                status = status.push(ghost("Configure feed", msg(Service::AdvancedFinder)));
            }
            if s.browser_search().is_some() {
                status = status.push(ghost(
                    "Open in browser",
                    msg(Service::OpenSearch(s.search_epoch)),
                ));
            }
            if s.results.is_empty() && !s.searching && !s.job_pending && !self.downloads.busy {
                status = status.push(ghost(
                    "Open .torrent…",
                    crate::downloads::msg(crate::downloads::Event::OpenFile(s.search_epoch)),
                ));
            }
            sheet = sheet.push(status);
        }
        if !s.results.is_empty() {
            let sort = |label: &str, key: OrderBy| {
                let suffix = if key != finder.order {
                    ""
                } else if finder.descending {
                    " ↓"
                } else {
                    " ↑"
                };
                ghost(&format!("{label}{suffix}"), msg(Service::SortHits(key))).padding([3, 2])
            };
            sheet = sheet.push(
                row![
                    sort("Name", OrderBy::Name),
                    space().width(Fill),
                    sort("Size", OrderBy::Size).width(86),
                    sort("Seed", OrderBy::Seeds).width(61),
                    sort("Leech", OrderBy::Leeches).width(61),
                    space().width(80)
                ]
                .spacing(10)
                .padding(iced::Padding::default().left(16).right(16. + action_width)),
            );
        }
        sheet = sheet.push(
            scroll_area(body.padding(iced::Padding::default().right(10)))
                .height(Fill)
                .id("finder-list"),
        );
        if let Some(i) = s.share_hash {
            sheet = sheet.push(
                row![
                    note("Share this magnet’s info hash with iTorrents to find the file?")
                        .width(Fill),
                    ghost(
                        lang.label("Cancel"),
                        msg(Service::ConfirmHash(s.search_epoch, i, false))
                    ),
                    action(
                        "Share hash",
                        Some(msg(Service::ConfirmHash(s.search_epoch, i, true))),
                        FIRE
                    )
                ]
                .spacing(8)
                .align_y(Center),
            );
        }
        container(sheet)
            .padding(22)
            .width((self.window.width - 48.).min(864.))
            .height((self.window.height - 70.).min(256. + s.results.len().clamp(3, 7) as f32 * 62.))
            .style(move |_| {
                bg(p.sheet)
                    .border(iced::border::rounded(22).width(1).color(p.line))
                    .shadow(iced::Shadow {
                        color: Color::BLACK.scale_alpha(0.23),
                        blur_radius: 36.,
                        offset: iced::Vector::new(0., 12.),
                    })
            })
            .into()
    }
}
