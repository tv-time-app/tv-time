use super::*;
use crate::integrations::{Event as E, Selection, msg};
use crate::sources::Engine;
use crate::transfers::{Command, Input, Kind};
use iced::widget::column;

fn control<'a>(label: &str, event: E, enabled: bool, primary: bool) -> Button<'a, Msg> {
    action(
        label,
        enabled.then(|| msg(event)),
        if primary { FIRE } else { CONTROL },
    )
}

fn field<'a>(hint: &str, value: &str) -> TextInput<'a, Msg> {
    text_input(hint, value)
        .size(15)
        .padding([10, 14])
        .style(|t, status| {
            let p = Colors::of(t);
            let border = iced::border::rounded(14);
            text_input::Style {
                background: p.control.into(),
                border: match status {
                    text_input::Status::Focused { .. } => border.width(1.5).color(p.ink),
                    text_input::Status::Hovered => border.width(1).color(p.muted),
                    _ => border,
                },
                value: p.ink,
                icon: p.muted,
                placeholder: p.muted,
                selection: p.muted.scale_alpha(0.3),
            }
        })
}

fn card<'a>(body: Column<'a, Msg>) -> Ui<'a> {
    container(body.spacing(16).width(Fill))
        .padding(24)
        .width(Fill)
        .style(|t| bg(Colors::of(t).card).border(iced::border::rounded(28)))
        .into()
}

fn heading<'a>(label: &str) -> Row<'a, Msg> {
    row![
        text(label.to_owned()).size(17).font(SEMIBOLD),
        space().width(Fill)
    ]
    .align_y(Center)
    .spacing(8)
}

fn page<'a>(name: &str, content: Column<'a, Msg>) -> Ui<'a> {
    let header = row![
        title(name),
        space().width(Fill),
        action("Done", Some(Msg::Go(Page::Schedule)), CARD)
    ]
    .align_y(Center);
    let inner = column![header, content.spacing(16)]
        .spacing(20)
        .width(Fill)
        .max_width(752);
    container(scroll_area(container(inner).center_x(Fill).padding([20, 32])).height(Fill))
        .width(Fill)
        .height(Fill)
        .style(|t| bg(Colors::of(t).paper))
        .into()
}

impl App {
    pub(super) fn connections(&self) -> Ui<'_> {
        let s = &self.services;
        let idle = s.busy.is_none() && s.preview.is_none();
        let mut content = column![];
        if let Some(wait) = s.busy {
            let mut progress = row![note(wait).width(Fill)].align_y(Center).spacing(12);
            if s.code.is_some() {
                progress = progress.push(ghost("Cancel", msg(E::Cancel)));
            } else if s.preview.is_none() {
                progress = progress.push(skeleton(146, 12, 6.));
            }
            content = content.push(progress);
        } else if !s.status.is_empty() {
            content = content.push(note(&s.status));
        }
        if let Some(review) = &s.preview {
            let mut changes = column![heading("Review changes"), text(&review.summary).size(16)];
            let uploads = review.upload.len();
            let removals = review.upload.removal_count();
            if removals > 0 {
                changes=changes.push(text(format!("{removals} removals from Trakt. Removing a watched episode clears every recorded play of that episode.")).color(self.colors().accent).size(15));
            }
            if uploads > removals {
                changes = changes.push(note(format!(
                    "You can add {} watches and {} collection entries to Trakt.",
                    review.upload.history.len(),
                    review.upload.collection.len()
                )));
            }
            if !review.changed.is_empty()
                || !review.issues.is_empty()
                || !review.removals.is_empty()
            {
                let mut list = column![].spacing(8);
                for entry in &review.removals {
                    list = list.push(text(entry).size(14));
                }
                for issue in review.issues.iter().take(100) {
                    list = list.push(text(issue).size(14).color(self.colors().accent));
                }
                if review.issues.len() > 100 {
                    list = list.push(note(
                        "Showing the first 100 unresolved entries. Keep your original file.",
                    ));
                }
                if !review.changed.is_empty() {
                    list = list.push(note(review.changed.join(", ")));
                }
                changes = changes.push(scroll_area(list.padding(4)).height(152));
            }
            let mut actions = row![control(
                "Apply locally",
                E::Apply(false),
                true,
                uploads == 0
            )]
            .spacing(10);
            if uploads > 0 {
                actions = actions.push(control(
                    if removals > 0 {
                        "Send including removals"
                    } else {
                        "Apply and send to Trakt"
                    },
                    E::Apply(true),
                    true,
                    true,
                ));
            }
            changes = changes.push(actions.push(ghost("Cancel", msg(E::Discard))).wrap());
            return content.spacing(12).push(changes.spacing(12)).into();
        }

        let mut trakt = column![];
        if let Some(code) = &s.code {
            trakt = trakt
                .push(heading("Connect Trakt"))
                .push(note(format!("Enter this code at {}", s.verification)))
                .push(
                    row![
                        title(code),
                        space().width(Fill),
                        control("Open Trakt", E::Activate, true, true)
                    ]
                    .align_y(Center),
                );
        } else if s.token.is_some() {
            trakt = trakt
                .push(
                    heading("Trakt").push(
                        text("Connected")
                            .font(SEMIBOLD)
                            .size(14)
                            .color(self.colors().lagoon),
                    ),
                )
                .push(note(
                    "Review watches and your collection before applying changes.",
                ))
                .push(
                    row![
                        control("Review sync", E::Sync, idle, true),
                        control("Review removals", E::SyncRemovals, idle, false),
                        control("Disconnect", E::Disconnect, idle, false)
                    ]
                    .spacing(10),
                );
            if let Some(time) = &s.last_sync {
                trakt = trakt.push(note(format!("Last upload   {time}")));
            }
        } else {
            trakt = trakt
                .push(heading("Trakt"))
                .push(note(
                    "Sign in with a public client ID or use your saved session.",
                ))
                .push(
                    field("Public client ID", &s.client_id)
                        .on_input_maybe(idle.then_some(|v| msg(E::ClientId(v))))
                        .on_submit_maybe((idle && !s.client_id.is_empty()).then(|| msg(E::Device))),
                )
                .push(
                    row![
                        control(
                            "Connect Trakt",
                            E::Device,
                            idle && !s.client_id.is_empty(),
                            !s.client_id.is_empty()
                        ),
                        control(
                            "Use saved session",
                            E::RecoverLogin,
                            idle,
                            s.client_id.is_empty()
                        )
                    ]
                    .spacing(10),
                );
        }

        let files = column![
            heading("Library backups"),
            row![
                text("Automatic copies").size(15),
                space().width(Fill),
                pick_list(
                    backups::Frequency::ALL.as_slice(),
                    Some(self.backups.every),
                    Msg::BackupFrequency
                )
                .text_size(14)
                .padding([9, 12])
                .style(|t, _| menu_style(t))
            ]
            .align_y(Center),
            note("Scheduled copies run while TV Time is open."),
            text(&self.backups.status)
                .color(self.colors().accent)
                .size(14)
                .height(if self.backups.status.is_empty() {
                    iced::Length::Fixed(0.)
                } else {
                    iced::Shrink
                }),
            note("Import DuckieTV or TV Time history. Exports exclude credentials."),
            row![
                control("Import backup…", E::Import, idle, false),
                control("Export…", E::Export, idle, false),
                space().width(Fill),
                ghost("Recovery folder", msg(E::OpenRecovery))
            ]
            .spacing(10)
            .align_y(Center)
        ];
        content
            .spacing(16)
            .push(trakt.spacing(12))
            .push(container(space().height(1).width(Fill)).style(|t| bg(Colors::of(t).line)))
            .push(files.spacing(10))
            .into()
    }

    pub(super) fn client_fields(&self) -> Column<'_, Msg> {
        let s = &self.services;
        let ready = !s.job_pending;
        let cfg = &s.config;
        let compact = s.connected && !s.edit_client;
        let mut top = heading(if compact {
            "Connected client"
        } else {
            "Download client"
        });
        if s.connected {
            top = top
                .push(
                    text(cfg.kind.to_string())
                        .size(14)
                        .color(self.colors().lagoon)
                        .font(SEMIBOLD),
                )
                .push(ghost(
                    if compact { "Edit" } else { "Close" },
                    msg(E::EditClient),
                ));
        }
        // A background queue poll also sets job_pending. Keep live rows and
        // the connected status steady while that request is in flight.
        if !s.connected && s.job_pending && s.jobs.is_empty() {
            top = top.push(skeleton(122, 14, 7.));
        }
        let mut fields = column![top];
        if !compact {
            fields = fields.push(
                row![
                    pick_list(Kind::ALL.as_slice(), Some(cfg.kind), |k| msg(E::Client(k)))
                        .text_size(15)
                        .padding([10, 14])
                        .style(|t, _| menu_style(t)),
                    field("Server URL", &cfg.host).on_input(|v| msg(E::Host(v)))
                ]
                .spacing(10)
                .align_y(Center),
            );
            let secret = field(
                match cfg.kind {
                    Kind::Qbit if cfg.user.is_empty() => "API key",
                    Kind::Aria => "RPC token",
                    _ => "Password",
                },
                &cfg.password,
            )
            .secure(true)
            .on_input(|v| msg(E::Password(v)));
            if !matches!(cfg.kind, Kind::Aria | Kind::Deluge) {
                fields = fields.push(
                    row![
                        field("Username", &cfg.user).on_input(|v| msg(E::User(v))),
                        secret
                    ]
                    .spacing(10),
                );
                if cfg.kind == Kind::Qbit {
                    fields = fields.push(note(
                        "Leave the username blank to use a qBittorrent API key.",
                    ));
                }
            } else {
                fields = fields.push(secret);
            }
        }

        let mut actions = row![
            control(
                if s.connected {
                    "Refresh"
                } else if ready {
                    "Connect"
                } else {
                    "Connecting…"
                },
                E::Run(Command::List),
                ready,
                !s.connected
            ),
            control("Save", E::SaveClient, ready && s.connected, false)
        ]
        .spacing(10)
        .align_y(Center);
        if compact {
            actions = actions.push(space().width(Fill)).push(note(&s.job_note));
        } else {
            actions = actions
                .push(control("Load saved", E::RestoreClient, ready, false))
                .push(space().width(Fill))
                .push(control("Forget", E::ForgetClient, ready, false));
        }
        fields = fields.push(actions);
        if !s.job_error.is_empty() {
            fields = fields.push(text(&s.job_error).color(self.colors().accent).size(14));
        } else if !compact && !s.job_note.is_empty() {
            fields = fields.push(note(&s.job_note));
        }
        fields
    }

    fn search_fields<'a>(&'a self, mut body: Column<'a, Msg>) -> Column<'a, Msg> {
        let s = &self.services;
        let source = &s.source;
        let editable = |key, hint, value: &str| {
            field(hint, value).on_input(move |v| msg(E::SourceEdit(key, v)))
        };
        let number = |key, label: &'static str, v: u64| {
            let value = if v == 0 { String::new() } else { v.to_string() };
            column![note(label).size(13), editable(key, "0", &value)]
                .spacing(6)
                .width(Fill)
        };
        let ready =
            !s.job_pending && !s.searching && source.configured() && !s.term.trim().is_empty();
        // Resolving a selection or showing the save dialog also sets
        // searching. Only the initial result list needs placeholders.
        let awaiting_results = s.searching
            && !s.term.trim().is_empty()
            && s.results.is_empty()
            && s.search_note.is_empty();
        let mut source_row = row![
            pick_list(Engine::ALL.as_slice(), Some(source.engine), |engine| msg(
                E::Engine(engine)
            ))
            .style(|theme, _| menu_style(theme))
            .padding([10, 14])
            .text_size(14)
        ]
        .spacing(10)
        .align_y(Center);
        if source.engine == Engine::Torznab {
            source_row = source_row
                .push(
                    editable("url", "Torznab API URL", &source.url)
                        .width(iced::Length::FillPortion(2)),
                )
                .push(editable("key", "API key", &source.key).secure(true));
        } else {
            source_row =
                source_row.push(note("Search only for content you can legally download.").size(13))
        }
        body = body.push(source_row);
        if s.filters {
            body = body
                .push(row![
                    editable("include","Require all words",&source.require),
                    editable("exclude","Exclude any word",&source.exclude)
                ].spacing(10))
                .push(row![
                    number("seeds","Minimum seeders",source.min_seeds),
                    number("min","Minimum MB",source.min_mb),
                    number("max","Maximum MB",source.max_mb),
                    number("delay","Extra delay (min)",source.delay)
                ].spacing(10))
                .push(note("Zero removes a limit. Automatic searches wait for runtime plus any delay. Enable each show for this session in its details. Changes disable automation."))
                .push(self.rule_editor());
            if let Some((id, _)) = s.target
                && s.config.kind.supports_folder()
            {
                let dest = s.source.rules.get(&id).map(|r| &r.destination);
                let mut fields = row![
                    field(
                        "Client folder for this show",
                        dest.map_or("", |d| d.folder.as_str())
                    )
                    .on_input(move |v| msg(E::Destination(id, false, v)))
                ]
                .spacing(10);
                if s.config.kind == Kind::Qbit {
                    fields = fields.push(
                        field("Category", dest.map_or("", |d| d.category.as_str()))
                            .on_input(move |v| msg(E::Destination(id, true, v))),
                    );
                }
                body = body.push(fields);
            }
        }
        body = body.push(
            row![
                editable("term", "Show or episode", &s.term)
                    .on_submit_maybe(ready.then(|| msg(E::Search))),
                control(
                    if s.filters { "Hide filters" } else { "Filters" },
                    E::Filters,
                    true,
                    false
                ),
                control(
                    if awaiting_results {
                        "Searching…"
                    } else {
                        "Search"
                    },
                    E::Search,
                    ready,
                    s.connected
                )
            ]
            .align_y(Center)
            .spacing(10),
        );
        if awaiting_results {
            for width in [276, 214] {
                body = body.push(
                    row![
                        column![skeleton(width, 13, 7.), skeleton(126, 10, 5.)]
                            .spacing(8)
                            .width(Fill),
                        skeleton(106, 36, 18.)
                    ]
                    .height(42)
                    .align_y(Center),
                );
            }
        } else if !s.search_note.is_empty() {
            if s.browser_search().is_some() {
                body = body.push(
                    row![
                        note(&s.search_note).width(Fill),
                        ghost("Open in browser", msg(E::OpenSearch(s.search_epoch)))
                    ]
                    .spacing(10)
                    .align_y(Center),
                )
            } else {
                body = body.push(note(&s.search_note));
            }
        }
        if source.engine != Engine::Torznab && s.results.iter().any(|v| v.torrent.is_empty()) {
            body = body
                .push(note("Saving a magnet as a file sends its info hash to iTorrents.").size(13))
        }
        let idle = !s.searching && !s.job_pending;
        for (index, hit) in s.results.iter().enumerate() {
            let size = if hit.bytes == 0 {
                "Unknown size".to_string()
            } else {
                format!("{:.1} MB", hit.bytes as f64 / 1_000_000.)
            };
            let label = if !hit.magnet.is_empty() {
                "Add magnet"
            } else if !hit.torrent.is_empty() {
                "Add file"
            } else {
                "Add"
            };
            let mut item = row![
                column![
                    text(&hit.title).size(15),
                    note(format!("{} seeders   ·   {size}", hit.seeds))
                ]
                .width(Fill)
                .spacing(4)
            ]
            .spacing(8)
            .align_y(Center);
            if !hit.torrent.is_empty() || hit.origin.is_some() || hit.private_magnet_only() {
                item = item.push(control(
                    "Save .torrent",
                    E::SelectResult(s.search_epoch, index, Selection::Save),
                    idle,
                    false,
                ));
            }
            item = item.push(control(
                label,
                E::SelectResult(s.search_epoch, index, Selection::Add),
                s.connected && idle,
                false,
            ));
            body = body.push(item);
            if s.share_hash == Some(index) && hit.private_magnet_only() {
                let confirm = |allow| E::ConfirmHash(s.search_epoch, index, allow);
                body = body.push(
                    row![
                        note("Share the magnet’s info hash with iTorrents to find this file?")
                            .width(Fill),
                        ghost("Cancel", msg(confirm(false))),
                        control("Share hash", confirm(true), idle, true)
                    ]
                    .spacing(8)
                    .align_y(Center),
                );
            }
        }
        body
    }

    pub(super) fn transfers(&self) -> Ui<'_> {
        let s = &self.services;
        let ready = !s.job_pending;

        let mut input = column![
            heading(if s.show_source {
                "Search indexer"
            } else {
                "Add transfer"
            })
            .push(ghost(
                if s.show_source {
                    "Use magnet or file"
                } else {
                    "Search indexer"
                },
                msg(E::Indexer)
            ))
        ];
        if let Some(name) = s.target_name(&self.library) {
            input = input.push(
                row![
                    text(name).width(Fill).font(SEMIBOLD),
                    ghost("Clear link", msg(E::Unlink))
                ]
                .align_y(Center),
            );
        }
        if s.show_source {
            input = self.search_fields(input);
        } else {
            let entered = !s.magnet.trim().is_empty();
            let can_add = ready && s.connected && !s.searching && entered;
            let add = E::Run(Command::Add(Input::Magnet(s.magnet.trim().into())));
            input = input.push(
                row![
                    field("Paste a magnet link", &s.magnet)
                        .on_input(|v| msg(E::Magnet(v)))
                        .on_submit_maybe(can_add.then(|| msg(add.clone()))),
                    control("Add magnet", add, can_add, s.connected),
                    control(
                        "Open .torrent…",
                        E::File,
                        ready && s.connected && !s.searching,
                        false
                    )
                ]
                .spacing(10)
                .align_y(Center),
            );
            if entered {
                input = input.push(
                    row![
                        note("Saving a file sends only the magnet’s info hash to iTorrents.")
                            .size(13)
                            .width(Fill),
                        control(
                            "Save .torrent",
                            E::SaveMagnet(s.search_epoch),
                            !s.searching,
                            !s.connected
                        )
                    ]
                    .spacing(10)
                    .align_y(Center),
                );
            }
            if !s.search_note.is_empty() {
                input = input.push(note(&s.search_note));
            }
        }
        if !s.automatic.is_empty() {
            let count = s.automatic.len();
            input = input.push(note(format!(
                "Automatic downloads enabled for {count} {} this session.",
                if count == 1 { "show" } else { "shows" }
            )));
        }
        if !s.auto_note.is_empty() {
            input = input.push(note(&s.auto_note));
        }
        // A file can be saved without configuring a client first.
        let mut content = column![card(input), card(self.client_fields())];
        if s.connected {
            let mut jobs = column![heading("Transfers")];
            if s.jobs.is_empty() {
                jobs = jobs.push(note("No transfers in this client."))
            }
            for job in &s.jobs {
                let status = if job.paused {
                    "Paused"
                } else if job.complete {
                    "Complete"
                } else {
                    "Downloading"
                };
                let percent = (job.progress * 100.).clamp(0., 100.) as f32;
                let linked = self.library.transfers.contains_key(&s.link_key(&job.hash));
                let summary = column![
                    text(&job.name).size(15),
                    progress_bar(0.0..=100., percent).girth(4),
                    note(format!(
                        "{status}   ·   {percent:.1}%{}",
                        if linked {
                            "   ·   Linked to episode"
                        } else {
                            ""
                        }
                    ))
                ]
                .spacing(7)
                .width(Fill);
                jobs = jobs.push(
                    row![
                        summary,
                        control("Files", E::Files(job.id.clone()), ready, false),
                        control(
                            if job.paused { "Resume" } else { "Pause" },
                            E::Run(Command::Set(job.id.clone(), job.paused)),
                            ready,
                            false
                        )
                    ]
                    .spacing(16)
                    .align_y(Center),
                );
                if let Some((_, files)) = s.files.as_ref().filter(|(key, _)| key == &job.id) {
                    let mut contents = column![].spacing(6);
                    if files.is_empty() {
                        contents = contents.push(note("File list unavailable or still loading."));
                    }
                    for file in files {
                        contents = contents.push(
                            row![
                                text(&file.name).size(14).width(Fill),
                                meta(format!(
                                    "{:.1} MB · {:.0}%",
                                    file.size as f64 / 1e6,
                                    file.progress * 100.
                                ))
                            ]
                            .spacing(8),
                        );
                    }
                    jobs = jobs.push(scroll_area(contents).height(114));
                    jobs = jobs.push(if s.removing.as_ref() == Some(&job.id) {
                        row![
                            note("Remove from queue and keep files?"),
                            space().width(Fill),
                            control("Cancel", E::AskRemove(None), true, false),
                            control("Remove", E::ConfirmRemove(job.id.clone()), ready, true)
                        ]
                        .align_y(Center)
                        .spacing(8)
                    } else {
                        row![control(
                            "Remove from queue…",
                            E::AskRemove(Some(job.id.clone())),
                            ready,
                            false
                        )]
                    });
                }
            }
            content = content.push(card(jobs));
        }
        page("Downloads", content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced_test::Simulator;

    fn inspect(app: &App, name: &str, label: &'static str) {
        let mut screen = Simulator::with_size(
            iced::Settings {
                default_font: BODY,
                fonts: vec![GEIST.into(), GEIST_BOLD.into(), GEIST_SEMIBOLD.into()],
                ..Default::default()
            },
            app.window,
            app.view(),
        );
        screen.find(label).unwrap();
        if let Some(dir) = std::env::var_os("TV_TIME_SCREENSHOTS") {
            let folder = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&folder).unwrap();
            assert!(
                screen
                    .snapshot(&theme(app))
                    .unwrap()
                    .matches_image(folder.join(name))
                    .unwrap()
            );
        }
    }
    #[test]
    fn compact_loading_states_leave_existing_content_available() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(temp.path().into()));
        app.window = Size::new(820., 590.);
        app.settings = Some(Section::Sync);
        app.services.client_id.clear();
        app.services.busy = Some("Reading backup and matching shows…");
        inspect(
            &app,
            "backup-progress",
            "Reading backup and matching shows…",
        );
        app.services.busy = Some("Waiting for authorization…");
        app.services.code = Some("TEST123".into());
        inspect(&app, "authorization", "TEST123");
        app.services = Default::default();
        app.page = Page::Transfers;
        app.settings = None;
        app.services.job_pending = true;
        inspect(&app, "connecting", "Connecting…");
        app.services.job_pending = false;
        app.services.show_source = true;
        app.services.searching = true;
        app.services.term = "Northbound S01E01".into();
        app.services.source.engine = Engine::Nyaa;
        inspect(&app, "search-progress", "Searching…");
        app.display.appearance = crate::appearance::Appearance::Light;
        inspect(&app, "search-progress-light", "Searching…");
        app.services.results.push(indexer::Candidate {
            title: "Northbound S01E01".into(),
            ..Default::default()
        });
        app.services.search_note = "Checking transfer…".into();
        inspect(&app, "checking-transfer", "Northbound S01E01");
    }

    #[test]
    fn compact_transfer_fallbacks_need_a_click() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().into()));
        app.window = Size::new(820., 590.);
        app.page = Page::Transfers;
        let magnet = format!("magnet:?xt=urn:btih:{:040x}", 1);
        let _ = app.service(E::Magnet(magnet.clone()));
        inspect(&app, "save-magnet", "Save .torrent");
        let mut screen = Simulator::with_size(Default::default(), app.window, app.view());
        screen.click("Save .torrent").unwrap();
        assert!(
            screen
                .into_messages()
                .any(|m| matches!(m,Msg::Service(e) if matches!(*e,E::SaveMagnet(_))))
        );
        assert!(!app.services.connected && !app.services.searching);
        let _ = app.service(E::Indexer);
        app.services.results.push(indexer::Candidate {
            title: "Bay S01E01".into(),
            magnet,
            ..Default::default()
        });
        let _ = app.service(E::SelectResult(
            app.services.search_epoch,
            0,
            Selection::Save,
        ));
        inspect(&app, "private-save", "Share hash");
        assert!(!app.services.searching);
        let _ = app.service(E::Engine(Engine::TheRarbg));
        let _ = app.service(E::SourceEdit("term", "Bay S01E01".into()));
        let _ = app.service(E::Matches(
            app.services.search_epoch,
            None,
            Err("This source requires JavaScript.".into()),
        ));
        inspect(&app, "browser-search", "Open in browser");
        let mut screen = Simulator::with_size(Default::default(), app.window, app.view());
        screen.click("Open in browser").unwrap();
        assert!(
            screen
                .into_messages()
                .any(|m| matches!(m,Msg::Service(e) if matches!(*e,E::OpenSearch(_))))
        );
    }
}
