//! Stable release checks and signed desktop updates.
use reqwest::StatusCode;
use serde::Deserialize;
pub(super) const ENDPOINT: &str = "https://api.github.com/repositories/1499400851/releases/latest";
pub(super) fn releases() -> String {
    let owner = option_env!("TV_TIME_GITHUB_OWNER").unwrap_or("tv-time-app");
    format!("https://github.com/{owner}/tv-time/releases/latest")
}
const UNPUBLISHED: &str = "No public stable release is available yet.";
const INVALID: &str = "The release server returned an unexpected version.";

fn version(tag: &str) -> Option<[u32; 3]> {
    let mut parts = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut out = [0; 3];
    for part in &mut out {
        let value = parts.next()?;
        if !value.bytes().all(|n| n.is_ascii_digit()) {
            return None;
        }
        *part = value.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

pub(super) async fn check(url: &str) -> Result<Option<String>, String> {
    let response = crate::provider::client()?
        .get(url)
        .send()
        .await
        .map_err(|_| "Check your connection and try again.")?;
    match response.status() {
        StatusCode::NOT_FOUND => return Err(UNPUBLISHED.into()),
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS => {
            return Err("GitHub limited update checks. Try again later.".into());
        }
        StatusCode::OK => {}
        code => {
            return Err(format!(
                "Could not check for updates (HTTP {}).",
                code.as_u16()
            ));
        }
    }
    let info: Release = response.json().await.map_err(|_| INVALID)?;
    if info.prerelease || info.draft {
        return Err(UNPUBLISHED.into());
    }
    let latest = version(&info.tag_name).ok_or(INVALID)?;
    let installed = version(env!("CARGO_PKG_VERSION")).ok_or(INVALID)?;
    Ok((latest > installed).then_some(info.tag_name))
}

fn asset() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Ok("tv-time-macos-arm64.zip"),
        ("linux", "x86_64") => Ok("tv-time-linux-x86_64.tar.gz"),
        ("windows", "x86_64") => Ok("tv-time-windows-x86_64.zip"),
        _ => Err("No package for this platform. Visit Releases.".into()),
    }
}

async fn download(client: &reqwest::Client, url: String, limit: usize) -> Result<Vec<u8>, String> {
    let mut res = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| "Update unavailable. Try again later.")?;
    let mut out = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| "Download interrupted.")? {
        if out.len() + chunk.len() > limit {
            return Err("Unexpected update size.".into());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

fn verify(key: &[u8], tag: &str, name: &str, data: &[u8], signature: &[u8]) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let message = format!("{tag} {name} {:x}", Sha256::digest(data));
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(message.as_bytes(), signature)
        .map_err(|_| "Invalid update signature. Nothing installed.".into())
}

pub(super) async fn install(tag: String) -> Result<(), String> {
    if version(&tag).ok_or(INVALID)? <= version(env!("CARGO_PKG_VERSION")).ok_or(INVALID)? {
        return Err(INVALID.into());
    }
    let name = asset()?.to_owned();
    #[cfg(target_os = "linux")]
    let image = appimage::running()?;
    #[cfg(target_os = "linux")]
    let name = if image.is_some() {
        format!(
            "TV-Time-{}-Linux-x86_64.AppImage",
            tag.trim_start_matches('v')
        )
    } else {
        name
    };
    // The numeric repository remains stable when the project changes owners.
    let repo: serde_json::Value = crate::provider::client()?
        .get("https://api.github.com/repositories/1499400851")
        .send()
        .await
        .map_err(|_| "Cannot reach GitHub.")?
        .json()
        .await
        .map_err(|_| INVALID)?;
    let owner = repo["owner"]["login"]
        .as_str()
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .ok_or(INVALID)?;
    let url = format!("https://github.com/{owner}/tv-time/releases/download/{tag}/{name}");
    let client = reqwest::Client::builder()
        .https_only(true)
        .timeout(std::time::Duration::from_secs(240))
        .build()
        .map_err(|_| "Cannot start update.")?;
    let sig = download(&client, format!("{url}.sig"), 64).await?;
    let bytes = download(&client, url, 256 * 1024 * 1024).await?;
    tokio::task::spawn_blocking(move || {
        verify(include_bytes!("../../assets/update-ed25519.pub"), &tag, &name, &bytes, &sig)?;
        #[cfg(target_os = "linux")]
        if let Some(path) = image {
            return appimage::replace(&path, &bytes)
                .map_err(|_| String::from("Cannot replace this AppImage. Move it to a writable folder or download the release manually."));
        }
        replace(&bytes).map_err(|_|String::from("Could not install. Move TV Time to a writable location or download the release manually."))
    }).await.map_err(|_|"Update interrupted.")?
}

#[cfg(any(target_os = "linux", all(test, unix)))]
mod appimage {
    use std::{
        fs,
        io::{self, Read, Write},
        os::unix::fs::PermissionsExt,
        path::Path,
    };

    #[cfg(target_os = "linux")]
    pub(super) fn running() -> Result<Option<std::path::PathBuf>, String> {
        let Some(root) = std::env::var_os("APPDIR") else {
            return Ok(None);
        };
        // An unrelated parent AppImage may pass on its environment.
        let exe = std::env::current_exe().map_err(|_| "Cannot locate TV Time.")?;
        if Path::new(&root)
            .join("usr/bin/tv-time")
            .canonicalize()
            .ok()
            .as_ref()
            != Some(&exe)
        {
            return Ok(None);
        }
        let path = std::env::var_os("APPIMAGE")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or("Cannot locate the original AppImage.")?;
        Ok(Some(path))
    }

    fn type_two(bytes: &[u8]) -> bool {
        bytes.starts_with(b"\x7fELF") && bytes.get(8..11) == Some(b"AI\x02")
    }

    // Replace the original portable image, never a file in its temporary
    // mount or extract-and-run directory. A failed write leaves it intact.
    pub(super) fn replace(path: &Path, data: &[u8]) -> io::Result<()> {
        let old = path.symlink_metadata()?;
        if !old.is_file() || !type_two(data) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut header = [0; 11];
        fs::File::open(path)?.read_exact(&mut header)?;
        if !type_two(&header) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(data)?;
        temp.as_file()
            .set_permissions(fs::Permissions::from_mode(old.permissions().mode() & 0o777))?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }

    #[test]
    fn swaps_only_regular_images_and_preserves_execute_bits() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("TV Time.AppImage");
        let link = dir.path().join("link");
        let old = b"\x7fELF1234AI\x02old";
        let new = b"\x7fELF1234AI\x02new";
        fs::write(&image, b"other").unwrap();
        assert!(replace(&image, new).is_err());
        fs::write(&image, old).unwrap();
        fs::set_permissions(&image, fs::Permissions::from_mode(0o751)).unwrap();
        std::os::unix::fs::symlink(&image, &link).unwrap();
        assert!(replace(&link, new).is_err());
        assert!(replace(&image, b"bad").is_err());
        assert_eq!(fs::read(&image).unwrap(), old);
        replace(&image, new).unwrap();
        assert_eq!(fs::read(&image).unwrap(), new);
        assert_eq!(
            image.metadata().unwrap().permissions().mode() & 0o777,
            0o751
        );
    }
}

#[cfg(target_os = "macos")]
fn replace(bytes: &[u8]) -> std::io::Result<()> {
    use std::{fs, io::Error, process::Command};
    let exe = std::env::current_exe()?;
    let app = exe
        .ancestors()
        .nth(3)
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "app")
                && path.join("Contents/MacOS/tv-time") == exe
        })
        .ok_or(Error::other("Not a bundled app"))?;
    let dir = tempfile::tempdir_in(app.parent().ok_or(Error::other("No parent"))?)?;
    let archive = dir.path().join("update.zip");
    fs::write(&archive, bytes)?;
    let new = dir.path().join("TV Time.app");
    if !Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(&archive)
        .arg(dir.path())
        .status()?
        .success()
        || !new.join("Contents/MacOS/tv-time").is_file()
        || !Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(&new)
            .status()?
            .success()
    {
        return Err(Error::other("Invalid bundle"));
    }
    // Atomically exchange the bundles on the same volume.
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let src = CString::new(new.as_os_str().as_bytes())?;
    let dst = CString::new(app.as_os_str().as_bytes())?;
    // SAFETY: both NUL-terminated paths remain valid through renamex_np.
    if unsafe { libc::renamex_np(src.as_ptr(), dst.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn replace(bytes: &[u8]) -> std::io::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join(if cfg!(windows) {
        "tv-time.exe"
    } else {
        "tv-time"
    });
    #[cfg(windows)]
    {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
        let mut binary = zip.by_name("tv-time.exe")?;
        std::io::copy(&mut binary, &mut std::fs::File::create(&file)?)?;
    }
    #[cfg(not(windows))]
    {
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
        for item in archive.entries()? {
            let mut entry = item?;
            if entry.header().entry_type().is_file()
                && entry.path()?.file_name().is_some_and(|n| n == "tv-time")
            {
                entry.unpack(&file)?;
                break;
            }
        }
    }
    self_replace::self_replace(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{method, path},
    };

    #[test]
    fn signature_binds_platform_release_and_contents() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let pair = Ed25519KeyPair::from_seed_unchecked(&[9; 32]).unwrap();
        let key = pair.public_key().as_ref();
        let sig =
            pair.sign(b"v1 mac ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(verify(key, "v1", "mac", b"abc", sig.as_ref()).is_ok());
        assert!(verify(key, "v2", "mac", b"abc", sig.as_ref()).is_err());
        assert!(verify(key, "v1", "win", b"abc", sig.as_ref()).is_err());
        assert!(verify(key, "v1", "mac", b"bad", sig.as_ref()).is_err());
    }

    #[tokio::test]
    async fn checks_public_stable_versions_and_distinguishes_no_release_from_current() {
        let server = MockServer::start().await;
        for (route, status, tag, expected) in [
            ("fresh", 200, "v99.0.1", Ok(Some("v99.0.1".to_owned()))),
            ("current", 200, env!("CARGO_PKG_VERSION"), Ok(None)),
            ("missing", 404, "", Err(UNPUBLISHED.to_owned())),
            ("draft", 200, "v99.0.0", Err(UNPUBLISHED.to_owned())),
            ("bad", 200, "v99.0.0-bad", Err(INVALID.to_owned())),
        ] {
            let response = json!({"tag_name":tag,"draft":route=="draft","prerelease":false});
            Mock::given(method("GET"))
                .and(path(format!("/{route}")))
                .respond_with(ResponseTemplate::new(status).set_body_json(response))
                .expect(1)
                .mount(&server)
                .await;
            assert_eq!(check(&format!("{}/{route}", server.uri())).await, expected);
        }
        assert!(version("v1.10.1") > version("1.2.3"));
    }
}
