//! First-run selection lives only until the user follows shows or skips.
use super::*;
use iced::widget::column;

#[derive(Default)]
pub(crate) struct Welcome {
    pub active: bool,
    selected: Vec<Hit>,
    pub(crate) adding: bool,
}
#[derive(Clone, Debug)]
pub(crate) enum Intro {
    Toggle(u64),
    Skip,
    Follow,
    Retry,
    Added(u64, Vec<Result<Show, String>>),
}
impl App {
    pub(crate) fn first_run(&mut self) -> Task<Msg> {
        if self.library.shows.is_empty()
            && self.store.as_ref().is_some_and(|s| {
                !s.dir.join("library.json").exists() && !s.dir.join("welcome.done").exists()
            })
        {
            self.welcome.active = true;
            return self.start_trending();
        }
        Task::none()
    }
    pub(crate) fn intro(&mut self, event: Intro) -> Task<Msg> {
        match event {
            Intro::Toggle(id) if !self.welcome.adding => {
                let v = &mut self.welcome.selected;
                if let Some(i) = v.iter().position(|h| h.id == id) {
                    v.remove(i);
                } else if let Some(hit) = self.results.iter().flatten().find(|h| h.id == id) {
                    v.push(hit.clone())
                }
            }
            Intro::Retry => return self.query_changed(self.query.clone()),
            Intro::Follow if !self.welcome.adding && !self.welcome.selected.is_empty() => {
                let Ok(client) = self.client.clone() else {
                    self.error = Some("Reconnect to follow your shows.".into());
                    return Task::none();
                };
                self.cancel();
                self.welcome.adding = true;
                let token = self.request;
                let list = self.welcome.selected.clone();
                let app_id = self.services.client_id.clone();
                use iced::futures::{StreamExt, stream};
                return Task::perform(
                    async move {
                        stream::iter(list)
                            .map(move |hit| {
                                let client = client.clone();
                                let app_id = app_id.clone();
                                async move {
                                    if let Some(tid) = hit.id.checked_sub(migration::TRAKT_BASE) {
                                        let api = trakt::Api::new(&app_id, None)?;
                                        migration::trakt_show(&api, tid, &hit.name).await
                                    } else {
                                        provider::load(client, hit.id, hit.name).await
                                    }
                                }
                            })
                            .buffered(3)
                            .collect::<Vec<_>>()
                            .await
                    },
                    move |result| Msg::Intro(Intro::Added(token, result)),
                );
            }
            Intro::Added(token, rows) if token == self.request && self.welcome.adding => {
                self.welcome.adding = false;
                let mut shows = vec![];
                for row in rows {
                    match row {
                        Ok(show) => shows.push(show),
                        Err(e) => {
                            self.error = Some(format!("Couldn't follow all shows. Try again. {e}"));
                            return Task::none();
                        }
                    }
                }
                let hits = self.welcome.selected.clone();
                if self.commit(|library| {
                    for (hit, show) in hits.iter().zip(shows) {
                        if let Some(id) = hit.tvdb() {
                            library.tvdb.insert(show.id, id);
                        }
                        library.merge(show);
                    }
                }) {
                    for hit in hits {
                        self.genres
                            .remember(hit.id, hit.genres, self.store.as_ref());
                    }
                    return self.intro(Intro::Skip);
                }
            }
            Intro::Skip if !self.welcome.adding => {
                if let Some(store) = &self.store {
                    let _ = std::fs::write(store.dir.join("welcome.done"), b"1");
                }
                self.welcome = Welcome::default();
                self.query.clear();
                self.results = None;
                return self.update(Msg::Go(Page::Schedule));
            }
            _ => {}
        }
        Task::none()
    }
    pub(super) fn welcome_view(&self) -> Ui<'_> {
        let p = self.colors();
        let w = &self.welcome;
        let count = w.selected.len();
        let width = (self.window.width - 84.).min(980.);
        let n = if width < 830. { 5 } else { 6 };
        let tile = ((width - 22. * (n - 1) as f32) / n as f32).floor();
        let h = (tile * 1.48).round();
        let mut board = column![].spacing(20).width(Fill);
        let hits = self.results.as_deref().unwrap_or_default();
        if self.pending || self.browse.waiting || w.adding {
            for _ in 0..2 {
                board = board.push(
                    row((0..n).map(|_| {
                        column![skeleton(tile, h, 18.), skeleton(tile * 0.75, 12, 5.)]
                            .spacing(10)
                            .into()
                    }))
                    .spacing(22),
                )
            }
        } else if self.error.is_some() || self.browse.page_error.is_some() || hits.is_empty() {
            board = board.push(
                container(
                    column![
                        note(
                            self.error
                                .as_ref()
                                .or(self.browse.page_error.as_ref())
                                .cloned()
                                .unwrap_or_else(|| "No matches. Try a different title.".into())
                        ),
                        ghost("Try again", Msg::Intro(Intro::Retry))
                    ]
                    .spacing(12)
                    .align_x(Center),
                )
                .center(Fill),
            )
        } else {
            for chunk in hits
                .chunks(n)
                .take(if self.query.is_empty() { 2 } else { 6 })
            {
                let mut cards = row![].spacing(22);
                for hit in chunk {
                    let on = w.selected.iter().any(|h| h.id == hit.id);
                    let art: Ui = match self.posters.get(&hit.id) {
                        Some(pic) => image(pic.clone())
                            .width(tile)
                            .height(h)
                            .border_radius(18)
                            .content_fit(ContentFit::Cover)
                            .into(),
                        None => skeleton(tile, h, 18.),
                    };
                    let mark = container(
                        text(if on { "✓" } else { "+" })
                            .size(15)
                            .font(SEMIBOLD)
                            .color(Color::BLACK),
                    )
                    .center(23)
                    .style(move |_| {
                        bg(Color::WHITE.scale_alpha(if on { 1. } else { 0.85 }))
                            .border(iced::border::rounded(16))
                    });
                    let overlay = container(mark)
                        .padding(10)
                        .align_right(tile)
                        .height(h)
                        .style(move |_| {
                            container::Style::default().border(
                                iced::border::rounded(18)
                                    .width(if on { 3. } else { 0. })
                                    .color(p.ink),
                            )
                        });
                    cards = cards.push(
                        button(
                            column![
                                stack![art, overlay],
                                text(single_line(&hit.name, tile, 14., SEMIBOLD))
                                    .font(SEMIBOLD)
                                    .size(14),
                                note(single_line(&hit.description(), tile, 12., BODY)).size(12)
                            ]
                            .spacing(5),
                        )
                        .padding(0)
                        .width(tile)
                        .style(button::text)
                        .on_press(Msg::Intro(Intro::Toggle(hit.id))),
                    );
                }
                board = board.push(cards)
            }
        }
        let caption = if w.adding {
            "Adding shows…".into()
        } else if count == 1 {
            "Follow 1 show".into()
        } else {
            format!("Follow {count} shows")
        };
        let footer = container(
            row![
                action(
                    "Skip for now",
                    (!w.adding).then_some(Msg::Intro(Intro::Skip)),
                    CLEAR
                ),
                action(
                    &caption,
                    (!w.adding && count > 0).then_some(Msg::Intro(Intro::Follow)),
                    FIRE
                )
            ]
            .align_y(Center),
        )
        .style(glass::surface)
        .padding(3);
        let search: Ui = if w.adding {
            space().into()
        } else {
            self.top_search()
        };
        container(
            column![
                row![
                    column![
                        title("Follow your first shows").size(29),
                        note("Choose a few to see new episodes on your calendar.")
                    ]
                    .spacing(6)
                    .width(Fill),
                    container(search).width(236)
                ]
                .align_y(Center),
                scroll_area(board).height(Fill).id("gallery"),
                container(footer).center_x(Fill)
            ]
            .spacing(22)
            .width(width + 12.),
        )
        .padding([18, 16])
        .center(Fill)
        .into()
    }
}
