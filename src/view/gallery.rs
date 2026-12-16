use super::*;
use iced::widget::column;

const GUTTER: f32 = 18.;
const SCROLL_SPACE: f32 = 12.;
const COVER_RATIO: f32 = 1.5;
const COVER_RADIUS: f32 = 24.;
const TITLE_SIZE: f32 = 15.;
const CAPTION_SIZE: f32 = 13.;
const LABEL_GAP: f32 = 3.;
const COVER_GAP: f32 = 9.;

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

    pub(super) fn genre_menu(&self, height: f32) -> Ui<'_> {
        let p = self.colors();
        let lang = self.display.language;
        let chosen = self.current_genre();
        let mut items = column![].spacing(2);
        let options = self.genre_options();
        let menu_height = (12. + (options.len() + 1) as f32 * 36.).min(height.clamp(100., 358.));
        for value in std::iter::once(None).chain(options.into_iter().map(Some)) {
            let selected = value == chosen;
            let mut label = row![
                text(value.unwrap_or(lang.label("All genres")))
                    .size(14)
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
                            if selected || state == button::Status::Hovered {
                                p.line
                            } else {
                                Color::TRANSPARENT
                            },
                        )
                    }),
            );
        }
        container(scroll_area(items).height(Fill))
            .padding(6)
            .width(208)
            .height(menu_height)
            .style(move |_| container::Style {
                background: Some(p.card.into()),
                border: iced::border::rounded(15).width(1).color(p.line),
                shadow: iced::Shadow {
                    color: Color::BLACK.scale_alpha(0.22),
                    offset: iced::Vector::new(0., 8.),
                    blur_radius: 24.,
                },
                ..Default::default()
            })
            .into()
    }
    fn shelf(&self, size: Size) -> Ui<'_> {
        let width = size.width;
        let lang = self.display.language;
        let discover = self.page == Page::Discover;
        let (inset, columns, cover_width) =
            gallery_geometry(width, lang, !discover && self.display.list);
        let mut grid = Grid::new()
            .columns(columns as usize)
            .height(iced::Shrink)
            .spacing(GUTTER);

        let mut empty = None;
        let mut more = false;
        // Adding a result also sets pending. Keep existing hits interactive and
        // never cover local library results or a completed empty/error state.
        let waiting = discover
            && (self.pending || self.browse.waiting || self.browse.loading)
            && self.results.is_none()
            && self.error.is_none();
        if waiting {
            // Fill just the visible shelf. The same grid computes the final layout.
            let rows = ((size.height - 8.) / (cover_width * COVER_RATIO + GUTTER + 48.))
                .ceil()
                .clamp(1., 4.) as usize;
            for i in 0..columns as usize * rows {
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
                    empty = Some(lang.label("No matches. Try another title."));
                }
                for hit in filtered.into_iter().take(self.browse.limit) {
                    let saved = hit.saved_id(&self.library);
                    let (caption, message) = if let Some(id) = saved {
                        (lang.label("In library").to_owned(), Some(Msg::Select(id)))
                    } else {
                        let details = hit.description();
                        let first = details.split("  ·  ").next().unwrap_or_default();
                        let caption = if first.is_empty() {
                            lang.label("+  Add to library").to_owned()
                        } else {
                            format!("{}   ·   {first}", lang.label("+  Add"))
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
                empty = Some(lang.label("No shows match this filter."));
            }
            let now = Utc::now();
            more = shows.len() > self.poster_limit;
            for show in shows.into_iter().take(self.poster_limit) {
                let (watched, total) = self.aired_progress(show, now);
                let caption = if total == 0 {
                    lang.label("No episodes yet").to_owned()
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

        let mut body = column![].width(Fill).spacing(18);
        if discover && self.query.is_empty() && !self.library.hide_art {
            let height = (width * 0.275).min(size.height * 0.48);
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
                            .border_radius(24)
                            .content_fit(ContentFit::Cover)
                            .into()
                    } else {
                        skeleton(Fill, height, 24.)
                    };
                let overlay = container(
                    row![
                        column![
                            button(
                                text(hit.name.clone())
                                    .font(SEMIBOLD)
                                    .size(24)
                                    .color(Color::WHITE)
                            )
                            .padding(0)
                            .style(button::text)
                            .on_press_maybe((!self.pending).then_some(message.clone())),
                            text(hit.description()).size(13).color(Color::WHITE)
                        ]
                        .spacing(5)
                        .width(Fill),
                        action(
                            if saved.is_some() {
                                "In library"
                            } else {
                                "Follow"
                            },
                            (!self.pending).then_some(message),
                            FIRE
                        )
                    ]
                    .align_y(Center),
                )
                .align_bottom(height)
                .padding(24)
                .width(Fill)
                .style(|_| {
                    container::Style::default()
                        .background(
                            iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                                .add_stop(0., Color::TRANSPARENT)
                                .add_stop(1., Color::BLACK.scale_alpha(0.8)),
                        )
                        .border(iced::border::rounded(24))
                });
                body = body
                    .push(stack![bg_image, overlay].height(height).width(Fill))
                    .push(
                        text(if self.metadata.trending {
                            "Trending now"
                        } else {
                            "New this week"
                        })
                        .font(SEMIBOLD)
                        .size(16),
                    );
            } else if waiting {
                body = body.push(skeleton(Fill, height, 24.));
            }
        }

        if !discover && self.genres.loading() && self.browse.library_genre.is_some() {
            body = body.push(skeleton(Fill, 4, 2.));
        }
        if let Some(status) = empty {
            body = body.push(note(status));
            if discover && self.browse.genre.is_some() {
                body = body.push(ghost(lang.label("All genres"), Msg::Genre(None)));
            } else if !discover {
                body = body.push(action(
                    lang.label("Clear filter"),
                    Some(Msg::ClearFilters),
                    CONTROL,
                ));
            }
        }
        if discover && self.error.is_some() && !self.pending {
            body = body.push(ghost(lang.label("Retry"), Msg::Go(Page::Discover)));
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
            let mut next = row![].spacing(GUTTER);
            for i in 0..columns as usize {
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

        let scroll: Ui<'_> = if !discover && self.library.shows.is_empty() {
            empty_library(lang)
        } else {
            scroll.into()
        };
        container(scroll)
            .padding(iced::Padding::default().top(8).left(inset).right(inset))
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

fn empty_library<'a>(lang: Language) -> Ui<'a> {
    let choices = row![action(
        lang.label("+  Add show"),
        Some(Msg::Go(Page::Discover)),
        FIRE
    ),]
    .spacing(10);
    let introduction = column![
        title("Your library is empty").size(26),
        note(lang.label("Add a show or import your history in Settings.")),
        choices,
    ]
    .spacing(18)
    .align_x(Center);
    container(introduction)
        .center(Fill)
        .padding(20)
        .style(|t| bg(Colors::of(t).paper))
        .into()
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
    let short = single_line(name, width - 27., TITLE_SIZE, SEMIBOLD);
    let info = column![
        text(short.clone())
            .font(SEMIBOLD)
            .size(TITLE_SIZE)
            .wrapping(text::Wrapping::None),
        text(caption)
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
    let fraction = seen as f32 / total.max(1) as f32;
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

fn gallery_geometry(width: f32, lang: Language, list: bool) -> (f32, f32, f32) {
    let compact = width
        < if lang == Language::English {
            996.
        } else {
            1170.
        };
    let inset = if compact { 16. } else { 32. };
    let available = (width - inset * 2. - SCROLL_SPACE).max(1.);
    let columns = if list {
        1.
    } else {
        ((available + GUTTER) / 185.).floor().max(1.)
    };
    let cover_width = (available + GUTTER) / columns - GUTTER;
    (inset, columns, cover_width)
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
        let (inset, columns, width) = gallery_geometry(size.width, self.display.language, false);
        let mut grid = Grid::new()
            .columns(columns as usize)
            .height(iced::Shrink)
            .spacing(GUTTER);
        let mut body = column![].spacing(12);
        if let Some(error) = &charts.error {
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
                let saved = false;
                let watched = charts.is_watched(movie);
                grid = grid.push(hover(
                    card,
                    self.poster_actions(
                        "movie",
                        index as u64,
                        width * COVER_RATIO,
                        saved,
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
                body = body.push(note("No matching movies."));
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
        .padding(iced::Padding::default().top(8).left(inset).right(inset))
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
