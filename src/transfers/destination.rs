//! Per-add preferences refer to the download client's filesystem. A desktop
//! on macOS or Linux can still target an absolute Windows drive path.
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Destination {
    pub folder: String,
    pub category: String,
}

impl Kind {
    pub fn supports_folder(self) -> bool {
        matches!(
            self,
            Self::Transmission | Self::Qbit | Self::Aria | Self::Deluge
        )
    }
}

impl Destination {
    pub fn validate(&self, kind: Kind) -> Outcome<()> {
        let folder = &self.folder;
        if !folder.is_empty() {
            if !kind.supports_folder() {
                return Err(format!(
                    "{kind} does not support a custom download folder in TV Time."
                ));
            }
            let windows = matches!(folder.as_bytes(), [drive,b':',b'/'|b'\\',..] if drive.is_ascii_alphabetic());
            let unix =
                folder.starts_with('/') && !folder.starts_with("//") && !folder.contains('\\');
            if folder.len() > 4096
                || folder.trim() != folder
                || folder.chars().any(char::is_control)
                || !(windows || unix)
                || windows && folder[2..].contains(['<', '>', ':', '"', '|', '?', '*'])
                || folder
                    .split(['/', '\\'])
                    .any(|p| matches!(p.trim(), "." | ".."))
            {
                return Err("Enter an absolute client folder such as /media/TV or D:\\TV without relative segments.".into());
            }
        }
        let category = &self.category;
        if !category.is_empty() {
            if kind != Kind::Qbit {
                return Err("Only qBittorrent supports a category in TV Time.".into());
            }
            // A slash separates qBittorrent subcategories. Never accept an
            // absolute path, an empty segment or an upward traversal.
            if category.len() > 255
                || category.chars().any(char::is_control)
                || category.contains(['<', '>', ':', '"', '|', '?', '*', '\\'])
                || category
                    .split('/')
                    .any(|p| p.trim() != p || p.is_empty() || p.ends_with('.'))
            {
                return Err("Enter a category such as Shows or Shows/Drama.".into());
            }
        }
        Ok(())
    }
}
