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

pub(super) fn field<'a>(hint: &str, value: &str) -> TextInput<'a, Msg> {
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
    let header = title(name);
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

        let mut trakt = column![].spacing(10);
        if let Some(code) = &s.code {
            trakt = trakt
                .push(Self::setting_row(
                    "Connect Trakt",
                    format!("Enter this code at {}", s.verification),
                    control("Open Trakt", E::Activate, true, true).padding([7, 14]),
                ))
                .push(title(code).size(24));
        } else if s.token.is_some() {
            let status = s.last_sync.as_ref().map_or_else(
                || "Connected".to_owned(),
                |time| format!("Last upload   {time}"),
            );
            trakt = trakt
                .push(Self::setting_row(
                    "Trakt",
                    status,
                    control("Disconnect", E::Disconnect, idle, false).padding([7, 14]),
                ))
                .push(
                    row![
                        control("Review sync", E::Sync, idle, true).padding([7, 14]),
                        control("Review removals", E::SyncRemovals, idle, false).padding([7, 14]),
                    ]
                    .spacing(8),
                );
        } else {
            let configured = !s.client_id.trim().is_empty();
            trakt = trakt.push(Self::setting_row(
                "Trakt",
                "Review watches and collection changes.",
                control("Connect Trakt", E::Device, idle && configured, configured)
                    .padding([7, 14]),
            ));
            if s.client_id.trim() != include_str!("../../assets/trakt-client-id.txt").trim() {
                trakt = trakt.push(
                    field("Public client ID", &s.client_id)
                        .size(13)
                        .padding([7, 10])
                        .on_input_maybe(idle.then_some(|v| msg(E::ClientId(v))))
                        .on_submit_maybe((idle && configured).then(|| msg(E::Device))),
                );
            }
            trakt = trakt.push(Self::setting_row(
                "Already signed in?",
                "Restore this device’s saved credentials.",
                control("Use saved session", E::RecoverLogin, idle, false).padding([7, 14]),
            ));
        }
        let mut files = column![
            Self::setting_row(
                "Back up automatically",
                "Save a local copy while TV Time is open.",
                pick_list(
                    backups::Frequency::ALL.as_slice(),
                    Some(self.backups.every),
                    Msg::BackupFrequency
                )
                .text_size(13)
                .padding([6, 10])
                .style(|t, _| menu_style(t))
            ),
            Self::setting_rule(),
            Self::setting_row(
                "Library and watch history",
                "Exports exclude credentials.",
                control("Export…", E::Export, idle, false).padding([7, 14])
            ),
            Self::setting_rule(),
            Self::setting_row(
                "Restore a backup",
                "Review changes before importing.",
                control("Import backup…", E::Import, idle, false).padding([7, 14])
            ),
            Self::setting_rule(),
            ghost("Recovery folder", msg(E::OpenRecovery)).padding([6, 0]),
        ]
        .spacing(9);
        if !self.backups.status.is_empty() {
            files = files.push(note(&self.backups.status).size(13));
        }
        content
            .spacing(12)
            .push(trakt)
            .push(Self::setting_rule())
            .push(files)
            .into()
    }

    pub(super) fn client_fields(&self) -> Column<'_, Msg> {
        let s = &self.services;
        let ready = !s.job_pending;
        let cfg = &s.config;
        let compact = s.connected && !s.edit_client;
        let mut fields = column![].spacing(9);
        if s.connected {
            fields = fields.push(Self::setting_row(
                "Connected client",
                cfg.kind.to_string(),
                ghost(
                    if compact { "Edit" } else { "Close editor" },
                    msg(E::EditClient),
                )
                .padding([6, 10]),
            ));
        } else if s.job_pending && s.jobs.is_empty() {
            fields = fields.push(skeleton(122, 14, 7.));
        }
        if !compact {
            let secret = match cfg.kind {
                Kind::Qbit if cfg.user.is_empty() => "API key",
                Kind::Aria => "RPC token",
                _ => "Password",
            };
            fields = fields
                .push(Self::setting_row(
                    "Download client",
                    "For transfers outside TV Time",
                    pick_list(Kind::ALL.as_slice(), Some(cfg.kind), |k| msg(E::Client(k)))
                        .text_size(13)
                        .padding([6, 10])
                        .style(|t, _| menu_style(t)),
                ))
                .push(Self::setting_rule())
                .push(Self::setting_row(
                    "Address",
                    "On this device or your network",
                    field("Server URL", &cfg.host)
                        .size(13)
                        .width(200)
                        .padding([7, 10])
                        .on_input(|v| msg(E::Host(v))),
                ))
                .push(Self::setting_rule());
            if !matches!(cfg.kind, Kind::Aria | Kind::Deluge) {
                fields = fields
                    .push(Self::setting_row(
                        "User name",
                        if cfg.kind == Kind::Qbit {
                            "Leave blank for an API key"
                        } else {
                            "Only if the client requires it"
                        },
                        field("Optional", &cfg.user)
                            .size(13)
                            .width(200)
                            .padding([7, 10])
                            .on_input(|v| msg(E::User(v))),
                    ))
                    .push(Self::setting_rule());
            }
            fields = fields
                .push(Self::setting_row(
                    secret,
                    "Save to the system credential store after connecting.",
                    field("Optional", &cfg.password)
                        .size(13)
                        .width(200)
                        .padding([7, 10])
                        .secure(true)
                        .on_input(|v| msg(E::Password(v)))
                        .on_submit_maybe(ready.then(|| msg(E::Run(Command::List)))),
                ))
                .push(Self::setting_rule());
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
            )
            .padding([7, 14])
        ]
        .align_y(Center)
        .spacing(8);
        if s.connected {
            actions = actions.push(control("Save", E::SaveClient, ready, false).padding([7, 14]));
        }
        if !compact {
            actions = actions
                .push(control("Load saved", E::RestoreClient, ready, false).padding([7, 14]))
                .push(
                    action("Forget", ready.then(|| msg(E::ForgetClient)), CLEAR).padding([7, 10]),
                );
        }
        fields = fields.push(actions.wrap());
        if !s.job_error.is_empty() {
            fields = fields.push(text(&s.job_error).color(self.colors().accent).size(13));
        } else if !s.job_note.is_empty() {
            fields = fields.push(note(&s.job_note).size(13));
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
        } else if source.engine.supports_feed() {
            let feed = source.route(source.engine);
            source_row = source_row.push(
                editable(
                    "route_url",
                    "Optional Torznab URL for this source",
                    feed.map_or("", |r| &r.url),
                )
                .width(iced::Length::FillPortion(2)),
            );
            if let Some(feed) = feed {
                source_row =
                    source_row.push(editable("route_key", "API key", &feed.key).secure(true));
            }
        } else {
            source_row =
                source_row.push(note("Search only for content you can legally download.").size(13))
        }
        body = body.push(source_row);
        if source.engine.supports_feed() {
            let configured = source.route(source.engine).is_some();
            let hint = if configured {
                "Only this feed is used for this source."
            } else {
                "Add a Torznab feed to replace direct search."
            };
            let mut feeds = row![
                note(hint).size(13).width(Fill),
                ghost("Load feed", msg(E::LoadFeed))
            ]
            .align_y(Center)
            .spacing(8);
            if configured {
                feeds = feeds
                    .push(ghost("Save feed", msg(E::SaveFeed)))
                    .push(ghost("Forget feed", msg(E::ForgetFeed)));
            }
            body = body.push(feeds);
        }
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
        if awaiting_results {
            body = body.push(note("Searching…"));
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
        if s.results
            .iter()
            .any(|v| v.origin.is_some() && v.torrent.is_empty())
        {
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
                    note(if hit.origin == Some(Engine::FreeFilms) {
                        hit.label()
                    } else {
                        format!("{}   ·   {} seeders   ·   {size}", hit.label(), hit.seeds)
                    })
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

        let mut input = column![heading(if s.show_source {
            "Search indexer"
        } else {
            "Add transfer"
        })];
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
