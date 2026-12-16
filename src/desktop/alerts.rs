use super::{Event, Msg, Task, msg};
use chrono::{DateTime, Duration, Utc};
use std::process::Command;
use tv_time_core::Library;

/// Use UTC boundaries so local DST transitions cannot repeat a notice. A
/// laptop waking from sleep should not replay a whole night's episode alerts.
pub(super) fn airing(lib: &Library, since: DateTime<Utc>, now: DateTime<Utc>) -> Option<String> {
    let start = since.max(now - Duration::minutes(5));
    if start >= now {
        return None;
    }
    let days = lib.days::<2, _>(start.date_naive(), &Utc);
    let mut due = days.into_iter().flatten().filter(|(_, ep)| {
        ep.marks.watched_at.is_none() && ep.airs.is_some_and(|t| start < t && t <= now)
    });
    let (show, ep) = due.next()?;
    let count = 1 + due.count();
    if count > 1 {
        return Some(format!("{count} episodes are airing now."));
    }
    let name: String = show
        .name
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    Some(format!("{name} · {} is airing now.", ep.code()))
}

pub(super) fn send(body: String) -> Task<Msg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                command(&body).output().is_ok_and(|o| o.status.success())
            })
            .await
            .unwrap_or(false)
        },
        |ok| msg(Event::Notified(ok)),
    )
}

// Never interpolate external show titles into script source or shell text.
#[cfg(target_os = "macos")]
fn command(body: &str) -> Command {
    let mut cmd = Command::new("/usr/bin/osascript");
    cmd.args([
        "-e",
        "on run argv\n display notification (item 1 of argv) with title \"TV Time\"\nend run",
        "--",
        body,
    ]);
    cmd
}

#[cfg(target_os = "windows")]
fn command(body: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new("powershell.exe");
    cmd.creation_flags(0x08000000);
    cmd.env("TV_TIME_NOTICE",body).args(["-NoProfile","-NonInteractive","-Command", r#"
        $ErrorActionPreference='Stop'
        Add-Type -AssemblyName System.Windows.Forms,System.Drawing
        $icon=New-Object System.Windows.Forms.NotifyIcon
        try {
            $icon.Icon=[System.Drawing.SystemIcons]::Information
            $icon.Visible=$true
            $icon.ShowBalloonTip(4000,'TV Time',$env:TV_TIME_NOTICE,[System.Windows.Forms.ToolTipIcon]::Info)
            Start-Sleep -Seconds 5
        } finally { $icon.Dispose() }
    "#]);
    cmd
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn command(body: &str) -> Command {
    let mut cmd = Command::new("notify-send");
    let escaped = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    cmd.args(["--app-name=TV Time", "--", "TV Time", &escaped]);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    use tv_time_core::{Episode, Marks, Show};

    #[test]
    fn notifications_only_include_new_visible_unwatched_episodes() {
        let now: DateTime<Utc> = "2026-01-01T00:00:00Z".parse().unwrap();
        let mut lib = Library::default();
        let ep = |id, offset| Episode {
            id,
            season: 1,
            number: Some(id as u32),
            title: "Episode".into(),
            special: false,
            airs: Some(now + Duration::seconds(offset)),
            marks: Marks::default(),
        };
        lib.merge(Show {
            id: 10,
            name: "Harbor".into(),
            episodes: vec![ep(1, -600), ep(2, -60), ep(3, 1), ep(4, 0), ep(5, -30)],
        });
        let since = now - Duration::seconds(60);
        assert_eq!(
            airing(&lib, since, now),
            Some("2 episodes are airing now.".into())
        );
        assert!(
            airing(&lib, since - Duration::hours(1), now)
                .unwrap()
                .starts_with("3 ")
        );
        lib.shows[0].episodes[3].marks.watched_at = Some(now);
        assert_eq!(
            airing(&lib, since, now),
            Some("Harbor · S01E05 is airing now.".into())
        );
        assert!(airing(&lib, now, now).is_none());
        lib.hidden.insert(10);
        assert!(airing(&lib, since, now).is_none());
    }

    #[test]
    fn notification_titles_are_never_evaluated_as_commands() {
        let payload = "\" & unexpected()";
        let cmd = command(payload);
        #[cfg(target_os = "macos")]
        assert_eq!(cmd.get_args().last().unwrap(), payload);
        #[cfg(target_os = "windows")]
        assert!(
            cmd.get_envs()
                .any(|(_, v)| v == Some(std::ffi::OsStr::new(payload)))
        );
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        assert_eq!(cmd.get_args().last().unwrap(), "\" &amp; unexpected()");
    }
}
