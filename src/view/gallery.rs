use super::*;
use iced::widget::column;

const GUTTER: f32 = 18.;
const SCROLL_SPACE: f32 = 12.;

impl App {
    pub(super) fn gallery(&self) -> Ui<'_> {
        // Use the space left by the inspector, including during a resize.
        responsive(move |size| self.shelf(size.width)).into()
    }

    fn shelf(&self, width: f32) -> Ui<'_> {
        let discover = self.page == Page::Discover;
        if !discover && self.library.shows.is_empty() {
            return empty_library();
        }
        let compact = width < 710.;
        let inset = if compact { 20. } else { 32. };
        let available = (width - inset * 2. - SCROLL_SPACE).max(1.);
        let columns = ((available + GUTTER) / 190.).floor().max(1.);
        let cover_width = (available + GUTTER) / columns - GUTTER;
        let mut grid = Grid::new()
            .columns(columns as usize)
            .height(iced::Shrink)
            .spacing(GUTTER);

        let mut heading = row![title(if discover { "Discover" } else { "Library" })]
            .spacing(12)
            .align_y(Center);

        let ready = !self.pending && !self.query.trim().is_empty();
        let input = if discover {
            text_input("Find a show", &self.query)
                .id("search")
                .on_input(Msg::Query)
                .on_submit_maybe(ready.then_some(Msg::Search))
        } else {
            text_input("Filter shows", &self.filter)
                .id("filter")
                .on_input(Msg::Filter)
        }
        .size(15)
        .line_height(iced::Pixels(20.))
        .padding([12, 18])
        .width(if compact {
            iced::Length::Fill
        } else {
            270.into()
        })
        .style(|_, state| {
            let ring = match state {
                text_input::Status::Focused { .. } => INK,
                text_input::Status::Hovered => MUTED,
                _ => CLEAR,
            };
            text_input::Style {
                background: CARD.into(),
                border: iced::border::rounded(22).color(ring).width(1.),
                placeholder: MUTED,
                value: INK,
                icon: MUTED,
                selection: CONTROL,
            }
        });

        let mut actions = row![input].spacing(10).align_y(Center);
        let primary = if discover {
            action("Search", ready.then_some(Msg::Search), FIRE, CARD)
        } else {
            action("+  Add show", Some(Msg::Go(Page::Discover)), FIRE, CARD)
        };
        actions = actions.push(primary.padding([13, 20]));

        let mut empty = None;
        let mut more = false;
        if discover {
            if self.pending {
                empty = Some("Loading from TVmaze…");
            }
            if let Some(hits) = &self.results {
                if !self.pending && hits.is_empty() {
                    empty = Some("No matches. Try another title.");
                }
                if !compact && !hits.is_empty() {
                    heading = heading.push(if self.query.is_empty() {
                        note("Airing today in the US")
                    } else {
                        count_label(hits.len())
                    });
                }
                for hit in hits {
                    let saved = hit.saved_id(&self.library);
                    let (caption, message) = if let Some(id) = saved {
                        ("In library".to_owned(), Some(Msg::Select(id)))
                    } else {
                        let details = hit.description();
                        let first = details.split("  ·  ").next().unwrap_or_default();
                        let caption = if first.is_empty() {
                            "+  Add to library".to_owned()
                        } else {
                            format!("+  Add   ·   {first}")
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
                        caption,
                        message,
                    ));
                }
            } else if !self.pending && self.error.is_none() {
                empty = Some("Enter a title and press Return to search.");
            }
        } else {
            let shows = self.visible_shows();
            if shows.is_empty() {
                empty = Some("No shows match this filter.");
            }
            if !compact {
                heading = heading.push(count_label(shows.len()));
            }
            more = shows.len() > self.poster_limit;
            for show in shows.into_iter().take(self.poster_limit) {
                let mut watched = 0;
                let mut total = 0;
                for episode in &show.episodes {
                    if !episode.special || self.library.specials {
                        total += 1;
                        watched += usize::from(episode.marks.watched_at.is_some());
                    }
                }
                let caption = if total == 0 {
                    "No episodes yet".to_owned()
                } else {
                    format!("{watched} of {total} watched")
                };
                grid = grid.push(tile(
                    cover_width,
                    show.id,
                    &show.name,
                    self.cached_cover(show.id),
                    caption,
                    Some(Msg::Select(show.id)),
                ));
            }
        }

        let mut body = column![].width(Fill).spacing(18);
        if let Some(status) = empty {
            body = body.push(note(status));
            if !discover {
                body = body.push(action(
                    "Clear filter",
                    Some(Msg::Filter(String::new())),
                    CONTROL,
                    INK,
                ));
            }
        }
        if discover && self.error.is_some() && !self.pending && self.query.is_empty() {
            body = body.push(ghost("Retry", Msg::Go(Page::Discover)));
        }
        body = body.push(grid);
        if more {
            body = body.push(
                container(action("Show more", Some(Msg::MorePosters), CONTROL, INK)).center_x(Fill),
            );
        }
        body = body.push(ghost("TVmaze  ·  CC BY-SA", Msg::Credit));

        let scroll = scroll_area(
            container(body)
                .width(Fill)
                .padding(iced::Padding::default().right(SCROLL_SPACE).bottom(24)),
        )
        .width(Fill)
        .height(Fill)
        .id("gallery");

        if !compact {
            heading = heading.push(space().width(Fill));
        }
        container(column![heading.push(actions), scroll].spacing(24))
            .padding(iced::Padding::default().top(16).left(inset).right(inset))
            .width(Fill)
            .height(Fill)
            .style(|_| bg(PAPER))
            .into()
    }

    fn cached_cover(&self, id: u64) -> Option<image::Handle> {
        if self.library.hide_art {
            return None;
        }
        self.cached("poster", id).map(image::Handle::from_path)
    }
}

fn empty_library<'a>() -> Ui<'a> {
    let covers = row![print(1, "", 78.), print(0, "", 96.), print(3, "", 78.)]
        .spacing(10)
        .align_y(Center);
    let choices = row![
        action("+  Add show", Some(Msg::Go(Page::Discover)), FIRE, CARD),
        action(
            "Sync & backups",
            Some(Msg::Go(Page::Connections)),
            CARD,
            INK
        ),
    ]
    .spacing(10);
    let introduction = column![
        covers,
        title("Your library"),
        note("Add a show or bring your history over from Trakt or a backup."),
        choices,
    ]
    .spacing(18)
    .align_x(Center);
    container(introduction)
        .center(Fill)
        .padding(20)
        .style(|_| bg(PAPER))
        .into()
}

fn count_label<'a>(count: usize) -> Text<'a> {
    note(format!(
        "{count} {}",
        if count == 1 { "show" } else { "shows" }
    ))
    .font(MONO)
    .size(13)
}

fn tile<'a>(
    width: f32,
    id: u64,
    name: &'a str,
    poster: Option<image::Handle>,
    caption: String,
    message: Option<Msg>,
) -> Ui<'a> {
    let cover: Ui = match poster {
        Some(handle) => image(handle)
            .content_fit(ContentFit::Cover)
            .border_radius(20)
            .width(Fill)
            .height(width * 1.5)
            .into(),
        None => print(id, name, width),
    };
    let short = truncate(name, (width / 8.4).floor() as usize);
    let info = column![
        text(short.clone())
            .font(SEMIBOLD)
            .size(15)
            .wrapping(text::Wrapping::None),
        text(caption)
            .size(13)
            .color(MUTED)
            .wrapping(text::Wrapping::None)
    ]
    .spacing(3)
    .width(Fill)
    .clip(true);
    let hit = button(column![cover, info].spacing(9))
        .width(Fill)
        .padding(0)
        .on_press_maybe(message)
        .style(|_, status| button::Style {
            text_color: match status {
                button::Status::Pressed => ACCENT,
                button::Status::Hovered => LAGOON,
                button::Status::Disabled => MUTED,
                _ => INK,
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
                .style(|_| bg(CARD).border(iced::border::rounded(14))),
            tooltip::Position::Top,
        )
        .gap(6)
        .into()
    }
}

// Original screen prints for offline or posterless shows. Keep user-provided
// names in native text, separate from the static vector markup.
fn print<'a>(id: u64, name: &str, width: f32) -> Ui<'a> {
    let (paper, ink, print) = match id % 6 {
        0 => (
            "#193F36",
            color!(0xF9E6A0),
            r##"
        <circle fill="#F9E6A0" cx="70" cy="168" r="49"/>
        <path fill="#95BD82" d="M0 249 104 115 141 159 168 138 200 174V300H0Z"/>
        <path fill="#408070" d="M0 153 95 251 181 153 200 171V300H0Z"/>
        <path fill="#102E29" d="M0 222 37 253 120 179 200 254V300H0Z"/>
        <path fill="none" stroke="#F9E6A0" stroke-width="2" d="M95 300C117 248 206 251 128 226S123 208 135 202"/>"##,
        ),
        1 => (
            "#ABD4E7",
            color!(0x142D53),
            r##"
        <circle fill="#F4B652" cx="140" cy="143" r="36"/>
        <path fill="#3474A1" d="M0 155Q45 127 97 166T200 165V300H0Z"/>
        <path fill="#194575" d="M0 180Q28 222 114 198T200 176V300H0Z"/>
        <path fill="#FFF3CA" d="M42 213 92 204V138ZM96 203 142 191 96 124ZM41 219 148 199 128 223 56 231Z"/>
        <path fill="#142D53" d="M0 243Q72 211 123 237T200 216V300H0Z"/>
        <path fill="none" stroke="#ABD4E7" stroke-width="2" d="M11 277l71-13m-30 20 102-18M83 253l38-7"/>"##,
        ),
        2 => (
            "#F5C3B7",
            color!(0x4B1931),
            r##"
        <circle fill="#FEF3D0" cx="60" cy="156" r="40"/>
        <path fill="#AC5363" d="M0 167 57 137V300H0ZM95 250V124L180 164V300H95Z"/>
        <path fill="#4B1931" d="M57 137 82 156V300H57ZM95 124 64 150V300H95ZM118 300V221L200 168V300Z"/>
        <path fill="none" stroke="#F5C3B7" stroke-width="2" d="M105 130V300M115 135V300M125 140V215M135 145V208M145 150V201M155 155V195M165 160V188M175 165V182"/>
        <path fill="#701F40" d="M0 208 118 247V300H0Z"/>"##,
        ),
        3 => (
            "#F5D375",
            color!(0x412918),
            r##"
        <circle fill="#FFF3D2" cx="111" cy="208" r="82"/>
        <path fill="#C26037" d="M0 211Q54 159 146 204T200 162V300H0Z"/>
        <path fill="#412918" d="M0 256Q53 273 129 220T200 185V300H0Z"/>
        <path fill="#412918" d="M64 267V135H73V267ZM41 185 68 99 96 185ZM32 219 68 128 105 219Z"/>"##,
        ),
        4 => (
            "#3E2C6B",
            color!(0xF8DDF6),
            r##"
        <circle fill="#F8DDF6" cx="94" cy="175" r="53"/>
        <path fill="none" stroke="#BB9CDD" stroke-width="1.5" d="M90 115V96M105 119L122 94M127 140L163 102M140 150L190 126M52 136L18 101M41 160L7 143"/>
        <path fill="#9874BF" d="M0 150Q42 154 79 216T200 204V300H0Z"/>
        <path fill="#201941" d="M0 246Q40 249 118 192T200 178V300H0Z"/>
        <path fill="#533880" d="M0 235Q62 219 112 251T200 258V300H0Z"/>"##,
        ),
        _ => (
            "#C4D9AC",
            color!(0x153636),
            r##"
        <circle fill="#F9F0C3" cx="123" cy="151" r="51"/>
        <path fill="#668B69" d="M0 194 200 152V300H0Z"/>
        <path fill="#153636" d="M0 151 200 240V300H0Z"/>
        <path fill="none" stroke="#C4D9AC" stroke-width="2" d="M0 164 200 253M0 179 200 268M0 194 200 283M0 209 200 298M0 224 200 313M0 239 200 328M0 254 200 343M0 269 200 358M0 284 200 373"/>"##,
        ),
    };
    let svg_data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 300" width="200" height="300">
        <defs><clipPath id="bounds"><rect width="200" height="300" rx="{}"/></clipPath></defs>
        <g clip-path="url(#bounds)"><rect width="200" height="300" fill="{paper}"/>{print}</g></svg>"#,
        (4000. / width).min(32.)
    );
    let art = svg(svg::Handle::from_memory(svg_data.into_bytes()))
        .width(Fill)
        .height(Fill)
        .content_fit(ContentFit::Fill);
    let label = if name.chars().count() <= 28 {
        name.to_owned()
    } else {
        let cut = truncate(name, 28);
        match cut.rsplit_once(' ') {
            Some((prefix, _)) if prefix.chars().count() > 15 => format!("{prefix}…"),
            _ => cut,
        }
    };
    let longest = label
        .split_whitespace()
        .map(|word| word.chars().count())
        .max()
        .unwrap_or(0);
    let scale = match label.chars().count() {
        0..=10 => 0.159_f32,
        11..=17 => 0.127,
        _ => 0.113,
    }
    .min((1.24 / longest.max(1) as f32).max(0.09));
    let lettering = text(label)
        .font(DISPLAY)
        .size(width * scale)
        .line_height(1.05)
        .color(ink)
        .wrapping(text::Wrapping::WordOrGlyph)
        .center();
    stack![
        art,
        container(lettering)
            .padding(
                iced::Padding::default()
                    .top(width * 0.105)
                    .left(width * 0.055)
                    .right(width * 0.055)
            )
            .width(Fill)
            .align_x(Center)
            .height(width * 0.56)
            .clip(true)
    ]
    .width(width)
    .height(width * 1.5)
    .clip(true)
    .into()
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
        assert!(matches!(select(&app, "Show more"), Msg::MorePosters));
        app.filter = "  noRTh  ".into();
        assert!(matches!(select(&app, "Northbound"), Msg::Select(2)));
    }
}
