//! One capability URL, bound only to IPv4 loopback, for a single selected file.
//! Reads and hashes a complete piece before exposing any bytes from it.
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    fmt, io,
    ops::Range,
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::{JoinHandle, JoinSet},
    time::{sleep, timeout},
};
use tv_time_engine::{Job, storage};

const IO_TIMEOUT: Duration = Duration::from_secs(10);
// A peer that stops sending blocks can take 30s to time out before
// another peer picks up the piece. Allow time for that retry.
const PIECE_WAIT: Duration = Duration::from_secs(90);
const MAX_CLIENTS: usize = 4;

#[derive(Clone)]
pub struct Server {
    pub id: i64,
    pub url: String,
    _listener: Arc<Listener>,
    finished: Arc<OnceLock<bool>>,
}

impl fmt::Debug for Server {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Server")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

struct Listener(JoinHandle<()>);
impl Drop for Listener {
    fn drop(&mut self) {
        // Dropping the listener future drops its JoinSet and stops active reads.
        self.0.abort();
    }
}

struct Video {
    job: Job,
    index: usize,
    mime: &'static str,
    host: String,
    path: String,
    wait: Duration,
}

fn media_type(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "webm" => "video/webm",
        "mpg" | "mpeg" => "video/mpeg",
        "ts" | "m2ts" => "video/mp2t",
        "ogv" => "video/ogg",
        _ => return None,
    })
}

// This endpoint is generated internally. Never pass arbitrary URLs, tracker
// parameters, filenames, or program names to the player's argument parser.
fn playback_url(url: &str) -> bool {
    let Some(value) = url.strip_prefix("http://127.0.0.1:") else {
        return false;
    };
    let Some((port, path)) = value.split_once('/') else {
        return false;
    };
    let Some((token, ext)) = path.split_once("/video.") else {
        return false;
    };
    port.bytes().all(|c| c.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|p| p != 0)
        && token.len() == 48
        && token.bytes().all(|c| c.is_ascii_hexdigit())
        && media_type(ext).is_some()
}

#[cfg(target_os = "macos")]
const PLAYERS: &[&str] = &[
    "/Applications/VLC.app/Contents/MacOS/VLC",
    "/Applications/IINA.app/Contents/MacOS/iina-cli",
    "/Applications/mpv.app/Contents/MacOS/mpv",
    "/opt/homebrew/bin/mpv",
    "/opt/homebrew/bin/ffplay",
    "/usr/local/bin/mpv",
    "/usr/local/bin/ffplay",
];
#[cfg(target_os = "windows")]
const PLAYERS: &[&str] = &[
    r"C:\Program Files\VideoLAN\VLC\vlc.exe",
    r"C:\Program Files (x86)\VideoLAN\VLC\vlc.exe",
    r"C:\Program Files\mpv\mpv.exe",
    r"C:\Program Files (x86)\mpv\mpv.exe",
];
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const PLAYERS: &[&str] = &[
    "/usr/bin/vlc",
    "/usr/local/bin/vlc",
    "/snap/bin/vlc",
    "/usr/bin/mpv",
    "/usr/bin/ffplay",
    "/usr/local/bin/mpv",
    "/usr/local/bin/ffplay",
];

fn player_command(program: &Path, url: &str) -> Command {
    let mut command = Command::new(program);
    if program.ends_with("ffplay") {
        // Limit the initial Retina presentation surface. The player still
        // receives the original video and can resize or go full screen.
        #[cfg(target_os = "macos")]
        command.args(["-x", "960", "-y", "540"]);
        command.args([
            "-autoexit",
            "-window_title",
            "TV Time",
            "-protocol_whitelist",
            "http,tcp",
        ]);
    }
    if program.ends_with("iina-cli") {
        command.arg("--no-stdin");
    }
    command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

impl Server {
    pub fn launch(self) -> Result<Self, String> {
        launch(&self.url, self.finished.clone())?;
        Ok(self)
    }
    pub fn player_result(&self) -> Option<bool> {
        self.finished.get().copied()
    }
}

fn launch(url: &str, finished: Arc<OnceLock<bool>>) -> Result<(), String> {
    if !playback_url(url) {
        return Err("Invalid playback address.".into());
    }
    for name in PLAYERS {
        let path = Path::new(name);
        if path.is_file()
            && let Ok(mut child) = player_command(path, url).spawn()
        {
            // Some launchers hand off to an existing process and exit
            // immediately. Only track players that own their own session.
            let owned =
                path.ends_with("ffplay") || path.ends_with("mpv") || path.ends_with("mpv.exe");
            let session = Arc::downgrade(&finished);
            std::thread::spawn(move || {
                if !owned {
                    let _ = child.wait();
                    return;
                }
                loop {
                    match child.try_wait() {
                        Ok(None) if session.strong_count() != 0 => {
                            std::thread::sleep(Duration::from_millis(200));
                        }
                        Ok(None) => {
                            // Stop only the process spawned for this stream.
                            let _ = child.kill();
                            let _ = child.wait();
                            break;
                        }
                        status => {
                            if let Some(finished) = session.upgrade() {
                                let _ = finished
                                    .set(status.is_ok_and(|s| s.is_some_and(|s| s.success())));
                            }
                            break;
                        }
                    }
                }
            });
            return Ok(());
        }
    }
    open::that_detached(url).map_err(|_| "Could not launch a player or web browser.".into())
}

/// Start the player only when the first bytes of the selected video have
/// actually passed the engine's integrity check. A different file in a pack
/// may account for all the progress visible in the queue.
pub async fn buffered(job: Job, index: usize) -> Result<Server, String> {
    start(job, index, PIECE_WAIT, true).await
}

#[cfg(test)]
async fn serve(job: Job, index: usize) -> Result<Server, String> {
    start(job, index, PIECE_WAIT, false).await
}

async fn start(job: Job, index: usize, wait: Duration, buffer: bool) -> Result<Server, String> {
    let file = job.meta.files.get(index).ok_or("Video is unavailable.")?;
    if (!job.selected.is_empty() && !job.selected.contains(&index))
        || job.meta.piece_length == 0
        || file.length == 0
        || file.offset.checked_add(file.length).is_none()
    {
        return Err("Choose a video included in this download.".into());
    }
    let ext = file
        .path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mime = media_type(&ext).ok_or("Unsupported video format.")?;
    let mut token = [0; 24];
    SystemRandom::new()
        .fill(&mut token)
        .map_err(|_| "Could not secure playback.")?;
    let path = format!("/{}/video.{ext}", data_encoding::HEXLOWER.encode(&token));
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|_| "Could not start playback.")?;
    let host = listener
        .local_addr()
        .map_err(|_| "Could not locate the player.")?
        .to_string();
    let url = format!("http://{host}{path}");
    let id = job.id;
    let video = Arc::new(Video {
        job,
        index,
        mime,
        host,
        path,
        wait,
    });
    if buffer {
        let first = video.job.meta.files[index].offset / u64::from(video.job.meta.piece_length);
        let first = u32::try_from(first).map_err(|_| "Invalid first video piece.")?;
        verified(&video, first).await.map_err(|_| {
            "The first video piece is still unavailable. Try Stream again as the download progresses."
        })?;
    }
    let task = tokio::spawn(async move {
        let mut clients = JoinSet::new();
        loop {
            tokio::select! {
                _ = clients.join_next(), if !clients.is_empty() => {}
                next = listener.accept(), if clients.len() < MAX_CLIENTS => {
                    let Ok((socket, addr)) = next else {break};
                    if addr.ip().is_loopback() {
                        clients.spawn(respond(socket, video.clone()));
                    }
                }
            }
        }
    });
    Ok(Server {
        id,
        url,
        _listener: Arc::new(Listener(task)),
        finished: Default::default(),
    })
}

// HTTP byte ranges are inclusive. Work in file-relative half-open intervals.
fn byte_range(value: &str, len: u64) -> Option<Range<u64>> {
    let (unit, spec) = value.split_once('=')?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (start, end) = spec.split_once('-')?;
    if !start.bytes().chain(end.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let range = if start.is_empty() {
        len.saturating_sub(end.parse().ok()?)..len
    } else {
        let start = start.parse::<u64>().ok()?;
        let end = if end.is_empty() {
            len
        } else {
            end.parse::<u64>().ok()?.saturating_add(1).min(len)
        };
        start..end
    };
    (!range.is_empty()).then_some(range)
}

struct Request {
    head: bool,
    range: Option<Range<u64>>,
}

fn parse(header: &str, video: &Video) -> Result<Request, &'static str> {
    let mut lines = header.split("\r\n");
    let mut line = lines.next().unwrap_or_default().split_whitespace();
    let head = match line.next() {
        Some("GET") => false,
        Some("HEAD") => true,
        _ => return Err("405 Method Not Allowed"),
    };
    if line.next() != Some(video.path.as_str()) {
        return Err("404 Not Found");
    }
    if !matches!(line.next(), Some("HTTP/1.1" | "HTTP/1.0")) || line.next().is_some() {
        return Err("400 Bad Request");
    }
    let mut host = None;
    let mut range = None;
    for line in lines {
        if line.is_empty() {
            break;
        }
        let (key, value) = line.split_once(':').ok_or("400 Bad Request")?;
        let value = value.trim();
        match key.to_ascii_lowercase().as_str() {
            "host" if host.is_none() => host = Some(value),
            "range" if range.is_none() => range = Some(value),
            "origin" if value != format!("http://{}", video.host) => return Err("403 Forbidden"),
            "host" | "range" | "transfer-encoding" => return Err("400 Bad Request"),
            "content-length" if value != "0" => return Err("400 Bad Request"),
            _ => {}
        }
    }
    if host != Some(video.host.as_str()) {
        return Err("403 Forbidden");
    }
    let len = video.job.meta.files[video.index].length;
    let range = range
        .map(|r| byte_range(r, len).ok_or("416 Range Not Satisfiable"))
        .transpose()?;
    Ok(Request { head, range })
}

async fn write(socket: &mut TcpStream, bytes: &[u8]) -> io::Result<()> {
    timeout(IO_TIMEOUT, socket.write_all(bytes)).await?
}

async fn fail(socket: &mut TcpStream, status: &str, len: u64) -> io::Result<()> {
    let extra = match status {
        "416 Range Not Satisfiable" => format!("Content-Range: bytes */{len}\r\n"),
        "405 Method Not Allowed" => "Allow: GET, HEAD\r\n".to_owned(),
        "503 Service Unavailable" => "Retry-After: 2\r\n".to_owned(),
        _ => String::new(),
    };
    write(socket,format!("HTTP/1.1 {status}\r\n{extra}Cache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await
}

async fn verified(video: &Arc<Video>, piece: u32) -> io::Result<Vec<u8>> {
    timeout(video.wait, async {
        loop {
            let video = video.clone();
            let result = tokio::task::spawn_blocking(move || {
                let job = &video.job;
                storage::read_selected_piece(&job.root, &job.meta, piece, &job.selected)
            })
            .await?;
            if let Ok(data) = result {
                return Ok(data);
            }
            // Writers may be halfway through a piece. Always validate a fresh
            // snapshot rather than relying on progress or file length.
            sleep(Duration::from_millis(250)).await;
        }
    })
    .await?
}

async fn respond(mut socket: TcpStream, video: Arc<Video>) -> io::Result<()> {
    let file = &video.job.meta.files[video.index];
    let len = file.length;
    let mut buffer = [0; 8192];
    let mut used = 0;
    let header = timeout(IO_TIMEOUT, async {
        while used < buffer.len() {
            let n = socket.read(&mut buffer[used..]).await?;
            if n == 0 {
                break;
            }
            let begin = used.saturating_sub(3);
            used += n;
            if let Some(i) = buffer[begin..used]
                .windows(4)
                .position(|w| w == b"\r\n\r\n")
            {
                return Ok::<_, io::Error>(Some(begin + i));
            }
        }
        Ok(None)
    })
    .await??;
    let Some(n) = header else {
        return fail(&mut socket, "400 Bad Request", len).await;
    };
    let request = match parse(
        std::str::from_utf8(&buffer[..n]).unwrap_or_default(),
        &video,
    ) {
        Ok(req) => req,
        Err(status) => return fail(&mut socket, status, len).await,
    };
    let (status, content_range, range) = match request.range {
        Some(r) => (
            "206 Partial Content",
            format!("Content-Range: bytes {}-{}/{len}\r\n", r.start, r.end - 1),
            r,
        ),
        None => ("200 OK", String::new(), 0..len),
    };
    let mut headers = Some(format!(
        "HTTP/1.1 {status}\r\n{content_range}Content-Type: {}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        video.mime,
        range.end - range.start
    ));
    if request.head {
        return write(&mut socket, headers.unwrap().as_bytes()).await;
    }
    let size = u64::from(video.job.meta.piece_length);
    let mut cursor = file.offset + range.start;
    let end = file.offset + range.end;
    while cursor < end {
        let piece = u32::try_from(cursor / size).map_err(io::Error::other)?;
        let data = match verified(&video, piece).await {
            Ok(data) => data,
            Err(_) if headers.is_some() => {
                return fail(&mut socket, "503 Service Unavailable", len).await;
            }
            Err(e) => return Err(e), // Interrupted body. A player may resume with Range.
        };
        let offset = (cursor % size) as usize;
        let count = (end - cursor).min(size - offset as u64) as usize;
        let slice = data
            .get(offset..offset + count)
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        if let Some(header) = headers.take() {
            write(&mut socket, header.as_bytes()).await?
        }
        // Paused players and full decoder buffers can legitimately stop
        // reading for minutes. The header deadline would truncate a valid
        // response mid-piece. Client slots are bounded and dropping the
        // listener cancels even a blocked write.
        socket.write_all(slice).await?;
        cursor += count as u64;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::{Client, StatusCode};
    use sha1::{Digest, Sha1};
    use tv_time_engine::{State, meta};

    // The selected video starts and ends halfway into shared pieces.
    const DATA: &[u8] = b"XXabcdefghYY";
    fn fixture() -> (tempfile::TempDir, Job, Client) {
        let dir = tempfile::tempdir().unwrap();
        let mut raw=b"d4:infod5:filesld6:lengthi2e4:pathl1:aeed6:lengthi8e4:pathl8:clip.mp4eed6:lengthi2e4:pathl1:zeee4:name4:pack12:piece lengthi4e6:pieces60:".to_vec();
        for block in DATA.chunks(4) {
            raw.extend(Sha1::digest(block))
        }
        raw.extend(b"ee");
        let job = Job {
            id: 19,
            title: "Clip".into(),
            root: dir.path().to_owned(),
            meta: meta::parse(&raw).unwrap(),
            selected: vec![1],
            priority: 0,
            done: 0,
            total: 8,
            state: State::Downloading,
            tag: String::new(),
            peers: vec![],
        };
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        (dir, job, client)
    }

    fn write_piece(job: &Job, index: usize) {
        storage::write_piece(
            &job.root,
            &job.meta,
            index as u32,
            &DATA[4 * index..4 * index + 4],
            &job.selected,
        )
        .unwrap();
    }

    #[tokio::test]
    async fn streams_only_the_selected_file_and_serves_single_ranges() {
        let (_dir, job, http) = fixture();
        for i in 0..3 {
            write_piece(&job, i)
        }
        let server = serve(job, 1).await.unwrap();
        let head = http.head(&server.url).send().await.unwrap();
        assert_eq!(head.status(), StatusCode::OK);
        assert_eq!(head.headers()["accept-ranges"], "bytes");
        assert_eq!(head.headers()["content-length"], "8");
        assert_eq!(head.headers()["content-type"], "video/mp4");
        assert_eq!(
            http.get(&server.url)
                .send()
                .await
                .unwrap()
                .bytes()
                .await
                .unwrap()
                .as_ref(),
            b"abcdefgh"
        );
        for (range, content, expected) in [
            ("bytes=0-1", "bytes 0-1/8", "ab"),
            ("bytes=1-6", "bytes 1-6/8", "bcdefg"),
            ("bytes=-2", "bytes 6-7/8", "gh"),
            ("bytes=4-", "bytes 4-7/8", "efgh"),
            ("bytes=7-99", "bytes 7-7/8", "h"),
        ] {
            let response = http
                .get(&server.url)
                .header("Range", range)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
            assert_eq!(response.headers()["content-range"], content);
            assert_eq!(
                response.bytes().await.unwrap().as_ref(),
                expected.as_bytes()
            );
        }
        for invalid in [
            "bytes=0-1,3-4",
            "bytes=8-",
            "bytes=-0",
            "bytes=7-2",
            "bytes=-",
            "bytes=1--8",
            "other=0-",
        ] {
            let response = http
                .get(&server.url)
                .header("range", invalid)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
            assert_eq!(response.headers()["content-range"], "bytes */8");
        }
    }

    #[tokio::test]
    async fn sends_an_available_prefix_then_waits_for_verified_pieces() {
        let (_dir, job, http) = fixture();
        write_piece(&job, 0);
        let server = serve(job.clone(), 1).await.unwrap();
        let mut response = http.get(&server.url).send().await.unwrap();
        assert_eq!(response.chunk().await.unwrap().unwrap().as_ref(), b"ab");
        write_piece(&job, 2);
        assert!(
            timeout(Duration::from_millis(50), response.chunk())
                .await
                .is_err()
        );
        write_piece(&job, 1);
        assert_eq!(response.bytes().await.unwrap().as_ref(), b"cdefgh");
    }

    #[tokio::test]
    async fn missing_or_corrupt_pieces_are_never_exposed() {
        let (_dir, job, http) = fixture();
        write_piece(&job, 0);
        let server = start(job.clone(), 1, Duration::from_millis(90), false)
            .await
            .unwrap();
        std::fs::write(job.root.join("pack/clip.mp4"), b"bad").unwrap();
        for range in ["bytes=0-1", "bytes=-1"] {
            let response = http
                .get(&server.url)
                .header("Range", range)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert!(response.bytes().await.unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn scoped_url_is_revoked_on_last_drop() {
        let (_dir, job, http) = fixture();
        assert!(serve(job.clone(), 0).await.is_err());
        assert!(serve(job.clone(), 3).await.is_err());
        let server = serve(job, 1).await.unwrap();
        assert!(!format!("{server:?}").contains("http:"));
        let url = server.url.clone();
        let wrong = format!("{}/invalid", url);
        assert_eq!(
            http.head(wrong).send().await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            http.post(&url).send().await.unwrap().status(),
            StatusCode::METHOD_NOT_ALLOWED
        );
        for key in ["Host", "Origin"] {
            assert_eq!(
                http.head(&url)
                    .header(key, "untrusted.invalid")
                    .send()
                    .await
                    .unwrap()
                    .status(),
                StatusCode::FORBIDDEN
            );
        }
        let retained = server.clone();
        drop(server);
        assert!(http.head(&url).send().await.unwrap().status().is_success());
        drop(retained);
        timeout(Duration::from_secs(2), async {
            while http.head(&url).send().await.is_ok() {
                tokio::task::yield_now().await
            }
        })
        .await
        .unwrap();
    }
    #[tokio::test]
    async fn launches_only_generated_urls_as_a_literal_argument() {
        let (_dir, job, _http) = fixture();
        let server = serve(job, 1).await.unwrap();
        assert!(playback_url(&server.url));
        for bad in [
            server.url.replace("127.0.0.1", "example.com"),
            server.url.replace("video.mp4", "video.mp4?arg=1"),
            server.url.replace("video.mp4", "../video.mp4"),
            server.url.replace("video.mp4", "video.bat"),
            "--config".into(),
        ] {
            assert!(launch(&bad, Default::default()).is_err())
        }
        for name in PLAYERS {
            let player = Path::new(name);
            assert!(player.is_absolute());
            let cmd = player_command(player, &server.url);
            assert_eq!(cmd.get_program(), player);
            assert_eq!(cmd.get_args().last().unwrap(), server.url.as_str());
        }
    }
}
