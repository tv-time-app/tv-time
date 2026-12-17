//! Built-in downloads. The external client controls stay in their own panel.
use super::*;
use crate::downloads::{Event as D, msg as dl};
use iced::widget::column;
use tv_time_engine::State;

const FOLDER: &str = "M3 6Q3 4 5 4H10L12 7H19Q21 7 21 9V18Q21 20 19 20H5Q3 20 3 18ZM3 10H21";
const PRIORITY: &str = "M5 4H19M6 13L12 7L18 13M12 8V21";
const VERIFY: &str = "M20 7V3M20 7H16M20 7A9 9 0 1 0 21 13M8 12L11 15L16 10";
const REMOVE: &str = "M6 6L18 18M18 6L6 18";
const FILE: &str = "M5 4Q5 2 7 2H14L20 8V20Q20 22 18 22H7Q5 22 5 20ZM14 2V8H20M9 13H16M9 17H14";

fn bytes(value: u64) -> String {
    let mut amount = value as f64;
    let mut unit = "B";
    for next in ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"] {
        if amount < 1024. {
            break;
        }
        amount /= 1024.;
        unit = next;
    }
    if unit == "B" || amount >= 100. {
        format!("{amount:.0} {unit}")
    } else {
        format!("{amount:.1} {unit}")
    }
}

fn ratio(done: u64, total: u64) -> f32 {
    if total == 0 {
        0.
    } else {
        (done.min(total) as f64 / total as f64) as f32
    }
}

fn divider<'a>() -> Ui<'a> {
    container(space().height(1).width(Fill))
        .style(|t| bg(Colors::of(t).line))
        .into()
}

fn pill<'a>(label: &str, event: D, enabled: bool, style: Surface) -> Button<'a, Msg> {
    action(label, enabled.then(|| dl(event)), style).padding([8, 14])
}

fn panel<'a>(body: impl Into<Ui<'a>>) -> Ui<'a> {
    container(body)
        .width(Fill)
        .padding(20)
        .style(|t| bg(Colors::of(t).card).border(iced::border::rounded(20)))
        .into()
}

fn rate_valid(value: &str) -> bool {
    value
        .trim()
        .parse::<u64>()
        .ok()
        .and_then(|x| x.checked_mul(1024))
        .is_some()
}

impl App {
    pub(crate) fn downloads_view(&self) -> Ui<'_> {
        responsive(move |bounds| self.downloads_page(bounds.width)).into()
    }

    fn downloads_page(&self, width: f32) -> Ui<'_> {
        let d = &self.downloads;
        let compact = width < 980.;
        let margin = if compact { 20. } else { 32. };
        let mut top = row![
            title(self.display.language.label("Downloads")).size(if compact { 23 } else { 30 })
        ]
        .align_y(Center)
        .spacing(12);
        if !d.jobs.is_empty() {
            top = top.push(meta(d.jobs.len().to_string()));
        }
        top = top.push(space().width(Fill));
        if d.manual.is_none() && !d.busy {
            top = top.push(ghost("Find a file", msg(Service::FindFile))).push(
                container(glass::segment("Options", d.options, dl(D::Options)))
                    .padding(3)
                    .style(glass::surface),
            );
        }
        let header = top
            .height(if compact { 55 } else { 68 })
            .padding([0., margin]);
        let content_width = (width - 2. * margin).min(940.);
        let mut body = column![].spacing(14).width(Fill).max_width(940.);
        if let Some(error) = &d.error {
            body = body.push(
                container(text(error).size(14).width(Fill))
                    .padding([12, 16])
                    .style(|t| bg(Colors::of(t).blush).border(iced::border::rounded(14))),
            );
        }
        if d.busy {
            body = body.push(panel(
                row![
                    skeleton(32, 32, 10.),
                    column![
                        text("Preparing download…").font(SEMIBOLD).size(15),
                        note("Waiting for file information.").size(13)
                    ]
                    .spacing(4)
                    .width(Fill),
                    pill(
                        self.display.language.label("Cancel"),
                        D::Cancel,
                        true,
                        CONTROL
                    )
                ]
                .spacing(14)
                .align_y(Center),
            ));
        } else if let Some(selection) = &d.manual {
            body =
                body.push(self.download_files(&selection.title, &selection.files, content_width));
        } else if d.options {
            body = body.push(self.download_options(content_width));
        }

        if d.manual.is_none() {
            if d.jobs.is_empty() && !d.busy && !d.options {
                let empty = column![
                    container(icon(DL).width(28).height(28))
                        .center(58)
                        .style(|t| bg(Colors::of(t).control).border(iced::border::rounded(30))),
                    title("No downloads yet").size(22),
                    note("Choose Find a file or search from an episode in your library.").center(),
                    action(
                        self.display.language.label("Library"),
                        Some(Msg::Go(Page::Library)),
                        CONTROL
                    )
                    .padding([8, 14])
                ]
                .spacing(12)
                .align_x(Center);
                body = body.push(container(empty).center_x(Fill).padding([64, 12]));
            } else if !d.jobs.is_empty() {
                body = body.push(self.download_queue(content_width));
            }
            body = body.push(
                container(
                    note("Minimize TV Time to keep downloading. Quitting pauses downloads.")
                        .size(13),
                )
                .center_x(Fill),
            )
        }
        let content = container(body)
            .padding(
                iced::Padding::default()
                    .left(margin)
                    .right(margin)
                    .top(8)
                    .bottom(24),
            )
            .center_x(Fill);
        column![
            header,
            scroll_area(content)
                .height(Fill)
                .width(Fill)
                .id("native-downloads")
        ]
        .width(Fill)
        .height(Fill)
        .into()
    }

    fn download_queue(&self, width: f32) -> Ui<'_> {
        let d = &self.downloads;
        let available = !d.busy;
        let p = self.colors();
        let mut rows = column![].width(Fill);
        for (index, item) in d.jobs.iter().enumerate() {
            if index > 0 {
                rows = rows.push(divider())
            }
            let id = item.id;
            let state = &item.state;
            let (label, primary) = match state {
                State::Queued => ("Queued", Some(("Pause", D::Pause(id)))),
                State::Checking => ("Verifying", Some(("Pause", D::Pause(id)))),
                State::Downloading => ("Downloading", Some(("Pause", D::Pause(id)))),
                State::Paused => ("Paused", Some(("Resume", D::Resume(id)))),
                State::Completed => ("Complete", None),
                State::Seeding => ("Seeding", Some(("Pause", D::Pause(id)))),
                State::Failed(_) => ("Failed", Some(("Retry", D::Resume(id)))),
            };
            let complete = matches!(state, State::Completed | State::Seeding);
            let progress = if complete {
                1.
            } else {
                ratio(item.done, item.total)
            };
            let mut stats = vec![label.to_string()];
            if complete {
                stats.push(bytes(item.total));
            } else if item.total > 0 {
                stats.push(format!(
                    "{} of {}",
                    bytes(item.done.min(item.total)),
                    bytes(item.total)
                ));
            }
            if matches!(state, State::Downloading) && item.speed > 0 {
                stats.push(format!("{}/s", bytes(item.speed)));
            }
            if item.uploaded > 0 {
                stats.push(format!("{} uploaded", bytes(item.uploaded)))
            }
            let mut controls = row![].align_y(Center).spacing(4);
            if let Some((caption, event)) = primary {
                controls = controls.push(pill(caption, event, available, CONTROL));
            }
            if d.starting == Some(id) {
                stats.push("Buffering…".into());
                controls = controls.push(pill("Cancel stream", D::StopStream, true, CONTROL));
            } else if d.streaming(id) {
                controls = controls.push(pill("Stop stream", D::StopStream, true, CONTROL));
            } else if matches!(state, State::Downloading) {
                controls = controls.push(pill("Stream", D::Stream(id), available, FIRE));
            } else if item.playable {
                controls = controls.push(pill("Play", D::Play(id), available, FIRE));
            }
            let tool = |key, label, path, event| {
                self.top_icon(key, label, path, false, available.then(|| dl(event)))
            };
            if matches!(state, State::Queued) {
                controls = controls.push(tool(
                    "download-priority",
                    "Move to front",
                    PRIORITY,
                    D::Priority(id),
                ));
            }
            if complete {
                controls = controls.push(tool(
                    "download-verify",
                    "Verify files",
                    VERIFY,
                    D::Verify(id),
                ));
            }
            controls = controls
                .push(tool(
                    "download-reveal",
                    "Show in folder",
                    FOLDER,
                    D::Reveal(id),
                ))
                .push(tool(
                    "download-remove",
                    "Remove from list and keep files",
                    REMOVE,
                    D::Remove(id),
                ));
            let intermediate =
                matches!(state, State::Downloading | State::Checking | State::Paused);
            let shown = single_line(&item.title, width - 354., 16., SEMIBOLD);
            let truncated = shown != item.title;
            let heading = text(shown)
                .font(SEMIBOLD)
                .size(16)
                .width(Fill)
                .wrapping(text::Wrapping::None);
            let heading: Ui<'_> = if truncated {
                self.hint(heading, item.title.clone())
            } else {
                heading.into()
            };
            let mut heading = row![heading].spacing(8).align_y(Center);
            if intermediate && item.total > 0 {
                heading = heading.push(meta(format!("{:.0}%", progress * 100.)));
            }
            let mut summary = column![heading].width(Fill).spacing(7);
            if intermediate && item.total > 0 {
                summary =
                    summary.push(progress_bar(0.0..=1., progress).girth(4).style(move |_| {
                        progress_bar::Style {
                            background: p.control.into(),
                            bar: if matches!(state, State::Paused) {
                                p.muted.into()
                            } else {
                                p.ink.into()
                            },
                            border: iced::border::rounded(4),
                        }
                    }));
            }
            summary = summary.push(note(stats.join("   ·   ")).size(13));
            if let State::Failed(reason) = state {
                summary = summary.push(
                    text(reason)
                        .size(13)
                        .color(p.ink)
                        .wrapping(text::Wrapping::WordOrGlyph),
                );
            }
            let glyph = if complete {
                "M4 12L9 17L20 6"
            } else if matches!(state, State::Failed(_)) {
                "M12 7V13M12 17V17.2M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12"
            } else {
                DL
            };
            let symbol = container(icon(glyph))
                .center(38)
                .style(move |_| bg(p.control).border(iced::border::rounded(20)));
            rows = rows.push(
                row![symbol, summary, controls]
                    .spacing(16)
                    .align_y(Center)
                    .padding([16, 0]),
            );
        }
        container(rows)
            .padding([2, 20])
            .width(Fill)
            .style(move |_| bg(p.card).border(iced::border::rounded(20)))
            .into()
    }

    fn download_folder(&self, width: f32) -> Ui<'_> {
        let path = self.downloads.folder.to_string_lossy();
        let shown = single_line(&path, width - 190., 14., BODY);
        let location: Ui<'_> = if shown != path {
            self.hint(note(shown), path.into_owned())
        } else {
            note(shown).into()
        };
        row![
            icon(FOLDER),
            column![text("Save to").size(14).font(SEMIBOLD), location]
                .spacing(2)
                .width(Fill),
            pill("Change…", D::Folder, !self.downloads.busy, CONTROL)
        ]
        .spacing(12)
        .align_y(Center)
        .into()
    }

    pub(super) fn download_options(&self, width: f32) -> Ui<'_> {
        let d = &self.downloads;
        let valid = rate_valid(&d.down) && rate_valid(&d.up);
        let rate = |label: &'static str, field: &str, id: &'static str, event: fn(String) -> D| {
            column![
                text(label).size(14).font(SEMIBOLD),
                connections::field("0", field)
                    .id(id)
                    .size(14)
                    .padding([9, 12])
                    .on_input(move |s| dl(event(s)))
                    .on_submit_maybe(valid.then(|| dl(D::Apply)))
            ]
            .spacing(6)
            .width(Fill)
        };
        panel(
            column![
                self.download_folder(width),
                divider(),
                row![
                    rate("Download limit", &d.down, "download-limit", D::Down),
                    rate("Upload limit", &d.up, "upload-limit", D::Up)
                ]
                .spacing(14),
                note(if valid {
                    "Speeds are in KiB/s. Use 0 for no limit."
                } else {
                    "Enter whole numbers of 0 or more."
                })
                .size(13),
                row![
                    toggler(d.seed)
                        .label("Seed completed downloads")
                        .text_size(14)
                        .on_toggle(|on| dl(D::Seed(on))),
                    space().width(Fill),
                    pill("Apply", D::Apply, valid, FIRE)
                ]
                .align_y(Center)
            ]
            .spacing(14),
        )
    }

    fn download_files<'a>(
        &'a self,
        label: &str,
        files: &'a [(String, u64, bool)],
        width: f32,
    ) -> Ui<'a> {
        let mut list = column![].width(Fill).spacing(2);
        let mut selected = 0;
        let mut total = 0u64;
        for (index, (name, size, checked)) in files.iter().enumerate() {
            if *checked {
                selected += 1;
                total = total.saturating_add(*size)
            }
            let toggle = checkbox(*checked)
                .size(17)
                .on_toggle(move |_| dl(D::Toggle(index)));
            let name = text(name.as_str())
                .width(Fill)
                .size(14)
                .wrapping(text::Wrapping::WordOrGlyph);
            let hit = button(
                row![icon(FILE), name, meta(bytes(*size))]
                    .align_y(Center)
                    .spacing(10),
            )
            .width(Fill)
            .padding([10, 8])
            .on_press(dl(D::Toggle(index)))
            .style(|t, status| button::Style {
                border: iced::border::rounded(9),
                ..paint(t, CLEAR, status)
            });
            list = list.push(row![toggle, hit].align_y(Center).spacing(4))
        }
        let list_height = (self.window.height - 415.).clamp(124., 394.);
        let mut content = column![
            title("Choose files").size(21),
            note(single_line(label, width - 56., 14., BODY)),
            self.download_folder(width),
            divider()
        ]
        .spacing(10);
        if files.is_empty() {
            content = content.push(note("This transfer contains no files."))
        } else {
            content = content.push(
                container(
                    scroll_area(list.padding(iced::Padding::default().right(12)))
                        .id("download-file-selection")
                        .width(Fill),
                )
                .max_height(list_height),
            );
        }
        let footer = row![
            note(format!(
                "{selected} of {} selected   ·   {}",
                files.len(),
                bytes(total)
            ))
            .width(Fill),
            pill(
                self.display.language.label("Cancel"),
                D::Cancel,
                true,
                CLEAR
            ),
            pill("Start download", D::Confirm, selected > 0, FIRE)
        ]
        .spacing(8)
        .align_y(Center);
        panel(content.push(divider()).push(footer))
    }
}

impl App {
    pub(super) fn download_popover(&self) -> Ui<'_> {
        let d = &self.downloads;
        let mut list = column![].spacing(13);
        if d.jobs.is_empty() {
            list = list.push(
                note(if d.busy {
                    "Preparing download…"
                } else if d.manual.is_some() {
                    "Select files to start."
                } else {
                    "No downloads yet."
                })
                .size(14),
            );
        }
        for job in &d.jobs {
            let id = job.id;
            let (status, path, label, event) = match &job.state {
                State::Failed(e) => (
                    e.clone(),
                    "M20 11A8 8 0 1 0 18 17M20 4V11H13",
                    "Retry",
                    D::Resume(id),
                ),
                State::Paused => (
                    format!("Paused · {} of {}", bytes(job.done), bytes(job.total)),
                    "M6 4V20L19 12Z",
                    "Resume",
                    D::Resume(id),
                ),
                State::Completed | State::Seeding => (
                    format!(
                        "{} · {}",
                        bytes(job.total),
                        if job.state == State::Seeding {
                            "Seeding"
                        } else {
                            "Complete"
                        }
                    ),
                    FOLDER,
                    "Reveal",
                    D::Reveal(id),
                ),
                State::Queued => ("Queued".into(), PRIORITY, "Move to front", D::Priority(id)),
                _ => (
                    format!(
                        "{} of {}  ·  {}/s",
                        bytes(job.done),
                        bytes(job.total),
                        bytes(job.speed)
                    ),
                    "M8 5V19M16 5V19",
                    "Pause",
                    D::Pause(id),
                ),
            };
            let info = column![
                text(single_line(&job.title, 256., 14., SEMIBOLD))
                    .font(SEMIBOLD)
                    .size(14),
                progress_bar(0.0..=1., ratio(job.done, job.total))
                    .girth(3)
                    .style(|t| {
                        let p = Colors::of(t);
                        progress_bar::Style {
                            background: p.control.into(),
                            bar: p.ink.into(),
                            border: iced::border::rounded(3),
                        }
                    }),
                note(single_line(&status, 256., 12., BODY)).size(12)
            ]
            .spacing(6)
            .width(Fill);
            list = list.push(
                row![
                    info,
                    self.top_icon("quick-job", label, path, false, Some(dl(event)))
                ]
                .spacing(12)
                .align_y(Center),
            );
        }
        let mut header =
            row![text("Downloads").font(SEMIBOLD).size(15).width(Fill)].align_y(Center);
        if d.jobs.iter().any(|j| j.state == State::Completed) {
            header = header.push(ghost("Clear done", dl(D::ClearDone)).padding(4))
        }
        let panel = container(
            column![
                header,
                container(scroll_area(list.padding(iced::Padding::default().right(8))))
                    .max_height(285),
                action("Open downloads", Some(Msg::Go(Page::Downloads)), CONTROL).width(Fill)
            ]
            .spacing(16),
        )
        .width(372)
        .padding(20)
        .style(|t| {
            let p = Colors::of(t);
            bg(p.sheet)
                .border(iced::border::rounded(22).width(1).color(p.line))
                .shadow(iced::Shadow {
                    color: Color::BLACK.scale_alpha(0.24),
                    offset: iced::Vector::new(0., 10.),
                    blur_radius: 34.,
                })
        });
        stack![
            opaque(mouse_area(space().width(Fill).height(Fill)).on_press(dl(D::Popover))),
            container(opaque(panel))
                .align_right(Fill)
                .padding(iced::Padding::default().top(53).right(16))
        ]
        .width(Fill)
        .height(Fill)
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_sizes_and_overruns_keep_progress_in_bounds() {
        assert_eq!(ratio(12, 0), 0.);
        assert_eq!(ratio(7, 14), 0.5);
        assert_eq!(ratio(25, 24), 1.);
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1536), "1.5 KiB");
        assert_eq!(bytes(1024 * 1024), "1.0 MiB");
    }

    #[test]
    fn bandwidth_limits_accept_zero_and_reject_overflow() {
        assert!(rate_valid("0"));
        assert!(rate_valid(" 24 "));
        assert!(!rate_valid("-1"));
        assert!(!rate_valid("1.5"));
        assert!(!rate_valid(&u64::MAX.to_string()));
    }
}
