use super::{Files, Language, Player, Result};
use std::{
    ffi::OsString,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::NamedTempFile;

const VIDEO: &[&str] = &[
    "mp4", "m4v", "mkv", "mov", "webm", "avi", "mpeg", "mpg", "ts", "m2ts", "ogv",
];
const SUBTITLES: &[&str] = &["srt", "vtt", "ass", "ssa"];

#[derive(Clone, Copy)]
pub enum Kind {
    Video,
    Subtitle,
}
impl Kind {
    fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Video => VIDEO,
            Self::Subtitle => SUBTITLES,
        }
    }
    pub fn validate(self, path: &Path) -> Result<PathBuf> {
        if !path.is_absolute() {
            return Err("Choose a local file.".into());
        }
        let path = path
            .canonicalize()
            .map_err(|_| "File unavailable. Choose it again.")?;
        if !path.is_file()
            || !path
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|ext| {
                    self.extensions()
                        .iter()
                        .any(|v| ext.eq_ignore_ascii_case(v))
                })
        {
            return Err("Choose a supported media file.".into());
        }
        Ok(path)
    }
    pub async fn pick(self) -> Result<Option<PathBuf>> {
        let label = match self {
            Self::Video => "Video",
            Self::Subtitle => "Subtitles",
        };
        let Some(item) = rfd::AsyncFileDialog::new()
            .add_filter(label, self.extensions())
            .pick_file()
            .await
        else {
            return Ok(None);
        };
        self.validate(item.path()).map(Some)
    }
}

pub(super) fn sidecar(video: &Path, language: Language) -> Option<PathBuf> {
    for prefix in [format!("{}.", language.code()), String::new()] {
        for ext in SUBTITLES {
            let candidate = video.with_extension(format!("{prefix}{ext}"));
            if candidate.is_file() && !candidate.is_symlink() {
                return Some(candidate);
            }
        }
    }
    None
}

// Keep the download with the app's private data, never overwrite a user's file.
pub(super) fn store_subtitle(
    root: &Path,
    key: &str,
    language: Language,
    id: u64,
    bytes: &[u8],
) -> Result<PathBuf> {
    let dir = root.join("Subtitles");
    std::fs::create_dir_all(&dir).map_err(|_| "Cannot create subtitle folder.")?;
    let file = dir.join(format!("{key}-{}-{id}.srt", language.code()));
    let mut tmp = NamedTempFile::new_in(&dir).map_err(|_| "Cannot create subtitle file.")?;
    tmp.write_all(bytes)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|_| "Cannot write subtitle file.")?;
    match tmp.persist_noclobber(&file) {
        Ok(_) => Ok(file),
        Err(e)
            if e.error.kind() == std::io::ErrorKind::AlreadyExists
                && !file.is_symlink()
                && std::fs::metadata(&file)
                    .is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
                && std::fs::read(&file).is_ok_and(|v| v == bytes) =>
        {
            Ok(file)
        }
        Err(_) => Err("Cannot save subtitles. Check for an existing file.".into()),
    }
}

fn player_command(player: Player, files: &Files) -> Result<(PathBuf, Vec<OsString>)> {
    let video = Kind::Video.validate(files.video.as_deref().ok_or("Choose a video first.")?)?;
    let mut args = Vec::new();
    if player == Player::System {
        return Ok((video, args));
    }
    let program = match player {
        Player::System => unreachable!(),
        #[cfg(target_os = "macos")]
        Player::Iina => {
            args.push("--no-stdin".into());
            PathBuf::from("/Applications/IINA.app/Contents/MacOS/iina-cli")
        }
        #[cfg(target_os = "macos")]
        Player::Vlc => PathBuf::from("/Applications/VLC.app/Contents/MacOS/VLC"),
        #[cfg(target_os = "windows")]
        Player::Vlc => ["ProgramFiles", "ProgramFiles(x86)"]
            .iter()
            .filter_map(std::env::var_os)
            .map(|p| PathBuf::from(p).join(r"VideoLAN\VLC\vlc.exe"))
            .find(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\VideoLAN\VLC\vlc.exe")),
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        Player::Vlc => PathBuf::from("vlc"),
    };
    if let Some(sub) = &files.subtitle {
        let path = Kind::Subtitle.validate(sub)?;
        let mut arg = OsString::from(if player == Player::Vlc {
            "--sub-file="
        } else {
            "--mpv-sub-file="
        });
        arg.push(path);
        args.push(arg)
    }
    args.push(video.into_os_string());
    Ok((program, args))
}

pub(super) fn play(player: Player, files: Files) -> Result<()> {
    let (target, args) = player_command(player, &files)?;
    if player == Player::System {
        return open::that(target).map_err(|_| "Could not open the default video player.".into());
    }
    let mut child = Command::new(target)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| format!("Could not launch {player}. Check that it is installed."))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn subtitle_downloads_preserve_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let save = |data: &[u8]| store_subtitle(dir.path(), "9-19", Language::Arabic, 17, data);
        let file = save(b"test").unwrap();
        assert_eq!(save(b"test").unwrap(), file);
        std::fs::write(&file, b"user copy").unwrap();
        assert!(save(b"new").is_err());
        assert_eq!(std::fs::read(file).unwrap(), b"user copy");
    }
    #[test]
    fn preferred_sidecar_and_player_arguments_use_literal_paths() {
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("Episode 3 (test).MKV");
        let english = video.with_extension("en.srt");
        let fallback = video.with_extension("srt");
        for path in [&video, &english, &fallback] {
            std::fs::write(path, b"").unwrap()
        }
        let video = Kind::Video.validate(&video).unwrap();
        let files = Files {
            video: Some(video.clone()),
            subtitle: sidecar(&video, Language::default()),
        };
        assert_eq!(
            files.subtitle.as_ref().unwrap(),
            &english.canonicalize().unwrap()
        );
        let (_, args) = player_command(Player::Vlc, &files).unwrap();
        assert_eq!(args.len(), 2);
        assert_eq!(args[1], video);
        assert_eq!(
            args[0],
            format!("--sub-file={}", english.canonicalize().unwrap().display()).as_str()
        );
        #[cfg(target_os = "macos")]
        {
            let (program, args) = player_command(Player::Iina, &files).unwrap();
            assert!(program.ends_with("iina-cli"));
            assert_eq!(args[0], "--no-stdin");
            assert_eq!(
                args[1],
                format!(
                    "--mpv-sub-file={}",
                    english.canonicalize().unwrap().display()
                )
                .as_str()
            );
            assert_eq!(args[2], video);
        }
        let (_, args) = player_command(Player::System, &files).unwrap();
        assert!(args.is_empty());
        std::fs::remove_file(english).unwrap();
        assert!(player_command(Player::Vlc, &files).is_err());
        assert_eq!(
            sidecar(&video, Language::default()),
            Some(fallback.canonicalize().unwrap())
        );
        assert!(Kind::Video.validate(&fallback).is_err());
        assert!(Kind::Video.validate(Path::new("relative.mp4")).is_err());
    }
}
