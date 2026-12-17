//! Machine preferences never cross devices through a library import.
mod alerts;
#[cfg(target_os = "macos")]
mod menu;
mod updates;

use super::{App, Msg, Store};
use chrono::{DateTime, Utc};
use iced::{
    Alignment::Center,
    Element, Fill, Size, Subscription, Task, event, keyboard,
    widget::{button, column, row, space, text, toggler},
    window,
};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write};
use tempfile::NamedTempFile;

const FILE: &str = "desktop.json";
const MIN: Size = Size::new(820., 590.);
const DEFAULT: Size = Size::new(1280., 860.);

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Preferences {
    // OS logical pixels, independent of both UI zoom and display DPI.
    window: Option<[u32; 2]>,
    zoom_delta: i8,
    episodes: bool,
    transfers: bool,
    minimize: bool,
    auto_install: bool,
    disable_checks: bool,
    #[cfg(target_os = "macos")]
    menu_bar: bool,
}

impl Preferences {
    fn size(self, screen: Option<Size>) -> Size {
        let stored = self
            .window
            .map(|[w, h]| Size::new(w as f32, h as f32))
            .filter(|s| s.width >= MIN.width && s.height >= MIN.height)
            .unwrap_or(DEFAULT);
        // Reserve room for the system menus, title bar and dock. Never restore
        // desktop coordinates that could belong to a disconnected display.
        let upper = screen
            .filter(|s| s.width > 0. && s.height > 0.)
            .map(|s| {
                Size::new(
                    (s.width - 32.).max(MIN.width * 0.5),
                    (s.height - 96.).max(MIN.height * 0.5),
                )
            })
            .unwrap_or(DEFAULT);
        Size::new(
            stored.width.min(upper.width),
            stored.height.min(upper.height),
        )
    }

    fn zoom(self) -> f32 {
        1. + self.zoom_delta.clamp(-2, 5) as f32 / 10.
    }

    fn save(self, store: &Store) -> std::io::Result<()> {
        let mut tmp = NamedTempFile::new_in(&store.dir)?;
        serde_json::to_writer(&mut tmp, &self)?;
        tmp.flush()?;
        tmp.persist(store.dir.join(FILE))?;
        Ok(())
    }
}

pub struct Desktop {
    prefs: Preferences,
    #[cfg(target_os = "macos")]
    tray: Option<tray_icon::TrayIcon>,
    dirty: bool,
    ready: bool,
    scale: f32,
    alert_since: DateTime<Utc>,
    alert_status: String,
    checking: bool,
    update_status: String,
    available: Option<String>,
    installed: bool,
    last_check: Option<std::time::Instant>,
}

impl Desktop {
    pub fn load(store: Option<&Store>) -> Self {
        let mut prefs: Preferences = store
            .and_then(|s| fs::read(s.dir.join(FILE)).ok())
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default();
        prefs.zoom_delta = prefs.zoom_delta.clamp(-2, 5);
        Self {
            prefs,
            #[cfg(target_os = "macos")]
            tray: None,
            dirty: false,
            ready: false,
            scale: 1.,
            alert_since: Utc::now(),
            alert_status: String::new(),
            checking: false,
            update_status: String::new(),
            available: None,
            installed: false,
            last_check: None,
        }
    }

    // A resize storm updates the in-memory size. Only flush on a settings
    // change, blur, periodic tick or close.
    fn layout(&mut self, physical: Size) -> Size {
        let bounds = [
            physical.width.round() as u32,
            physical.height.round() as u32,
        ];
        if self.ready && self.prefs.window != Some(bounds) {
            self.prefs.window = Some(bounds);
            self.dirty = true;
        }
        self.scale = self
            .prefs
            .zoom()
            .min(physical.width / MIN.width)
            .min(physical.height / MIN.height)
            .max(0.5);
        Size::new(physical.width / self.scale, physical.height / self.scale)
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    Opened(window::Id),
    Restore(window::Id, Option<Size>),
    Close(window::Id),
    Save,
    Quit,
    Tick,
    Zoom(i8),
    Episodes(bool),
    Transfers(bool),
    Minimize(bool),
    #[cfg(target_os = "macos")]
    MenuBar(bool),
    #[cfg(target_os = "macos")]
    Menu(menu::Action),
    Notified(bool),
    Check,
    ScheduledCheck,
    AutoInstall(bool),
    AutoCheck(bool),
    Install,
    Installed(Result<(), String>),
    Checked(Result<Option<String>, String>),
    Releases,
}

fn msg(e: Event) -> Msg {
    Msg::Desktop(Box::new(e))
}

pub fn subscription() -> Subscription<Msg> {
    #[cfg(target_os = "macos")]
    {
        Subscription::batch([window_input(), Subscription::run(menu::events)])
    }
    #[cfg(not(target_os = "macos"))]
    {
        window_input()
    }
}

fn window_input() -> Subscription<Msg> {
    event::listen_with(|event, _, id| {
        Some(msg(match event {
            iced::Event::Window(window::Event::Opened { .. }) => Event::Opened(id),
            iced::Event::Window(window::Event::CloseRequested) => Event::Close(id),
            iced::Event::Window(window::Event::Unfocused) => Event::Save,
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if modifiers.command() && !modifiers.alt() =>
            {
                match key.as_ref() {
                    keyboard::Key::Character("+" | "=") => Event::Zoom(1),
                    keyboard::Key::Character("-") => Event::Zoom(-1),
                    keyboard::Key::Character("0") => Event::Zoom(0),
                    keyboard::Key::Character("q") => Event::Quit,
                    _ => return None,
                }
            }
            _ => return None,
        }))
    })
}

impl App {
    #[cfg(target_os = "macos")]
    fn enable_menu(&mut self, on: bool) {
        if !on {
            self.desktop.tray = None;
        } else if self.desktop.tray.is_none() {
            match menu::install() {
                Ok(handle) => self.desktop.tray = Some(handle),
                Err(e) => self.error = Some(format!("Could not add the menu bar icon. {e}")),
            }
        }
        self.desktop.prefs.menu_bar = self.desktop.tray.is_some();
        self.desktop.dirty = true;
        self.save_desktop();
    }

    pub fn desktop_scale(&self) -> f32 {
        self.desktop.scale
    }

    pub fn desktop_resize(&mut self, logical: Size) -> Task<Msg> {
        if logical.width < 1. || logical.height < 1. {
            return Task::none();
        }
        let before = self.window;
        if !self.desktop.ready {
            self.window = logical;
        } else {
            // Iced's resize event already accounts for the current scale.
            let factor = self.desktop.scale;
            self.window = self
                .desktop
                .layout(Size::new(logical.width * factor, logical.height * factor));
        }
        if before.width < 1100. && self.window.width >= 1100. {
            self.featured_art()
        } else {
            Task::none()
        }
    }

    fn save_desktop(&mut self) {
        if self.desktop.dirty
            && let Some(store) = &self.store
        {
            match self.desktop.prefs.save(store) {
                Ok(()) => self.desktop.dirty = false,
                Err(e) => self.error = Some(format!("Could not save desktop settings. {e}")),
            }
        }
    }

    pub fn download_notice(&self, count: usize) -> Task<Msg> {
        if !self.desktop.prefs.transfers {
            return Task::none();
        }
        alerts::send(if count == 1 {
            "Download complete.".into()
        } else {
            format!("{count} downloads complete.")
        })
    }
    pub fn transfer_notice(&self, count: usize) -> Task<Msg> {
        if count == 0 || !self.desktop.prefs.transfers {
            return Task::none();
        }
        alerts::send(if count == 1 {
            "One episode finished downloading.".into()
        } else {
            format!("{count} episodes finished downloading.")
        })
    }

    pub fn desktop_event(&mut self, event: Event) -> Task<Msg> {
        let desktop = &mut self.desktop;
        match event {
            #[cfg(target_os = "macos")]
            Event::MenuBar(on) => self.enable_menu(on),
            #[cfg(target_os = "macos")]
            Event::Menu(action) if desktop.tray.is_some() => match action {
                menu::Action::Show => {
                    return window::oldest().then(|id| id.map(menu::show).unwrap_or_default());
                }
                menu::Action::Hide => {
                    return window::oldest().then(|id| id.map(menu::hide).unwrap_or_default());
                }
                menu::Action::Quit => return self.desktop_event(Event::Quit),
            },
            Event::Opened(id) => {
                #[cfg(target_os = "macos")]
                if desktop.prefs.menu_bar {
                    self.enable_menu(true);
                }
                return window::monitor_size(id).map(move |size| msg(Event::Restore(id, size)));
            }
            Event::Restore(id, screen) => {
                let target = desktop.prefs.size(screen);
                desktop.ready = true;
                // Request the size at unit zoom. A synchronous size query
                // immediately after resize still reports the old frame on macOS.
                // Applying stored zoom to that stale frame compounds it when
                // the actual resize event arrives.
                if target == self.window {
                    return self.desktop_resize(target);
                }
                let minimum = Size::new(MIN.width.min(target.width), MIN.height.min(target.height));
                if minimum != MIN {
                    // Small displays need a lower OS minimum. layout() keeps
                    // the virtual content area large enough for the controls.
                    return window::set_min_size(id, Some(minimum))
                        .chain(window::resize(id, target));
                }
                return window::resize(id, target);
            }
            Event::Close(id) => {
                self.save_desktop();
                if self.desktop.prefs.minimize {
                    #[cfg(target_os = "macos")]
                    if self.desktop.tray.is_some() {
                        return menu::hide(id);
                    }
                    return window::minimize(id, true);
                }
                return iced::exit();
            }
            Event::Quit => {
                self.save_desktop();
                return iced::exit();
            }
            Event::Save => self.save_desktop(),
            Event::Zoom(step) => {
                desktop.prefs.zoom_delta = if step == 0 {
                    0
                } else {
                    (desktop.prefs.zoom_delta + step.signum()).clamp(-2, 5)
                };
                desktop.dirty = true;
                let task = self.desktop_resize(self.window);
                self.save_desktop();
                return task;
            }
            Event::Episodes(on) => {
                desktop.prefs.episodes = on;
                desktop.alert_since = Utc::now();
                desktop.alert_status.clear();
                desktop.dirty = true;
                self.save_desktop();
            }
            Event::Transfers(on) => {
                desktop.prefs.transfers = on;
                desktop.alert_status.clear();
                desktop.dirty = true;
                self.save_desktop();
            }
            Event::Minimize(on) => {
                desktop.prefs.minimize = on;
                desktop.dirty = true;
                self.save_desktop();
            }
            Event::Tick => {
                self.save_desktop();
                let now = Utc::now();
                let since = std::mem::replace(&mut self.desktop.alert_since, now);
                self.banner = None;
                if self.desktop.prefs.episodes && self.page == crate::Page::Schedule {
                    let start = since.max(now - chrono::Duration::minutes(5));
                    self.banner = self
                        .library
                        .days::<2, _>(start.date_naive(), &Utc)
                        .into_iter()
                        .flatten()
                        .find(|(_, ep)| {
                            ep.marks.watched_at.is_none()
                                && ep.airs.is_some_and(|at| at > start && at <= now)
                        })
                        .map(|(show, ep)| (show.id, ep.id));
                }
                if self.desktop.prefs.episodes
                    && let Some(message) = alerts::airing(&self.library, since, now)
                {
                    return alerts::send(message);
                }
            }
            Event::Notified(ok) => {
                if ok {
                    desktop.alert_status.clear();
                } else {
                    desktop.alert_status =
                        "Notifications unavailable. Check your system settings.".into();
                    return window::oldest().then(|id| {
                        id.map(|id| {
                            window::request_user_attention(
                                id,
                                Some(window::UserAttention::Informational),
                            )
                        })
                        .unwrap_or_default()
                    });
                }
            }
            Event::AutoInstall(on) => {
                desktop.prefs.auto_install = on;
                if on {
                    desktop.prefs.disable_checks = false;
                }
                desktop.dirty = true;
                self.save_desktop();
                if on {
                    return self.desktop_event(Event::Check);
                }
            }
            Event::AutoCheck(on) => {
                desktop.prefs.disable_checks = !on;
                if !on {
                    desktop.prefs.auto_install = false;
                }
                desktop.dirty = true;
                self.save_desktop();
                if on {
                    return self.desktop_event(Event::Check);
                }
            }
            Event::ScheduledCheck
                if !desktop.prefs.disable_checks
                    && desktop
                        .last_check
                        .is_none_or(|at| at.elapsed().as_secs() >= 86400) =>
            {
                return self.desktop_event(Event::Check);
            }
            Event::Install if !desktop.checking && !desktop.installed => {
                if let Some(tag) = desktop.available.clone() {
                    desktop.checking = true;
                    desktop.update_status = "Downloading and verifying update…".into();
                    return Task::perform(updates::install(tag), |r| msg(Event::Installed(r)));
                }
            }
            Event::Installed(result) => {
                desktop.checking = false;
                desktop.update_status = match result {
                    Ok(()) => {
                        desktop.available = None;
                        desktop.installed = true;
                        "Update installed. Quit and reopen TV Time.".into()
                    }
                    Err(e) => e,
                };
            }
            Event::Check if !desktop.checking && !desktop.installed => {
                desktop.last_check = Some(std::time::Instant::now());
                desktop.checking = true;
                desktop.available = None;
                desktop.update_status.clear();
                return Task::perform(updates::check(updates::ENDPOINT), |r| {
                    msg(Event::Checked(r))
                });
            }
            Event::Checked(result) => {
                desktop.checking = false;
                desktop.available = result.as_ref().ok().cloned().flatten();
                if desktop.available.is_some() && desktop.prefs.auto_install {
                    return self.desktop_event(Event::Install);
                }
                desktop.update_status = match result {
                    Ok(Some(version)) => format!("TV Time {version} is available."),
                    Ok(None) => "You have the latest stable version.".into(),
                    Err(e) => e,
                };
            }
            Event::Releases
                if desktop.available.is_some()
                    && open::that_detached(updates::releases()).is_err() =>
            {
                desktop.update_status = format!("Visit {}", updates::releases());
            }
            _ => {}
        }
        Task::none()
    }

    pub fn about_settings(&self) -> Element<'_, Msg> {
        let d = &self.desktop;
        let p = self.colors();
        let control = |label: String, event| {
            button(text(label).size(14))
                .on_press(msg(event))
                .padding([7, 12])
        };
        let mut panel = column![
            text("TV Time").size(22),
            text("Open-source desktop calendar · MIT")
                .size(13)
                .color(p.muted),
            toggler(!d.prefs.disable_checks)
                .label("Check for updates daily")
                .on_toggle(|v| msg(Event::AutoCheck(v))),
            toggler(d.prefs.auto_install)
                .label("Install signed updates automatically")
                .on_toggle(|v| msg(Event::AutoInstall(v)))
        ]
        .spacing(12)
        .width(Fill);
        panel = panel.push(
            row![
                text(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .size(13)
                    .color(p.muted),
                space().width(Fill),
                control(
                    if d.checking {
                        "Checking…"
                    } else {
                        "Check for updates"
                    }
                    .into(),
                    Event::Check
                )
            ]
            .align_y(Center),
        );
        if !d.update_status.is_empty() {
            panel = panel.push(text(&d.update_status).size(13).color(p.muted));
        }
        if d.available.is_some() && !d.checking {
            panel = panel.push(control("Install update".into(), Event::Install));
            panel = panel.push(control("View releases".into(), Event::Releases));
        }

        panel.into()
    }
    pub fn desktop_settings(&self) -> Element<'_, Msg> {
        let d = &self.desktop;
        let p = self.colors();
        let control = move |label: String, event: Event| {
            button(text(label).size(14))
                .padding([7, 12])
                .on_press(msg(event))
                .style(move |_, s| {
                    button::Style {
                        text_color: p.ink,
                        border: iced::border::rounded(22),
                        ..Default::default()
                    }
                    .with_background(match s {
                        button::Status::Hovered => p.ink.scale_alpha(0.16),
                        button::Status::Pressed => p.ink.scale_alpha(0.25),
                        _ => p.control,
                    })
                })
        };
        let shown = (d.scale * 100.).round() as u32;
        let toggle = |name: &str, hint: &str, on, event: fn(bool) -> Event| {
            Self::setting_row(
                name,
                hint,
                toggler(on).size(20).on_toggle(move |v| msg(event(v))),
            )
        };
        let mut panel = column![
            toggle(
                "Notify when episodes air",
                "New episodes in your library",
                d.prefs.episodes,
                Event::Episodes
            ),
            Self::setting_rule(),
            toggle(
                "Notify when downloads finish",
                "Verified files and linked transfers",
                d.prefs.transfers,
                Event::Transfers
            ),
        ]
        .spacing(8)
        .width(Fill);
        if !d.alert_status.is_empty() {
            panel = panel.push(text(&d.alert_status).size(13).color(p.muted));
        }
        let close_label = "Minimize on close";
        #[cfg(target_os = "macos")]
        let close_label = {
            panel = panel.push(Self::setting_rule()).push(toggle(
                "Show in menu bar",
                "Access TV Time from the menu bar",
                d.prefs.menu_bar,
                Event::MenuBar,
            ));
            if d.tray.is_some() {
                "Hide on close"
            } else {
                close_label
            }
        };
        let hint = if d.prefs.zoom() > d.scale + 0.005 {
            format!(
                "Enlarge the window to reach {}%.",
                (d.prefs.zoom() * 100.).round()
            )
        } else {
            "Select the percentage to reset.".into()
        };
        panel = panel
            .push(Self::setting_rule())
            .push(toggle(
                close_label,
                "Keep downloading until you quit",
                d.prefs.minimize,
                Event::Minimize,
            ))
            .push(Self::setting_rule())
            .push(Self::setting_row(
                "Zoom",
                hint,
                row![
                    control("−".into(), Event::Zoom(-1)),
                    control(format!("{shown}%"), Event::Zoom(0)),
                    control("+".into(), Event::Zoom(1))
                ]
                .spacing(5)
                .align_y(Center),
            ));
        if d.prefs.minimize {
            panel = panel.push(control("Quit TV Time".into(), Event::Quit));
        }
        panel.into()
    }
}

#[cfg(target_os = "macos")]
pub fn align_lights(scale: f32) -> Task<Msg> {
    // AppKit can relayout its title bar after the current event finishes.
    Task::batch([
        position_lights(scale),
        Task::perform(
            async { tokio::time::sleep(std::time::Duration::from_millis(120)).await },
            |_| Msg::RealignLights,
        ),
    ])
}

#[cfg(target_os = "macos")]
pub fn position_lights(scale: f32) -> Task<Msg> {
    use objc2_app_kit::{NSView, NSWindowButton as Button, NSWindowStyleMask};
    use raw_window_handle::RawWindowHandle;
    window::oldest().then(move |id| {
        let Some(id) = id else { return Task::none() };
        window::run(id, move |handle| {
            let Ok(raw) = handle.window_handle() else {
                return;
            };
            let RawWindowHandle::AppKit(native) = raw.as_raw() else {
                return;
            };
            // Iced runs this callback on AppKit's main thread with the view alive.
            let view = unsafe { native.ns_view.cast::<NSView>().as_ref() };
            let Some(win) = view.window() else { return };
            if win.styleMask().contains(NSWindowStyleMask::FullScreen) {
                return;
            }
            let Some(close) = win.standardWindowButton(Button::CloseButton) else {
                return;
            };
            // Keep native buttons, hit testing and fullscreen behavior. Expand
            // the titlebar container from its top edge so the controls fit.
            let Some(bar) = (unsafe { close.superview() }) else {
                return;
            };
            let Some(group) = (unsafe { bar.superview() }) else {
                return;
            };
            let mut frame = group.frame();
            let height = 48. * f64::from(scale);
            if !(20.0..=80.0).contains(&frame.size.height) {
                return;
            }
            frame.origin.y += frame.size.height - height;
            frame.size.height = height;
            if group.frame() != frame {
                group.setFrame(frame);
            }
            group.layoutSubtreeIfNeeded();
            // The native button bar can have a different height and origin
            // from its container. Convert the toolbar into its coordinates.
            let mut toolbar = view.bounds();
            if !view.isFlipped() {
                toolbar.origin.y += toolbar.size.height - height;
            }
            toolbar.size.height = height;
            let target = bar.convertRect_fromView(toolbar, Some(view));
            for kind in [
                Button::CloseButton,
                Button::MiniaturizeButton,
                Button::ZoomButton,
            ] {
                if let Some(button) = win.standardWindowButton(kind) {
                    let mut rect = button.frame();
                    rect.origin.y = target.origin.y + (target.size.height - rect.size.height) * 0.5;
                    button.setFrameOrigin(rect.origin);
                }
            }
        })
        .map(|_| Msg::Redraw)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::futures::StreamExt;
    use iced_test::runtime::{Action, task::into_stream};

    #[test]
    fn restores_within_smaller_monitor_and_keeps_zoom_readable() {
        let mut d = Desktop::load(None);
        d.ready = true;
        d.prefs.window = Some([2900, 2010]);
        let target = d.prefs.size(Some(Size::new(1366., 768.)));
        assert_eq!(target, Size::new(1334., 672.));
        d.prefs.zoom_delta = 5;
        let logical = d.layout(target);
        assert!(logical.width >= MIN.width && logical.height >= MIN.height - 0.01);
        assert!(d.scale > 1. && d.scale < 1.5);
        assert_eq!(d.layout(MIN), MIN);
        assert_eq!(d.scale, 1.);
        d.layout(Size::new(2000., 1400.));
        assert_eq!(d.scale, 1.5);
        let small = d.prefs.size(Some(Size::new(800., 600.)));
        assert_eq!(small, Size::new(768., 504.));
        let logical = d.layout(small);
        assert!(logical.width >= MIN.width && logical.height >= MIN.height - 0.01);
        d.prefs.window = Some([0, 0]);
        assert_eq!(d.prefs.size(None), DEFAULT);
    }

    #[test]
    fn device_preferences_persist_independently_and_bad_settings_fall_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().to_owned()));
        assert!(
            !app.desktop.prefs.episodes
                && !app.desktop.prefs.transfers
                && !app.desktop.prefs.minimize
        );
        app.desktop.ready = true;
        let _ = app.desktop_resize(Size::new(1240., 840.));
        let _ = app.desktop_event(Event::Zoom(1));
        assert_eq!(app.desktop_scale(), 1.1);
        let _ = app.desktop_event(Event::Episodes(true));
        let _ = app.desktop_event(Event::Transfers(true));
        let _ = app.desktop_event(Event::Minimize(true));
        assert_eq!(Desktop::load(app.store.as_ref()).prefs, app.desktop.prefs);
        assert!(!dir.path().join("library.json").exists());
        let _ = app.desktop_event(Event::Zoom(0));
        assert_eq!(app.window, Size::new(1240., 840.));
        let _ = app.desktop_resize(Size::new(0., 0.));
        assert_eq!(app.desktop.prefs.window, Some([1240, 840]));
        fs::write(dir.path().join(FILE), "invalid").unwrap();
        assert_eq!(
            Desktop::load(app.store.as_ref()).prefs,
            Preferences::default()
        );
    }

    #[tokio::test]
    async fn changing_monitors_restores_new_size_before_reapplying_zoom() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().to_owned()));
        let id = window::Id::unique();
        let size = Size::new(1098., 702.);
        app.desktop.prefs.window = Some([1098, 702]);
        app.desktop.prefs.zoom_delta = 1;
        let mut events =
            into_stream(app.desktop_event(Event::Restore(id, Some(Size::new(1728., 1117.)))))
                .unwrap();
        assert!(
            matches!(events.next().await,Some(Action::Window(window::Action::Resize(i,s))) if i==id && s==size)
        );
        assert!(events.next().await.is_none());
        let _ = app.desktop_resize(size);
        assert_eq!(app.desktop_scale(), 1.1);
        let _ = app.desktop_event(Event::Zoom(1));
        assert_eq!(app.desktop.prefs.window, Some([1098, 702]));
        assert!((app.window.height - MIN.height).abs() < 0.01);
    }

    #[tokio::test]
    async fn close_quits_by_default_and_minimizes_only_when_requested() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::with_store(Store::at(dir.path().to_owned()));
        let id = window::Id::unique();
        let mut close = into_stream(app.desktop_event(Event::Close(id))).unwrap();
        assert!(matches!(close.next().await, Some(Action::Exit)));
        let _ = app.desktop_event(Event::Minimize(true));
        let mut close = into_stream(app.desktop_event(Event::Close(id))).unwrap();
        assert!(
            matches!(close.next().await,Some(Action::Window(window::Action::Minimize(i,true))) if i==id)
        );
        assert_eq!(app.transfer_notice(1).units(), 0);
        let _ = app.desktop_event(Event::Transfers(true));
        assert_eq!(app.transfer_notice(0).units(), 0);
        // Only inspect the queued task. Tests never publish a real alert.
        assert!(app.transfer_notice(1).units() > 0);
    }
}
