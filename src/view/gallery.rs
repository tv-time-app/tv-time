use super::*;
use iced::widget::column;

const GUTTER: f32 = 18.;
const SCROLL_SPACE: f32 = 12.;
const COVER_RATIO: f32 = 1.5;
const COVER_RADIUS: f32 = 20.;
const TITLE_SIZE: f32 = 15.;
const CAPTION_SIZE: f32 = 13.;
const LABEL_GAP: f32 = 3.;
const COVER_GAP: f32 = 9.;

impl App {
    pub(super) fn gallery(&self) -> Ui<'_> {
        if self.page == Page::Discover && self.charts.visible {
            return self.chart_view();
        }
        // Use the space left by the inspector, including during a resize.
        responsive(move |size| self.shelf(size)).into()
    }

    fn genre_button(&self, wide: bool) -> Ui<'_> {
        let lang = self.display.language;
        let p = self.colors();
        let selected = self.current_genre();
        let active = selected.is_some() || self.browse.menu;
        let glyph = icon("M3 5H21L14 13V19L10 21V13Z")
            .width(17)
            .height(17)
            .style(move |_, _| svg::Style {
                color: Some(if active { p.paper } else { p.ink }),
            });
        let mut inside = row![glyph].align_y(Center).spacing(7);
        if wide && let Some(genre) = selected {
            inside = inside.push(text(genre).size(13).font(SEMIBOLD));
        }
        let target = button(container(inside).center_y(44).id("genre-button"))
            .padding([0, 14])
            .on_press(Msg::GenreMenu(true))
            .style(move |_, state| {
                let base = if active {
                    p.ink
                } else if state == button::Status::Hovered {
                    p.line
                } else {
                    p.control
                };
                button::Style {
                    text_color: if active { p.paper } else { p.ink },
                    border: iced::border::rounded(22),
                    ..Default::default()
                }
                .with_background(base)
            });
        if self.browse.menu {
            return target.into();
        }
        tooltip(
            target,
            container(text(selected.unwrap_or(lang.label("Genre"))).size(13))
                .padding(8)
                .style(move |_| bg(p.card).border(iced::border::rounded(10))),
            tooltip::Position::Bottom,
        )
        .gap(4)
        .into()
    }
    fn genre_menu(&self, height: f32) -> Ui<'_> {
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
        let compact = width
            < if lang == Language::English {
                996.
            } else {
                1170.
            };
        let inset = if compact { 20. } else { 32. };
        let available = (width - inset * 2. - SCROLL_SPACE).max(1.);
        let columns = if !discover && self.display.list {
            1.
        } else {
            ((available + GUTTER) / 156.).floor().max(1.)
        };
        let cover_width = (available + GUTTER) / columns - GUTTER;
        let mut grid = Grid::new()
            .columns(columns as usize)
            .height(iced::Shrink)
            .spacing(GUTTER);

        let mut heading = row![
            title(if discover {
                lang.label("Discover")
            } else {
                lang.label("Library")
            })
            .size(if width < 540. { 21 } else { 30 })
        ]
        .spacing(12)
        .align_y(Center);

        let ready = !self.pending && !self.query.trim().is_empty();
        let input = if discover {
            text_input(lang.label("Find a show"), &self.query)
                .id("search")
                .on_input(Msg::Query)
                .on_submit_maybe(ready.then_some(Msg::Search))
        } else {
            text_input(lang.label("Filter shows"), &self.filter)
                .id("filter")
                .on_input(Msg::Filter)
        }
        .size(15)
        .line_height(iced::Pixels(20.))
        .padding([12, 18])
        .width(if discover && compact || width < 810. {
            iced::Length::Fill
        } else {
            270.into()
        })
        .style(|t, state| {
            let p = Colors::of(t);
            let ring = match state {
                text_input::Status::Focused { .. } => p.ink,
                text_input::Status::Hovered => p.muted,
                _ => Color::TRANSPARENT,
            };
            text_input::Style {
                background: p.card.into(),
                border: iced::border::rounded(22).color(ring).width(1.),
                placeholder: p.muted,
                value: p.ink,
                icon: p.muted,
                selection: p.control,
            }
        });

        let mut actions = row![].spacing(10).align_y(Center);
        if discover && !self.services.client_id.trim().is_empty() && width > 600. {
            actions = actions.push(if self.metadata.trending {
                ghost(
                    lang.label(if self.browse.genre.is_some() {
                        "Browse"
                    } else {
                        "On TV this week"
                    }),
                    Msg::Query(String::new()),
                )
            } else {
                ghost(
                    lang.label("Trending"),
                    metadata::msg(metadata::Event::Trending),
                )
            });
        }
        actions = actions.push(input);
        if !discover {
            let current = self.watch_filter;
            let next = current.next();
            let label = row![
                icon("M4 6H20M7 12H17M10 18H14").width(16).height(16),
                text(lang.label(current.label()))
                    .size(14)
                    .font(SEMIBOLD)
                    .shaping(text::Shaping::Auto)
            ]
            .align_y(Center)
            .spacing(8);
            let filter = button(
                container(label)
                    .center_x(if lang == Language::English { 130 } else { 154 })
                    .center_y(44),
            )
            .padding(0)
            .style(|t, s| paint(t, CONTROL, s))
            .on_press(Msg::WatchFilter(next));
            actions = actions.push(
                tooltip(
                    filter,
                    container(text(lang.label(next.label())).size(13))
                        .padding(8)
                        .style(|t| bg(Colors::of(t).card).border(iced::border::rounded(9))),
                    tooltip::Position::Bottom,
                )
                .gap(5),
            );
        }
        actions = actions.push(self.genre_button(width >= 970.));
        let mut empty = None;
        let mut more = false;
        // Adding a result also sets pending. Keep existing hits interactive and
        // never cover local library results or a completed empty/error state.
        let waiting = discover
            && (self.pending || self.browse.waiting || self.browse.loading)
            && self.results.is_none()
            && self.error.is_none();
        if waiting {
            if !compact {
                heading = heading.push(skeleton(104., 10., 5.));
            }
            // Fill just the visible shelf. The same grid computes the final layout.
            let rows = ((size.height - 80.) / (cover_width * COVER_RATIO + GUTTER + 48.))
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
                if !compact && !filtered.is_empty() {
                    heading =
                        heading.push(if self.query.is_empty() && self.browse.genre.is_none() {
                            note(if self.metadata.trending {
                                lang.label("Trending on Trakt")
                            } else {
                                lang.label("On TV this week")
                            })
                        } else {
                            count_label(lang, filtered.len())
                        });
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
                    grid = grid.push(tile(
                        cover_width,
                        hit.id,
                        &hit.name,
                        poster,
                        !self.library.hide_art && self.loading_posters.contains(&hit.id),
                        caption,
                        message,
                    ));
                }
            }
        } else {
            let shows = self.visible_shows();
            if shows.is_empty() && !self.genres.loading() {
                empty = Some(lang.label("No shows match this filter."));
            }
            heading = heading.push(count_label(lang, self.library.shows.len()));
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
                    grid = grid.push(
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
                    );
                    continue;
                }
                grid = grid.push(tile(
                    cover_width,
                    show.id,
                    &show.name,
                    self.cached_cover(show.id),
                    false,
                    caption,
                    Some(Msg::Select(show.id)),
                ));
            }
        }

        let mut body = column![].width(Fill).spacing(18);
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
        if discover {
            body = body.push(ghost(
                lang.label("Weekly movie chart"),
                Msg::Chart(charts::Event::Open),
            ));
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
        if !compact || !discover && width >= 810. {
            heading = heading.push(space().width(Fill));
        }
        let stacked = width
            < if lang == Language::English {
                620.
            } else {
                748.
            };
        let panel = if stacked {
            column![heading, actions, scroll].spacing(14)
        } else {
            column![heading.push(actions), scroll].spacing(20)
        };
        let shelf: Ui = container(panel)
            .padding(iced::Padding::default().top(16).left(inset).right(inset))
            .width(Fill)
            .height(Fill)
            .style(|t| bg(Colors::of(t).paper))
            .into();
        if !self.browse.menu {
            return shelf;
        }
        let top = if stacked { 116. } else { 66. };
        stack![
            shelf,
            opaque(mouse_area(space().width(Fill).height(Fill)).on_press(Msg::GenreMenu(false))),
            container(opaque(self.genre_menu(size.height - top - 18.)))
                .padding(iced::Padding::default().right(inset).top(top))
                .align_right(Fill)
        ]
        .into()
    }

    fn cached_cover(&self, id: u64) -> Option<image::Handle> {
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

fn count_label<'a>(lang: Language, count: usize) -> Text<'a> {
    note(lang.shows(count)).font(MONO).size(13)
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
    let short = truncate(name, (width / 8.4).floor() as usize);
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
            tooltip::Position::Top,
        )
        .gap(6)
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
        for width in [460., 820., 1280.] {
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
    fn controls_work_below_toolbar_with_or_without_inspector() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().into()));
        app.library.merge(Show {
            id: 1,
            name: "Blue Harbor".into(),
            episodes: vec![],
        });
        app.query = "Harbor".into();
        for width in [460., 820., 1280.] {
            for lang in Language::ALL {
                app.display.language = lang;
                for (page, label) in [(Page::Library, "All shows"), (Page::Discover, "Search")] {
                    app.page = page;
                    let mut sim = Simulator::with_size(
                        Default::default(),
                        Size::new(width, 536.),
                        app.gallery(),
                    );
                    assert!(sim.find(lang.label("Search")).is_err());
                    if page == Page::Discover {
                        sim.click(Id::new("genre-button")).unwrap();
                        assert!(
                            sim.into_messages()
                                .any(|m| matches!(m, Msg::GenreMenu(true)))
                        );
                    } else {
                        sim.click(lang.label(label)).unwrap();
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
