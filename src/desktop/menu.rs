//! macOS status item. Only App::desktop_event creates or drops an icon,
//! keeping AppKit objects on the main thread after Iced opens its window.
use super::{Event, Msg, Task, msg, window};
use iced::futures::{Stream, StreamExt, channel::mpsc};
use std::sync::Arc;
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

const SHOW: &str = "tvtime.show";
const HIDE: &str = "tvtime.hide";
const QUIT: &str = "tvtime.quit";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Show,
    Hide,
    Quit,
}

fn decode(id: &str) -> Option<Action> {
    match id {
        SHOW => Some(Action::Show),
        HIDE => Some(Action::Hide),
        QUIT => Some(Action::Quit),
        _ => None,
    }
}

// Deliver input through Iced's event loop, including while its only window
// is hidden. Mouse movement on the status bar doesn't need a queue.
pub(super) fn events() -> impl Stream<Item = Msg> {
    let (sender, receiver) = mpsc::unbounded();
    TrayIconEvent::set_event_handler(Some(|_| {}));
    MenuEvent::set_event_handler(Some(Arc::new(move |event| {
        if let Some(action) = decode(event.id.as_ref()) {
            let _ = sender.unbounded_send(action);
        }
    })));
    receiver.map(|action| msg(Event::Menu(action)))
}

fn icon() -> Result<Icon, Box<dyn std::error::Error>> {
    // Alpha mask rendered from assets/mark.svg at twice the menu-bar size.
    let rgba = image::load_from_memory(include_bytes!("menu-template.png"))?.to_rgba8();
    let (w, h) = rgba.dimensions();
    Ok(Icon::from_rgba_with_scale(rgba.into_raw(), w, h, 2.)?)
}

pub(super) fn install() -> Result<TrayIcon, Box<dyn std::error::Error>> {
    let menu = Menu::with_items(&[
        &MenuItem::with_id(SHOW, "Show TV Time", true, None),
        &MenuItem::with_id(HIDE, "Hide TV Time", true, None),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id(QUIT, "Quit TV Time", true, None),
    ])?;
    Ok(TrayIconBuilder::new()
        .with_autosave_name("app.tvtime.desktop")
        .with_tooltip("TV Time")
        .with_icon_templated(icon()?)
        .with_menu(Box::new(menu))
        .build()?)
}

pub(super) fn show(id: window::Id) -> Task<Msg> {
    window::set_mode(id, window::Mode::Windowed)
        .chain(window::minimize(id, false))
        .chain(window::gain_focus(id))
}

pub(super) fn hide(id: window::Id) -> Task<Msg> {
    window::set_mode(id, window::Mode::Hidden)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced_test::runtime::{Action as Runtime, task::into_stream};

    #[test]
    fn native_commands_are_namespaced() {
        assert_eq!(decode("tvtime.show"), Some(Action::Show));
        assert_eq!(decode("tvtime.hide"), Some(Action::Hide));
        assert_eq!(decode("tvtime.quit"), Some(Action::Quit));
        assert_eq!(decode("other.quit"), None);
        assert!(icon().is_ok());
    }

    #[tokio::test]
    async fn show_unminimizes_before_requesting_focus() {
        let id = window::Id::unique();
        let mut stream = into_stream(hide(id).chain(show(id))).unwrap();
        assert!(
            matches!(stream.next().await,Some(Runtime::Window(window::Action::SetMode(i,window::Mode::Hidden))) if i==id)
        );
        assert!(
            matches!(stream.next().await,Some(Runtime::Window(window::Action::SetMode(i,window::Mode::Windowed))) if i==id)
        );
        assert!(
            matches!(stream.next().await,Some(Runtime::Window(window::Action::Minimize(i,false))) if i==id)
        );
        assert!(
            matches!(stream.next().await,Some(Runtime::Window(window::Action::GainFocus(i))) if i==id)
        );
    }
}
