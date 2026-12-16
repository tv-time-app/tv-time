//! Device preferences stay out of library imports.
use crate::{App, Store, locale::Language};
use iced::{Color, Theme, color, theme::Mode};
use serde::{Deserialize, Serialize};
use std::{fmt, fs, io::Write};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Appearance {
    #[default]
    Dark,
    Light,
    System,
}
impl fmt::Display for Appearance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayPrefs {
    pub appearance: Appearance,
    pub language: Language,
    pub codes: bool,
    pub show_downloads: bool,
    pub group: bool,
    #[serde(rename = "calendar_wallpaper", alias = "intensity")]
    pub intensity: u8,
    pub rotate: bool,
    pub list: bool,
    pub sort: Order,
}
impl Default for DisplayPrefs {
    fn default() -> Self {
        Self {
            appearance: Appearance::Dark,
            language: Language::default(),
            codes: true,
            show_downloads: true,
            group: true,
            intensity: 34,
            rotate: true,
            list: false,
            sort: Order::Name,
        }
    }
}
impl DisplayPrefs {
    pub fn load(store: Option<&Store>) -> Self {
        store
            .and_then(|s| fs::read(s.dir.join("appearance.json")).ok())
            .and_then(|v| {
                let mut value: serde_json::Value = serde_json::from_slice(&v).ok()?;
                // Upgrade the previous flat calendar default once. New explicit zeroes persist.
                if value["intensity"].as_u64() == Some(0) {
                    value.as_object_mut()?.remove("intensity");
                }
                serde_json::from_value(value).ok()
            })
            .unwrap_or_default()
    }
    fn save(self, store: &Store) -> std::io::Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(&store.dir)?;
        tmp.write_all(&serde_json::to_vec(&self)?)?;
        tmp.persist(store.dir.join("appearance.json"))?;
        Ok(())
    }
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Order {
    #[default]
    Name,
    Recent,
    Remaining,
    Progress,
}
impl fmt::Display for Order {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Name => "Title",
            Self::Recent => "Last watched",
            Self::Remaining => "Unwatched",
            Self::Progress => "Progress",
        })
    }
}
#[derive(Debug, Clone, Copy)]
pub enum Change {
    Theme(Appearance),
    Language(Language),
    Codes(bool),
    Downloads(bool),
    Group(bool),
    Intensity(u8),
    Rotate(bool),
    List(bool),
    Sort(Order),
}
#[derive(Clone, Copy)]
pub struct Colors {
    pub dark: bool,
    pub paper: Color,
    pub sheet: Color,
    pub card: Color,
    pub ink: Color,
    pub muted: Color,
    pub fire: Color,
    pub accent: Color,
    pub control: Color,
    pub lagoon: Color,
    pub blush: Color,
    pub line: Color,
}
impl Colors {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                dark,
                paper: color!(0x101010),
                sheet: color!(0x171717),
                card: color!(0x212121),
                ink: color!(0xfafafa),
                muted: color!(0xb0b0b0),
                fire: color!(0xfafafa),
                accent: color!(0xeeeeee),
                control: color!(0x2c2c2c),
                lagoon: color!(0xdedede),
                blush: color!(0x313131),
                line: Color::from_rgba8(255, 255, 255, 0.13),
            }
        } else {
            Self {
                dark,
                paper: color!(0xf8f8f8),
                sheet: color!(0xf8f8f8),
                card: Color::WHITE,
                ink: color!(0x131313),
                muted: color!(0x606060),
                fire: color!(0x131313),
                accent: color!(0x242424),
                control: color!(0xe8e8e8),
                lagoon: color!(0x292929),
                blush: color!(0xe2e2e2),
                line: Color::from_rgba8(0, 0, 0, 0.13),
            }
        }
    }
    pub fn of(t: &Theme) -> Self {
        Self::new(t.extended_palette().is_dark)
    }
    pub fn theme(self) -> Theme {
        Theme::custom(
            if self.dark {
                "Monochrome Dark"
            } else {
                "Monochrome Light"
            },
            iced::theme::Palette {
                background: self.paper,
                text: self.ink,
                primary: self.ink,
                success: self.lagoon,
                danger: self.fire,
                warning: self.accent,
            },
        )
    }
}
impl App {
    pub fn colors(&self) -> Colors {
        Colors::new(match self.display.appearance {
            Appearance::Dark => true,
            Appearance::Light => false,
            Appearance::System => self.system_mode == Mode::Dark,
        })
    }
    pub fn change_display(&mut self, change: Change) {
        let mut prefs = self.display;
        match change {
            Change::Theme(v) => prefs.appearance = v,
            Change::Language(v) => prefs.language = v,
            Change::Codes(v) => prefs.codes = v,
            Change::Downloads(v) => prefs.show_downloads = v,
            Change::Group(v) => prefs.group = v,
            Change::Intensity(v) => prefs.intensity = v.min(55),
            Change::Rotate(v) => prefs.rotate = v,
            Change::List(v) => prefs.list = v,
            Change::Sort(v) => prefs.sort = v,
        }
        if let Some(store) = &self.store {
            if let Err(e) = prefs.save(store) {
                self.error = Some(format!("Could not save appearance. {e}"));
                return;
            }
            self.display = prefs;
        }
    }
}
