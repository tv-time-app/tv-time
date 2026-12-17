use super::*;
use iced::widget::column;

const SCROLL_SPACE: f32 = 12.;
const COVER_RATIO: f32 = 1.5;
const COVER_RADIUS: f32 = 20.;
const TITLE_SIZE: f32 = 13.;
const CAPTION_SIZE: f32 = 12.;
const LABEL_GAP: f32 = 3.;
const COVER_GAP: f32 = 10.;
const NO_MATCH: &str = "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0M15 15l6 6M8 8l4 4M12 8l-4 4";
const OFFLINE: &str = "M2 2L22 22M2 8Q3 7 5 6M9 5Q16 4 22 8M5 12Q7 10 9 10M14 10Q17 10 19 12M8 16Q10 14 13 15M12 20H12.1";
const TV: &str = "M4 6H20Q22 6 22 8V19Q22 21 20 21H4Q2 21 2 19V8Q2 6 4 6ZM8 2L12 6L16 2";

fn popover(t: &Theme) -> container::Style {
    let p = Colors::of(t);
    bg(if p.dark { p.sheet } else { p.card }.scale_alpha(0.98))
        .border(iced::border::rounded(16).width(1).color(p.line))
        .shadow(iced::Shadow {
            color: Color::BLACK.scale_alpha(if p.dark { 0.26 } else { 0.12 }),
            offset: iced::Vector::new(0., 8.),
            blur_radius: 26.,
        })
}

fn empty_state<'a>(
    symbol: &str,
    heading: &str,
    description: &str,
    cta: &str,
    event: Msg,
) -> Ui<'a> {
    container(
        column![
            icon(symbol).width(24).height(24).style(|t, _| svg::Style {
                color: Some(Colors::of(t).muted)
            }),
            text(heading.to_owned()).size(15).font(SEMIBOLD).center(),
            note(description.to_owned())
                .size(15)
                .center()
                .line_height(iced::Pixels(22.)),
            space().height(2),
            action(cta, Some(event), FIRE).padding([8, 16])
        ]
        .max_width(390)
        .align_x(Center)
        .spacing(12),
    )
    .center(Fill)
    .padding(
        iced::Padding::default()
            .left(18)
            .right(18)
            .top(22)
            .bottom(66),
    )
    .into()
}

impl App {
    pub(super) fn gallery(&self) -> Ui<'_> {
        if self.page == Page::Library
            && self.watch_filter == WatchFilter::Unwatched
            && !self.library.shows.is_empty()
        {
            return self.queue_view();
        }
        if self.page == Page::Discover && self.charts.visible {
            return responsive(move |size| self.movie_grid(size)).into();
        }
        // Use the space left by the inspector, including during a resize.
        responsive(move |size| self.shelf(size)).into()
    }

    pub(super) fn search_results(&self) -> Ui<'_> {
        let lang = self.display.language;
        let query = self.calendar_filter.trim();
        let term = query.to_lowercase();
        let mut shows = self
            .library
            .shows
            .iter()
            .filter(|s| {
                !self.library.hidden.contains(&s.id) && s.name.to_lowercase().contains(&term)
            })
            .collect::<Vec<_>>();
        shows.sort_by_cached_key(|s| {
            let name = s.name.to_lowercase();
            (name != term, !name.starts_with(&term), name)
        });
        let mut card = column![].spacing(8);
        if shows.is_empty() {
            let heading = if query.is_empty() {
                "No shows yet".to_string()
            } else {
                format!(
                    "No shows match “{}”",
                    single_line(query, 185., 15., SEMIBOLD)
                )
            };
            card = card.push(
                container(empty_state(
                    NO_MATCH,
                    &heading,
                    "Check the spelling, or look through what’s new.",
                    "Open Discover",
                    Msg::SearchDiscover(query.to_owned()),
                ))
                .height(244),
            );
        } else {
            card = card.push(container(note("Shows").size(12)).padding([0, 8]));
            let count = shows.len();
            let mut list = column![].spacing(4);
            let now = Utc::now();
            for show in shows {
                let cover: Ui = match self.cached_cover(show.id) {
                    Some(handle) => image(handle)
                        .width(32)
                        .height(48)
                        .border_radius(6)
                        .content_fit(ContentFit::Cover)
                        .into(),
                    None => skeleton(32, 48, 6.),
                };
                let (seen, total) = self.aired_progress(show, now);
                let description = if total == 0 {
                    lang.label("No episodes yet").to_owned()
                } else {
                    lang.watched(seen, total)
                };
                let entry = row![
                    cover,
                    column![
                        text(single_line(&show.name, 212., 14., SEMIBOLD))
                            .font(SEMIBOLD)
                            .size(14)
                            .wrapping(text::Wrapping::None),
                        note(description).size(12)
                    ]
                    .width(Fill)
                    .spacing(3),
                    icon("M4 12L9 17L20 6").width(14),
                    note("Following").size(12)
                ]
                .spacing(7)
                .align_y(Center);
                list = list.push(
                    button(entry)
                        .width(Fill)
                        .padding(8)
                        .on_press(Msg::Select(show.id))
                        .style(|t, state| button::Style {
                            border: iced::border::rounded(9),
                            ..paint(t, CLEAR, state)
                        }),
                );
            }
            let h = (count as f32 * 68. - 4.).min((self.window.height - 222.).clamp(112., 336.));
            card = card
                .push(scroll_area(list.padding(iced::Padding::default().right(10))).height(h))
                .push(
                    ghost("Open Discover", Msg::SearchDiscover(query.to_owned())).padding([6, 9]),
                );
        }
        container(card).width(390).padding(12).style(popover).into()
    }
    pub(super) fn genre_menu(&self, height: f32) -> Ui<'_> {
        let p = self.colors();
        let lang = self.display.language;
        let chosen = self.current_genre();
        let mut items = column![].spacing(2);
        let options = self.genre_options();
        let menu_height = (20. + (options.len() + 1) as f32 * 36.).min(height.clamp(100., 386.));
        for value in std::iter::once(None).chain(options.into_iter().map(Some)) {
            let selected = value == chosen;
            let mut label = row![
                text(value.unwrap_or(lang.label("All genres")))
                    .size(13)
                    .width(Fill)
            ]
            .align_y(Center);
            if selected {
                label = label.push(icon("M5 12L10 17L20 7"));
            }
            items = items.push(
                button(label)
                    .width(Fill)
                    .padding([8, 12])
                    .on_press(Msg::Genre(value.map(str::to_owned)))
                    .style(move |_, state| {
                        button::Style {
                            text_color: p.ink,
                            border: iced::border::rounded(8),
                            ..Default::default()
                        }
                        .with_background(
                            if state == button::Status::Hovered {
                                p.line
                            } else {
                                Color::TRANSPARENT
                            },
                        )
                    }),
            );
        }
        container(scroll_area(items.padding(iced::Padding::default().right(8))).height(Fill))
            .padding(10)
            .width(232)
            .height(menu_height)
            .style(popover)
            .into()
    }
    fn shelf(&self, size: Size) -> Ui<'_> {
        let width = size.width;
        let lang = self.display.language;
        let discover = self.page == Page::Discover;
        let (inset, columns, cover_width, gutter) =
            gallery_geometry(width, discover, !discover && self.display.list);
        let top = if width < 980. {
            10.
        } else if discover {
            20.
        } else {
            24.
        };
        if !discover && self.library.shows.is_empty() {
            return empty_state(
                TV,
                "No shows yet",
                "Follow a show in Discover and its new episodes appear on your calendar the day they air.",
                "Browse Discover",
                Msg::Go(Page::Discover),
            );
        }
        if discover
            && self.results.as_ref().is_none_or(Vec::is_empty)
            && !self.pending
            && !self.browse.loading
            && let Some(error) = self.browse.page_error.as_ref().or(self.error.as_ref())
        {
            let retry = if self.browse.page_error.is_some() {
                Msg::RetryFeed
            } else if self.query.trim().is_empty() {
                Msg::Go(Page::Discover)
            } else {
                Msg::Search
            };
            let offline = error.to_lowercase().contains("offline");
            return empty_state(
                OFFLINE,
                if offline {
                    "You’re offline"
                } else {
                    "Couldn’t load shows"
                },
                if offline {
                    "Discover needs a connection. Your calendar and library still work from what was saved."
                } else {
                    error
                },
                lang.label("Retry"),
                retry,
            );
        }
        let mut grid = Grid::new()
            .columns(columns)
            .height(iced::Shrink)
            .spacing(gutter);

        let mut more = false;
        // Adding a result also sets pending. Keep existing hits interactive and
        // never cover local library results or a completed empty/error state.
        let waiting = discover
            && (self.pending || self.browse.waiting || self.browse.loading)
            && self.results.is_none()
            && self.error.is_none();
        if waiting {
            // Fill just the visible shelf. The same grid computes the final layout.
            let rows = ((size.height - 8.) / (cover_width * COVER_RATIO + gutter + 48.))
                .ceil()
                .clamp(1., 4.) as usize;
            for i in 0..columns * rows {
                grid = grid.push(loading_tile(cover_width, i));
            }
        } else if discover {
            if let Some(hits) = &self.results {
                let filtered: Vec<_> = hits
                    .iter()
                    .filter(|h| self.browse.genre.as_deref().is_none_or(|g| h.has_genre(g)))
                    .collect();
                more = filtered.len() > self.browse.limit || self.browse.next.is_some();
                if !self.pending && filtered.is_empty() && !more {
                    let genre = self.browse.genre.is_some();
                    let (cta, event) = if genre {
                        (lang.label("All genres"), Msg::Genre(None))
                    } else if !self.query.is_empty() {
                        ("Open Discover", Msg::Query(String::new()))
                    } else {
                        (lang.label("Retry"), Msg::Go(Page::Discover))
                    };
                    let heading = if self.query.trim().is_empty() {
                        "No shows found".to_string()
                    } else {
                        format!(
                            "No shows match “{}”",
                            single_line(&self.query, 206., 15., SEMIBOLD)
                        )
                    };
                    return empty_state(
                        NO_MATCH,
                        &heading,
                        if genre {
                            "Try a different genre or show all genres."
                        } else {
                            lang.label("No matches. Try another title.")
                        },
                        cta,
                        event,
                    );
                }
                for hit in filtered.into_iter().take(self.browse.limit) {
                    let saved = hit.saved_id(&self.library);
                    let (caption, message) = if let Some(id) = saved {
                        (lang.label("In library").to_owned(), Some(Msg::Select(id)))
                    } else {
                        let details = hit.description();
                        let year = details
                            .split("  ·  ")
                            .find(|s| s.len() == 4 && s.bytes().all(|n| n.is_ascii_digit()));
                        let genre = hit.genres.first().map(String::as_str);
                        let caption = match (year, genre) {
                            (Some(year), Some(genre)) => format!("{year}  ·  {genre}"),
                            (Some(year), None) => year.to_owned(),
                            (None, Some(genre)) => format!("{}  ·  {genre}", lang.label("+  Add")),
                            _ => lang.label("+  Add to library").to_owned(),
                        };
                        (
                            caption,
                            (!self.pending).then(|| Msg::Load(hit.id, hit.name.clone())),
                        )
                    };
                    let poster = if self.library.hide_art {
                        None
                    } else {
                        self.posters
                            .get(&hit.id)
                            .cloned()
                            .or_else(|| saved.and_then(|id| self.cached_cover(id)))
                    };
                    let base = tile(
                        cover_width,
                        hit.id,
                        &hit.name,
                        poster,
                        !self.library.hide_art && self.loading_posters.contains(&hit.id),
                        caption,
                        message,
                    );
                    let watched = saved
                        .and_then(|id| self.library.show(id))
                        .is_some_and(|show| {
                            let (w, n) = self.aired_progress(show, Utc::now());
                            n > 0 && w == n
                        });
                    grid = grid.push(hover(
                        base,
                        self.series_actions(
                            hit.id,
                            &hit.name,
                            saved,
                            cover_width * COVER_RATIO,
                            watched,
                        ),
                    ));
                }
            }
        } else {
            let shows = self.visible_shows();
            if shows.is_empty() && !self.genres.loading() {
                return empty_state(
                    NO_MATCH,
                    lang.label("No shows match this filter."),
                    "Try a different title or clear your filters.",
                    lang.label("Clear filter"),
                    Msg::ClearFilters,
                );
            }
            let now = Utc::now();
            more = shows.len() > self.poster_limit;
            for show in shows.into_iter().take(self.poster_limit) {
                let (watched, total) = self.aired_progress(show, now);
                let caption = if total == 0 {
                    lang.label("No episodes yet").to_owned()
                } else if watched == total && lang == Language::English {
                    "All watched".into()
                } else {
                    lang.watched(watched, total)
                };
                if self.display.list {
                    grid = grid.push(hover(
                        button(
                            row![
                                text(&show.name).font(SEMIBOLD).size(15).width(Fill),
                                meta(caption),
                                icon("M9 6L15 12L9 18")
                            ]
                            .spacing(12)
                            .align_y(Center),
                        )
                        .width(Fill)
                        .padding([15, 18])
                        .on_press(Msg::Select(show.id))
                        .style(|t, s| button::Style {
                            border: iced::border::rounded(16),
                            ..paint(t, CARD, s)
                        }),
                        self.series_actions(
                            show.id,
                            &show.name,
                            Some(show.id),
                            48.,
                            total > 0 && watched == total,
                        ),
                    ));
                    continue;
                }
                let base = tile(
                    cover_width,
                    show.id,
                    &show.name,
                    self.cached_cover(show.id),
                    false,
                    caption,
                    Some(Msg::Select(show.id)),
                );
                let base: Ui = if total > 0 {
                    stack![
                        base,
                        container(progress_ring(watched, total))
                            .padding(iced::Padding::default().top(cover_width * COVER_RATIO + 13.))
                            .align_right(Fill)
                    ]
                    .into()
                } else {
                    base
                };
                grid = grid.push(hover(
                    base,
                    self.series_actions(
                        show.id,
                        &show.name,
                        Some(show.id),
                        cover_width * COVER_RATIO,
                        total > 0 && watched == total,
                    ),
                ));
            }
        }

        let mut body = column![].width(Fill).spacing(10);
        if discover && self.query.is_empty() && !self.library.hide_art {
            let height = ((width - 2. * inset) * 0.296)
                .min(size.height * 0.49)
                .clamp(154., 430.);
            if let Some(hit) = self
                .results
                .iter()
                .flatten()
                .find(|h| self.browse.genre.as_deref().is_none_or(|g| h.has_genre(g)))
            {
                let saved = hit.saved_id(&self.library);
                let message = saved
                    .map(Msg::Select)
                    .unwrap_or_else(|| Msg::Load(hit.id, hit.name.clone()));
                let bg_image: Ui =
                    if let Some((_, handle)) = self.hero.as_ref().filter(|(id, _)| *id == hit.id) {
                        image(handle.clone())
                            .width(Fill)
                            .height(height)
                            .border_radius(COVER_RADIUS)
                            .content_fit(ContentFit::Cover)
                            .into()
                    } else {
                        skeleton(Fill, height, COVER_RADIUS)
                    };
                let mut details = column![
                    button(
                        text(single_line(
                            &hit.name,
                            width - 2. * inset - 188.,
                            16.,
                            SEMIBOLD
                        ))
                        .font(SEMIBOLD)
                        .size(16)
                        .color(Color::WHITE)
                    )
                    .padding(0)
                    .style(button::text)
                    .on_press_maybe((!self.pending).then_some(message.clone()))
                ]
                .spacing(4)
                .width(Fill);
                let description = hit.description();
                if !description.is_empty() {
                    details = details.push(
                        text(single_line(
                            &description,
                            width - 2. * inset - 188.,
                            13.,
                            BODY,
                        ))
                        .size(13)
                        .color(Color::WHITE),
                    );
                }
                let follow = button(
                    text(if saved.is_some() {
                        lang.label("In library")
                    } else {
                        "Follow"
                    })
                    .size(13)
                    .font(SEMIBOLD),
                )
                .padding([8, 18])
                .on_press_maybe((!self.pending).then_some(message))
                .style(|_, state| {
                    let highlight =
                        matches!(state, button::Status::Pressed | button::Status::Hovered);
                    button::Style {
                        text_color: if highlight {
                            Color::BLACK
                        } else {
                            Color::WHITE
                        },
                        border: iced::border::rounded(99)
                            .width(1)
                            .color(Color::WHITE.scale_alpha(0.22)),
                        ..Default::default()
                    }
                    .with_background(if highlight {
                        Color::WHITE
                    } else {
                        Color::BLACK.scale_alpha(0.56)
                    })
                });
                let overlay = container(row![details, follow].align_y(Center).spacing(12))
                    .align_bottom(height)
                    .padding(if width < 760. { 16 } else { 24 })
                    .width(Fill)
                    .style(|_| {
                        container::Style::default()
                            .background(
                                iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                                    .add_stop(0., Color::TRANSPARENT)
                                    .add_stop(0.45, Color::TRANSPARENT)
                                    .add_stop(1., Color::BLACK.scale_alpha(0.83)),
                            )
                            .border(iced::border::rounded(COVER_RADIUS))
                    });
                body = body
                    .push(
                        container(stack![bg_image, overlay].height(height).width(Fill))
                            .padding(iced::Padding::default().bottom(12)),
                    )
                    .push(
                        text(if let Some(genre) = &self.browse.genre {
                            format!("{}  ·  {genre}", lang.label("Discover"))
                        } else if self.metadata.trending {
                            "Trending now".to_owned()
                        } else {
                            "New this week".to_owned()
                        })
                        .font(SEMIBOLD)
                        .size(14),
                    );
            } else if waiting {
                body = body.push(skeleton(Fill, height, COVER_RADIUS));
            }
        }

        if !discover && self.genres.loading() && self.browse.library_genre.is_some() {
            body = body.push(skeleton(Fill, 4, 2.));
        }
        body = if waiting {
            body.push(container(grid).width(Fill).id("gallery-loading"))
        } else {
            body.push(grid)
        };
        if discover && let Some(error) = &self.browse.page_error {
            body = body.push(
                row![note(error), ghost(lang.label("Retry"), Msg::RetryFeed)]
                    .align_y(Center)
                    .spacing(12),
            );
        } else if discover && self.browse.loading && !waiting {
            let mut next = row![].spacing(gutter);
            for i in 0..columns {
                next = next.push(loading_tile(cover_width, i));
            }
            body = body.push(next);
        } else if more && !self.browse.menu && self.settings.is_none() && !self.pending {
            let limit = if discover {
                self.browse.limit
            } else {
                self.poster_limit
            };
            body = body.push(
                sensor(space().height(1).width(Fill))
                    .key((self.request, limit, self.browse.next, discover))
                    .anticipate(240)
                    .on_show(move |_| Msg::MorePosters(limit)),
            );
        }
        let scroll = scroll_area(
            container(body)
                .width(Fill)
                .padding(iced::Padding::default().right(SCROLL_SPACE).bottom(24)),
        )
        .width(Fill)
        .height(Fill)
        .id("gallery");

        container(scroll)
            .padding(
                iced::Padding::default()
                    .top(top)
                    .left(inset)
                    .right(inset - SCROLL_SPACE),
            )
            .width(Fill)
            .height(Fill)
            .into()
    }

    pub(super) fn cached_cover(&self, id: u64) -> Option<image::Handle> {
        if self.library.hide_art {
            return None;
        }
        self.cached("poster", id).map(image::Handle::from_path)
    }
}

fn loading_tile<'a>(width: f32, index: usize) -> Ui<'a> {
    let title_width = [0.73, 0.57, 0.85, 0.63][index % 4];
    let line = |fraction: f32, size: f32, height: f32| {
        container(skeleton(width * fraction, height, height / 2.)).center_y(
            text::LineHeight::default()
                .to_absolute(iced::Pixels(size))
                .0,
        )
    };
    column![
        skeleton(Fill, width * COVER_RATIO, COVER_RADIUS),
        column![
            line(title_width, TITLE_SIZE, 11.),
            line(0.45, CAPTION_SIZE, 8.)
        ]
        .spacing(LABEL_GAP)
    ]
    .spacing(COVER_GAP)
    .width(Fill)
    .into()
}

fn tile<'a>(
    width: f32,
    id: u64,
    name: &'a str,
    poster: Option<image::Handle>,
    loading: bool,
    caption: String,
    message: Option<Msg>,
) -> Ui<'a> {
    let cover: Ui = match poster {
        Some(handle) => image(handle)
            .content_fit(ContentFit::Cover)
            .border_radius(COVER_RADIUS)
            .width(Fill)
            .height(width * COVER_RATIO)
            .into(),
        None => {
            let slot = skeleton(Fill, width * COVER_RATIO, COVER_RADIUS);
            if loading {
                container(slot)
                    .id(Id::from(format!("pending-poster-{id}")))
                    .into()
            } else {
                slot
            }
        }
    };
    let reserve = if matches!(message, Some(Msg::Select(_))) {
        28.
    } else {
        0.
    };
    let short = single_line(name, width - reserve, TITLE_SIZE, SEMIBOLD);
    let info = column![
        text(short.clone())
            .font(SEMIBOLD)
            .size(TITLE_SIZE)
            .wrapping(text::Wrapping::None),
        text(single_line(&caption, width - reserve, CAPTION_SIZE, BODY))
            .size(CAPTION_SIZE)
            .style(|t| text::Style {
                color: Some(Colors::of(t).muted)
            })
            .wrapping(text::Wrapping::None)
    ]
    .spacing(LABEL_GAP)
    .width(Fill)
    .clip(true);
    let hit = button(column![cover, info].spacing(COVER_GAP))
        .width(Fill)
        .padding(0)
        .on_press_maybe(message)
        .style(|t, status| button::Style {
            text_color: match status {
                button::Status::Pressed => Colors::of(t).accent,
                button::Status::Hovered => Colors::of(t).lagoon,
                button::Status::Disabled => Colors::of(t).muted,
                _ => Colors::of(t).ink,
            },
            ..Default::default()
        });
    if short == name {
        hit.into()
    } else {
        tooltip(
            hit,
            container(text(name).size(14))
                .padding(10)
                .style(|t| bg(Colors::of(t).card).border(iced::border::rounded(14))),
            tooltip::Position::Bottom,
        )
        .gap(6)
        .into()
    }
}

pub(super) fn progress_ring(seen: usize, total: usize) -> Svg<'static> {
    let fraction = seen.min(total) as f32 / total.max(1) as f32;
    let arc = fraction * 62.832;
    let xml = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2.4"><circle cx="12" cy="12" r="10" opacity=".2"/><circle cx="12" cy="12" r="10" transform="rotate(-90 12 12)" stroke-dasharray="{arc} 63"/></svg>"#
    );
    svg(svg::Handle::from_memory(xml.into_bytes()))
        .width(22)
        .height(22)
        .style(|t, _| svg::Style {
            color: Some(Colors::of(t).ink),
        })
}

// Kite uses 176 × 264 library covers with 32 pt gutters and seven
// smaller discovery covers at 1280 pt. Reserve the scrollbar inside the
// outer margin so posters and the feature image share the same edges.
fn gallery_geometry(width: f32, discover: bool, list: bool) -> (f32, usize, f32, f32) {
    let compact = width < 980.;
    let inset = if compact { 20. } else { 32. };
    let available = (width - 2. * inset).max(1.);
    let gutter = if list {
        8.
    } else if compact {
        16.
    } else if discover {
        24.
    } else {
        32.
    };
    let target = if discover { 152. } else { 176. };
    let columns = if list {
        1
    } else {
        ((available + gutter) / (target + gutter)).round().max(1.) as usize
    };
    let cover_width = (available + gutter) / columns as f32 - gutter;
    (inset, columns, cover_width, gutter)
}

impl App {
    fn poster_actions<'a>(
        &self,
        kind: &str,
        index: u64,
        height: f32,
        saved: bool,
        watched: bool,
        events: [Option<Msg>; 3],
    ) -> Ui<'a> {
        let [add, watch, search] = events;
        let control = |key: &str, label: &str, path: &str, active: bool, event: Option<Msg>| {
            let glyph = icon(path)
                .width(18)
                .height(18)
                .style(move |_, _| svg::Style {
                    color: Some(if active { Color::BLACK } else { Color::WHITE }),
                });
            let btn = button(
                container(glyph)
                    .center(34)
                    .id(format!("{kind}-{key}-{index}")),
            )
            .padding(0)
            .on_press_maybe(event)
            .style(move |_, status| {
                button::Style {
                    border: iced::border::rounded(18),
                    ..Default::default()
                }
                .with_background(if active {
                    Color::WHITE
                } else {
                    Color::WHITE.scale_alpha(if status == button::Status::Hovered {
                        0.24
                    } else {
                        0.
                    })
                })
            });
            self.hint(btn, label.into())
        };

        let film = kind == "movie";
        let mut actions = row![].spacing(3);
        if !film {
            actions = actions.push(control(
                "add",
                if saved {
                    "Open in library"
                } else {
                    "Add to library"
                },
                if saved {
                    "M6 3H18V21L12 17L6 21Z"
                } else {
                    "M12 5V19M5 12H19"
                },
                saved,
                add,
            ));
        }
        let actions = actions
            .push(control(
                "watch",
                if film && watched {
                    "Mark unwatched"
                } else if !film && !saved {
                    "Add and mark aired episodes watched"
                } else if watched {
                    "Caught up · View episodes"
                } else {
                    "Mark watched"
                },
                "M4 12L9 17L20 6",
                watched,
                watch,
            ))
            .push(control(
                "search",
                "Search torrents",
                "M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21",
                false,
                search,
            ));
        let overlay = container(
            container(actions)
                .padding(4)
                .style(|_| bg(Color::BLACK.scale_alpha(0.87)).border(iced::border::rounded(23))),
        )
        .center_x(Fill)
        .center_y(height);
        overlay.into()
    }
    fn series_actions<'a>(
        &self,
        id: u64,
        name: &str,
        saved: Option<u64>,
        height: f32,
        watched: bool,
    ) -> Ui<'a> {
        let add = saved
            .map(Msg::Select)
            .or_else(|| (!self.pending).then(|| Msg::Load(id, name.to_owned())));
        let watch = saved
            .map(Msg::WatchShow)
            .or_else(|| (!self.pending).then(|| Msg::AddAndWatch(id, name.to_owned())));
        let search = saved.map_or_else(
            || Msg::FindSeries(name.to_owned()),
            |sid| msg(Service::Find(sid, integrations::Scope::Show)),
        );
        self.poster_actions(
            "show",
            id,
            height,
            saved.is_some(),
            watched,
            [add, watch, Some(search)],
        )
    }
    fn movie_grid(&self, size: Size) -> Ui<'_> {
        let charts = &self.charts;
        let (inset, columns, width, gutter) = gallery_geometry(size.width, true, false);
        let mut grid = Grid::new()
            .columns(columns)
            .height(iced::Shrink)
            .spacing(gutter);
        let mut body = column![].spacing(12);
        if let Some(error) = &charts.error {
            if charts.latest().is_none() && !charts.loading {
                return empty_state(
                    OFFLINE,
                    "Couldn’t load movies",
                    error,
                    self.display.language.label("Retry"),
                    Msg::Chart(charts::Event::Load),
                );
            }
            body = body.push(note(error));
        }
        if let Some(week) = charts.latest() {
            let filter = charts.filter.trim().to_lowercase();
            let mut count = 0;
            for (index, movie) in week.entries.iter().enumerate() {
                if !movie.title.to_lowercase().contains(&filter) {
                    continue;
                }
                count += 1;
                let poster = movie
                    .imdb
                    .filter(|_| !self.library.hide_art)
                    .and_then(|id| charts.poster(id));
                let caption = format!("IMDb {}   ·   {}", movie.rating, movie.previous);
                let base = tile(
                    width,
                    index as u64,
                    &movie.title,
                    poster,
                    false,
                    caption,
                    movie
                        .imdb
                        .map(|_| Msg::Chart(charts::Event::Movie(index, false))),
                );
                let number = container(
                    text(movie.rank.to_string())
                        .size(width * 0.40)
                        .font(DISPLAY)
                        .color(Color::WHITE),
                )
                .align_bottom(width * COVER_RATIO)
                .width(Fill)
                .padding([0, 10])
                .style(|_| {
                    container::Style::default()
                        .background(
                            iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                                .add_stop(0., Color::TRANSPARENT)
                                .add_stop(0.53, Color::TRANSPARENT)
                                .add_stop(1., Color::BLACK.scale_alpha(0.86)),
                        )
                        .border(iced::border::rounded(COVER_RADIUS))
                });
                let mut card = stack![base];
                {
                    card = card.push(number);
                }

                if movie.trailer.is_some() {
                    let play = button(
                        container(icon("M7 4L20 12L7 20Z").width(15).height(15).style(|_, _| {
                            svg::Style {
                                color: Some(Color::WHITE),
                            }
                        }))
                        .center(30),
                    )
                    .padding(0)
                    .style(|_, state| {
                        button::Style {
                            border: iced::border::rounded(15),
                            ..Default::default()
                        }
                        .with_background(Color::BLACK.scale_alpha(
                            if state == button::Status::Hovered {
                                0.94
                            } else {
                                0.62
                            },
                        ))
                    })
                    .on_press(Msg::Chart(charts::Event::Movie(index, true)));
                    card = card.push(
                        container(self.hint(play, "Trailer".into()))
                            .align_right(Fill)
                            .padding(9),
                    );
                }
                let watched = charts.is_watched(movie);
                grid = grid.push(hover(
                    card,
                    self.poster_actions(
                        "movie",
                        index as u64,
                        width * COVER_RATIO,
                        false,
                        watched,
                        [
                            None,
                            Some(Msg::Chart(charts::Event::Watch(index))),
                            Some(Msg::Chart(charts::Event::Search(index))),
                        ],
                    ),
                ));
            }
            if count == 0 {
                return empty_state(
                    NO_MATCH,
                    "No matching movies.",
                    "Try a different title or clear your search.",
                    self.display.language.label("Clear filter"),
                    Msg::Chart(charts::Event::Filter(String::new())),
                );
            }
            body = body.push(grid);
            {
                body = body.push(
                    note(format!(
                        "TorrentFreak   ·   {}",
                        week.date.format("%B %-d, %Y")
                    ))
                    .size(12),
                );
            }
        } else if charts.loading {
            for i in 0..10 {
                grid = grid.push(loading_tile(width, i));
            }
            body = body.push(grid);
        }
        container(
            scroll_area(
                body.width(Fill)
                    .padding(iced::Padding::default().right(SCROLL_SPACE).bottom(24)),
            )
            .height(Fill),
        )
        .padding(
            iced::Padding::default()
                .top(16)
                .left(inset)
                .right(inset - SCROLL_SPACE),
        )
        .width(Fill)
        .height(Fill)
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced_test::Simulator;

    fn select(app: &App, label: &str) -> Msg {
        let mut ui = Simulator::with_size(Default::default(), Size::new(820., 590.), app.gallery());
        ui.click(label).unwrap();
        ui.into_messages().next().unwrap()
    }

    #[test]
    fn loading_never_covers_a_result_an_error_or_a_local_filter() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().into()));
        app.page = Page::Discover;
        app.pending = true;
        let waiting = |app: &App, width| {
            let mut ui =
                Simulator::with_size(Default::default(), Size::new(width, 536.), app.gallery());
            ui.find(Id::new("gallery-loading")).is_ok()
        };
        for (width, selected) in [(820., Some(1)), (820., None), (1280., Some(1))] {
            app.selection = selected;
            app.window = Size::new(width, 590.);
            assert!(waiting(&app, width));
        }
        app.error = Some("Offline".into());
        assert!(!waiting(&app, 820.));
        app.error = None;
        app.results = Some(Vec::new());
        assert!(!waiting(&app, 820.));
        app.results = Some(
            serde_json::from_value(serde_json::json!([{"id":1,"name":"Northbound"}])).unwrap(),
        );
        app.pending = false;
        app.loading_posters.insert(1);
        assert!(!waiting(&app, 820.));
        assert!(matches!(select(&app, "Northbound"), Msg::Load(1, _)));
        app.page = Page::Library;
        app.pending = true;
        app.results = None;
        app.library.merge(Show {
            id: 1,
            name: "Northbound".into(),
            episodes: vec![],
        });
        assert!(!waiting(&app, 820.));
        assert!(matches!(select(&app, "Northbound"), Msg::Select(1)));
    }

    #[test]
    fn discover_opens_imported_show_and_only_adds_new_matches() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().into()));
        app.page = Page::Discover;
        app.library.merge(Show {
            id: 4000,
            name: "Blue Harbor".into(),
            episodes: vec![],
        });
        app.library.tvdb.insert(4000, 333);
        app.results = Some(
            serde_json::from_value(serde_json::json!([
                {"id": 1, "name": "Blue Harbor", "externals": {"thetvdb": 333}},
                {"id": 2, "name": "Northbound"}
            ]))
            .unwrap(),
        );
        assert!(matches!(select(&app, "Blue Harbor"), Msg::Select(4000)));
        assert!(matches!(select(&app, "Northbound"), Msg::Load(2, _)));
    }

    #[test]
    fn toolbar_filters_work_with_or_without_inspector() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().into()));
        app.library.merge(Show {
            id: 1,
            name: "Blue Harbor".into(),
            episodes: vec![],
        });
        app.query = "Harbor".into();
        for (width, selected) in [(820., Some(1)), (820., None), (1280., Some(1))] {
            app.selection = selected;
            app.window = Size::new(width, 590.);
            for lang in Language::ALL {
                app.display.language = lang;
                for page in [Page::Library, Page::Discover] {
                    app.page = page;
                    if page == Page::Library && selected.is_some() {
                        // Selection now opens a dedicated page instead of a narrowed grid.
                        continue;
                    }
                    let mut sim = Simulator::with_size(Default::default(), app.window, app.view());
                    let field = sim
                        .find(Id::new(if page == Page::Discover {
                            "search"
                        } else {
                            "filter"
                        }))
                        .unwrap()
                        .visible_bounds()
                        .unwrap();
                    assert!(field.x > width / 2. && field.width > 32.);
                    if page == Page::Discover {
                        sim.find(Id::new("clear-search")).unwrap();
                    }
                    if page == Page::Discover {
                        sim.click(Id::new("genre-button")).unwrap();
                        assert!(
                            sim.into_messages()
                                .any(|m| matches!(m, Msg::GenreMenu(true)))
                        );
                    } else {
                        sim.click("To watch").unwrap();
                        assert!(
                            sim.into_messages()
                                .any(|m| matches!(m, Msg::WatchFilter(WatchFilter::Unwatched)))
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn gallery_metrics_follow_the_desktop_reference() {
        assert_eq!(gallery_geometry(1280., false, false), (32., 6, 176., 32.));
        let (inset, n, cover, gap) = gallery_geometry(1280., true, false);
        assert_eq!(n, 7);
        assert_eq!(cover * n as f32 + gap * (n - 1) as f32 + 2. * inset, 1280.);
        for width in [420., 820., 990., 1280., 1920., 2560.] {
            for discover in [true, false] {
                let (inset, n, cover, gap) = gallery_geometry(width, discover, false);
                assert!(cover >= 120.);
                assert!(
                    (cover * n as f32 + gap * (n - 1) as f32 + 2. * inset - width).abs() < 0.01
                );
            }
        }
    }

    #[test]
    fn empty_states_offer_a_direct_way_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().into()));
        app.page = Page::Library;
        assert!(matches!(
            select(&app, "Browse Discover"),
            Msg::Go(Page::Discover)
        ));
        app.page = Page::Discover;
        app.browse.page_error = Some("Offline".into());
        crate::ui_tests::snapshot(&app, "discover-offline");
        assert!(matches!(select(&app, "Retry"), Msg::RetryFeed));
        app.browse.page_error = None;
        app.results = Some(Vec::new());
        app.query = "No result".into();
        assert!(matches!(select(&app,"Open Discover"),Msg::Query(q) if q.is_empty()));
    }

    #[test]
    fn search_popover_opens_saved_titles_and_keeps_unmatched_queries() {
        let (_dir, mut app) = crate::ui_tests::fixture();
        app.library.hide_art = true;
        app.window = Size::new(980., 610.);
        app.search_open = true;
        app.calendar_filter = "north".into();
        crate::ui_tests::snapshot(&app, "search-saved");
        let mut results =
            Simulator::with_size(Default::default(), app.window, app.search_results());
        results.click("Northbound").unwrap();
        assert!(results.into_messages().any(|m| matches!(m, Msg::Select(0))));
        app.calendar_filter = "  No match  ".into();
        crate::ui_tests::snapshot(&app, "search-no-match");
        let mut results =
            Simulator::with_size(Default::default(), app.window, app.search_results());
        results.click("Open Discover").unwrap();
        assert!(
            results
                .into_messages()
                .any(|m| matches!(m,Msg::SearchDiscover(q) if q=="No match"))
        );
    }

    #[test]
    fn filtered_library_reaches_shows_beyond_first_batch() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().into()));
        app.page = Page::Library;
        app.library.hide_art = true;
        for (id, name) in [(1, "Blue Harbor"), (2, "Northbound")] {
            app.library.merge(Show {
                id,
                name: name.into(),
                episodes: vec![],
            });
        }
        app.poster_limit = 1;
        let mut sim =
            Simulator::with_size(Default::default(), Size::new(820., 590.), app.gallery());
        assert!(sim.find("Show more").is_err());
        drop(sim);
        let _ = app.update(Msg::MorePosters(1));
        assert!(app.poster_limit > 1);
        app.filter = "  noRTh  ".into();
        assert!(matches!(select(&app, "Northbound"), Msg::Select(2)));
    }
}
