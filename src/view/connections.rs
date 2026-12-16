use super::*;
use crate::integrations::{Event as E, msg};
use crate::transfers::{Command, Input, Kind};
use iced::widget::column;

fn control<'a>(label: &str, event: E, enabled: bool, primary: bool) -> Button<'a, Msg> {
    action(
        label,
        enabled.then(|| msg(event)),
        if primary { FIRE } else { CONTROL },
        INK,
    )
}

fn field<'a>(hint: &str, value: &str) -> TextInput<'a, Msg> {
    text_input(hint, value)
        .size(15)
        .padding([10, 14])
        .style(|_, status| {
            let border = iced::border::rounded(14);
            text_input::Style {
                background: CONTROL.into(),
                border: match status {
                    text_input::Status::Focused { .. } => border.width(1.5).color(INK),
                    text_input::Status::Hovered => border.width(1).color(MUTED),
                    _ => border,
                },
                value: INK,
                icon: MUTED,
                placeholder: MUTED,
                selection: MUTED.scale_alpha(0.3),
            }
        })
}

fn card<'a>(body: Column<'a, Msg>) -> Ui<'a> {
    container(body.spacing(16).width(Fill))
        .padding(24)
        .width(Fill)
        .style(|_| bg(CARD).border(iced::border::rounded(28)))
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
        action("Done", Some(Msg::Go(Page::Schedule)), CARD, INK)
    ]
    .align_y(Center);
    let inner = column![header, content.spacing(16)]
        .spacing(20)
        .width(Fill)
        .max_width(752);
    container(scroll_area(container(inner).center_x(Fill).padding([20, 32])).height(Fill))
        .width(Fill)
        .height(Fill)
        .style(|_| bg(PAPER))
        .into()
}

impl App {
    pub(super) fn connections(&self) -> Ui<'_> {
        let s = &self.services;
        let idle = s.busy.is_none() && s.preview.is_none();
        let mut content = column![];
        if let Some(wait) = s.busy {
            let mut progress = row![text(wait).size(15), space().width(Fill)].align_y(Center);
            if s.code.is_some() {
                progress = progress.push(ghost("Cancel", msg(E::Cancel)));
            }
            content = content.push(progress);
        } else if !s.status.is_empty() {
            content = content.push(note(&s.status));
        }
        if let Some(review) = &s.preview {
            let mut changes = column![heading("Review changes"), text(&review.summary).size(16)];
            let uploads = review.upload.len();
            if uploads > 0 {
                changes = changes.push(note(format!(
                    "You can add {} watches and {} collection entries to Trakt. Existing entries stay intact.",
                    review.upload.history.len(), review.upload.collection.len()
                )));
            }
            if !review.changed.is_empty() || !review.issues.is_empty() {
                let mut list = column![].spacing(8);
                for issue in review.issues.iter().take(100) {
                    list = list.push(text(issue).size(14).color(ACCENT));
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
                    "Apply and send to Trakt",
                    E::Apply(true),
                    true,
                    true,
                ));
            }
            changes = changes.push(actions.push(ghost("Cancel", msg(E::Discard))));
            return page("Sync & backups", content.push(card(changes)));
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
                .push(heading("Trakt").push(text("Connected").font(SEMIBOLD).size(14).color(LAGOON)))
                .push(note("Compare watched episodes and your collection. Review every change before you apply it."))
                .push(row![
                    control("Review sync", E::Sync, idle, true),
                    control("Disconnect", E::Disconnect, idle, false)
                ].spacing(10));
            if let Some(time) = &s.last_sync {
                trakt = trakt.push(note(format!("Last upload   {time}")));
            }
        } else {
            trakt = trakt
                .push(heading("Trakt"))
                .push(note("Enter your public client ID to sign in through your browser, or load a saved session."))
                .push(field("Public client ID", &s.client_id)
                    .on_input_maybe(idle.then_some(|v|msg(E::ClientId(v))))
                    .on_submit_maybe((idle && !s.client_id.is_empty()).then(|| msg(E::Device))))
                .push(row![
                    control("Connect Trakt", E::Device, idle && !s.client_id.is_empty(), !s.client_id.is_empty()),
                    control("Use saved session", E::RecoverLogin, idle, s.client_id.is_empty())
                ].spacing(10));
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
                .style(|_, _| menu_style())
            ]
            .align_y(Center),
            note(
                "While Airlume is open, save one copy per period in Recovery. Copies stay there until you remove them."
            ),
            text(&self.backups.status).color(ACCENT).size(14).height(
                if self.backups.status.is_empty() {
                    iced::Length::Fixed(0.)
                } else {
                    iced::Shrink
                }
            ),
            note(
                "Import DuckieTV history or restore an Airlume backup. Backups exclude passwords and tokens."
            ),
            row![
                control("Import backup…", E::Import, idle, false),
                control("Export…", E::Export, idle, false),
                space().width(Fill),
                ghost("Show recovery copies", msg(E::OpenRecovery))
            ]
            .spacing(10)
            .align_y(Center)
        ];
        page(
            "Sync & backups",
            content.push(card(trakt)).push(card(files)),
        )
    }

    fn client_card(&self) -> Ui<'_> {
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
                        .color(LAGOON)
                        .font(SEMIBOLD),
                )
                .push(ghost(
                    if compact { "Edit" } else { "Close" },
                    msg(E::EditClient),
                ));
        }
        let mut fields = column![top];
        if !compact {
            fields = fields.push(
                row![
                    pick_list(Kind::ALL.as_slice(), Some(cfg.kind), |k| msg(E::Client(k)))
                        .text_size(15)
                        .padding([10, 14])
                        .style(|_, _| pick_list::Style {
                            background: CONTROL.into(),
                            border: iced::border::rounded(14),
                            text_color: INK,
                            placeholder_color: MUTED,
                            handle_color: MUTED
                        }),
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
            if matches!(cfg.kind, Kind::Qbit | Kind::Transmission) {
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
            fields = fields.push(text(&s.job_error).color(ACCENT).size(14));
        } else if !compact && !s.job_note.is_empty() {
            fields = fields.push(note(&s.job_note));
        }
        card(fields)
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
        let ready = !s.job_pending
            && !s.searching
            && !source.url.trim().is_empty()
            && !s.term.trim().is_empty();
        body = body
            .push(note(
                "Use a Torznab feed with magnet links for content you have permission to download.",
            ))
            .push(
                row![
                    editable("url", "Torznab API URL", &source.url)
                        .width(iced::Length::FillPortion(2)),
                    editable("key", "API key", &source.key).secure(true)
                ]
                .spacing(10),
            );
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
                .push(note("Zero removes a limit. Automatic searches start one hour after airtime plus any delay. Enable each show for this session in its details. Changing filters or credentials turns automation off."));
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
                    if s.searching {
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
        if !s.search_note.is_empty() {
            body = body.push(note(&s.search_note));
        }
        for hit in &s.results {
            let size = if hit.bytes == 0 {
                "Unknown size".into()
            } else {
                format!("{:.1} MB", hit.bytes as f64 / 1_000_000.)
            };
            body = body.push(
                row![
                    column![
                        text(&hit.title).size(15),
                        note(format!("{} seeders   ·   {size}", hit.seeds))
                    ]
                    .width(Fill)
                    .spacing(4),
                    control(
                        "Add",
                        E::Run(Command::Add(Input::Magnet(hit.magnet.clone()))),
                        s.connected && !s.job_pending,
                        false
                    )
                ]
                .spacing(12)
                .align_y(Center),
            );
        }
        body
    }

    pub(super) fn transfers(&self) -> Ui<'_> {
        let s = &self.services;
        let ready = !s.job_pending;
        let mut content = column![self.client_card()];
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
            let can_add = ready && s.connected && !s.magnet.trim().is_empty();
            let add = E::Run(Command::Add(Input::Magnet(s.magnet.trim().into())));
            input = input.push(
                row![
                    field("Paste a magnet link", &s.magnet)
                        .on_input(|v| msg(E::Magnet(v)))
                        .on_submit_maybe(can_add.then(|| msg(add.clone()))),
                    control("Add magnet", add, can_add, s.connected),
                    control("Open .torrent…", E::File, ready && s.connected, false)
                ]
                .spacing(10)
                .align_y(Center),
            );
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
        content = content.push(card(input));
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
            }
            content = content.push(card(jobs));
        }
        page("Downloads", content)
    }
}
