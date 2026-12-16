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
        let Some(name) = finder.title.as_ref().or_else(|| series.map(|s| &s.name)) else {
            return ghost(lang.label("Close"), dismiss).into();
        };
        let header = row![
            text(single_line(
                &format!("Torrent search  ·  {name}"),
                500.,
                20.,
                SEMIBOLD
            ))
            .font(SEMIBOLD)
            .size(20)
            .width(Fill),
            ghost("More options", msg(Service::AdvancedFinder)).padding([6, 10]),
            self.inspector_icon(
                "finder-close",
                lang.label("Close"),
                "M6 6L18 18M18 6L6 18",
                dismiss
            )
        ]
        .align_y(Center)
        .spacing(8);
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
        let chip = |label: &str, selected: bool, event: Option<Service>| {
            button(text(label.to_owned()).size(12).font(SEMIBOLD))
                .padding([6, 9])
                .on_press_maybe(event.map(msg))
                .style(move |t, state| paint(t, if selected { FIRE } else { CLEAR }, state))
        };
        let mut sources = row![].spacing(3);
        for engine in std::iter::once(None).chain(Engine::ALL.into_iter().map(Some)) {
            let retired = engine == Some(Engine::KATws);
            let label = if retired {
                "KATws · retired".into()
            } else {
                Provider(engine).to_string()
            };
            sources = sources.push(chip(
                &label,
                finder.engine == engine,
                (!retired).then_some(Service::FindWith(engine)),
            ));
        }
        let mut quality = row![].spacing(2);
        for tag in ["All", "HDTV", "WEB", "720p", "1080p", "2160p", "x265"] {
            quality = quality.push(chip(
                tag,
                tag == finder.quality,
                Some(Service::Quality(tag)),
            ));
        }

        let can_search =
            s.can_search() && !s.searching && !s.job_pending && !s.term.trim().is_empty();
        let search = row![
            connections::field("Show or episode", &s.term)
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
            quality
        ]
        .align_y(Center)
        .spacing(10);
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
        for (index, hit) in hits {
            let size = match hit.bytes {
                0 => "Unknown size".to_string(),
                b if b >= 1_000_000_000 => format!("{:.2} GB", b as f64 / 1e9),
                b => format!("{:.1} MB", b as f64 / 1e6),
            };
            let active = finder.selected == Some(index);
            let line = row![
                icon(if active {
                    "M4 12L9 17L20 6"
                } else {
                    "M21 12A9 9 0 1 1 3 12A9 9 0 0 1 21 12"
                })
                .width(15)
                .height(15),
                column![
                    text(&hit.title)
                        .size(14)
                        .font(SEMIBOLD)
                        .wrapping(text::Wrapping::WordOrGlyph),
                    note(hit.origin.unwrap_or(Engine::Torznab).to_string()).size(11)
                ]
                .width(Fill)
                .spacing(2),
                meta(size).width(100).align_x(iced::Alignment::End),
                meta(hit.seeds.to_string())
                    .width(65)
                    .align_x(iced::Alignment::End),
                meta(hit.leeches.map_or_else(|| "–".into(), |n| n.to_string()))
                    .width(65)
                    .align_x(iced::Alignment::End)
            ]
            .spacing(10)
            .align_y(Center);
            body = body.push(
                button(container(line).id(format!("listing-{index}")))
                    .width(Fill)
                    .padding(11)
                    .on_press_maybe(
                        (!s.searching).then(|| msg(Service::ChooseListing(s.search_epoch, index))),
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
                    }),
            );
        }
        let mut sheet = column![header, search, options, sources.wrap()].spacing(8);
        if !s.search_note.is_empty() {
            let mut status = row![note(&s.search_note).size(13).width(Fill)].align_y(Center);
            if s.browser_search().is_some() {
                status = status.push(ghost(
                    "Open in browser",
                    msg(Service::OpenSearch(s.search_epoch)),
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
                    sort("Size", OrderBy::Size).width(100),
                    sort("Seed", OrderBy::Seeds).width(65),
                    sort("Leech", OrderBy::Leeches).width(65)
                ]
                .spacing(10)
                .padding([0, 16]),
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
        } else {
            let selected = finder
                .selected
                .filter(|i| *i < s.results.len() && !s.searching && !s.job_pending);
            let pick = |kind| selected.map(|i| msg(Service::SelectResult(s.search_epoch, i, kind)));
            let caption = if finder
                .selected
                .and_then(|i| s.results.get(i))
                .is_some_and(|hit| hit.torrent.is_empty() && hit.origin.is_some())
            {
                "Saving may look up the magnet hash via iTorrents."
            } else if finder.title.is_none() && s.target.is_none() {
                "Check the listing for all episodes before adding a pack."
            } else if !s.connected {
                "Connect a client in More options or save a file."
            } else {
                "Choose a listing to continue."
            };
            let mut footer = row![
                note(caption).size(12).width(Fill),
                action(
                    "Save .torrent",
                    pick(Selection::Save),
                    if s.connected { CONTROL } else { FIRE }
                )
            ]
            .spacing(10)
            .align_y(Center);
            if s.connected {
                footer = footer.push(action("Add to client", pick(Selection::Add), FIRE));
            }
            sheet = sheet.push(footer);
        }
        container(sheet)
            .padding(22)
            .width((self.window.width - 48.).min(990.))
            .height((self.window.height - 70.).min(650.))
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
