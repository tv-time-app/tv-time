//! On-demand cover art. A library import never downloads every image.
use crate::{migration::TRAKT_BASE, provider};
use reqwest::Client;
use std::{
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{sync::Mutex, time::Instant};

const TVMAZE: &str = "https://api.tvmaze.com";

// Reserve some TVmaze capacity for interactive searches and episode updates.
// TVDB lookup includes a redirect, so it costs two API calls.
async fn pace(calls: u64, backdrop: bool) {
    // Let a newly opened detail pane get through ahead of a whole gallery.
    // Both queues still observe the same per-client request budget.
    static GALLERY: Mutex<()> = Mutex::const_new(());
    let _slot = if backdrop {
        None
    } else {
        Some(GALLERY.lock().await)
    };
    static NEXT: Mutex<Option<Instant>> = Mutex::const_new(None);
    let mut next = NEXT.lock().await;
    if let Some(at) = *next {
        tokio::time::sleep_until(at).await;
    }
    *next = Some(Instant::now() + Duration::from_millis(650 * calls));
}

async fn resolve(
    client: &Client,
    base: &str,
    id: u64,
    tvdb: Option<u64>,
    backdrop: bool,
) -> Option<(Option<String>, Option<String>)> {
    let (maze_id, poster) = if id >= TRAKT_BASE {
        let tvdb = tvdb.filter(|&v| v > 0 && v < TRAKT_BASE)?;
        pace(2, backdrop).await;
        let item: provider::Hit = provider::fetch(
            client
                .get(format!("{base}/lookup/shows"))
                .query(&[("thetvdb", tvdb)]),
        )
        .await
        .ok()?;
        if item.tvdb() != Some(tvdb) {
            return None;
        }
        (item.id, item.poster())
    } else {
        (id, None)
    };
    if !backdrop && poster.is_some() {
        return Some((poster, None));
    }
    pace(1, backdrop).await;
    let (fallback, background) = provider::art_sources(client, base, maze_id).await;
    Some((poster.or(fallback), background))
}

async fn tmdb_scene(client: &Client, base: &str, tvdb: u64, token: &str) -> Option<String> {
    let data: serde_json::Value = client
        .get(format!("{base}/find/{tvdb}"))
        .query(&[("external_source", "tvdb_id")])
        .bearer_auth(token)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    let path = data["tv_results"][0]["backdrop_path"]
        .as_str()?
        .strip_prefix('/')?;
    if !path.ends_with(".jpg")
        || !path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return None;
    }
    Some(format!("https://image.tmdb.org/t/p/w1280/{path}"))
}

pub(crate) fn scene_ready(path: &Path) -> bool {
    image::image_dimensions(path).is_ok_and(|(w, h)| provider::landscape(w, h))
}

fn write_image(path: &Path, bytes: Vec<u8>, scene: bool) -> std::io::Result<()> {
    let mut tmp = tempfile::Builder::new()
        .suffix(".jpg")
        .tempfile_in(path.parent().unwrap())?;
    tmp.write_all(&bytes)?;
    if scene {
        if !scene_ready(tmp.path()) {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        // Replace a legacy banner only after the new landscape is complete.
        tmp.persist(path)?;
    } else {
        tmp.persist_noclobber(path)?;
    }
    Ok(())
}

async fn cache(client: &Client, path: &Path, url: Option<String>, scene: bool) -> bool {
    let Some(url) = url else { return false };
    let ready = if scene {
        scene_ready(path)
    } else {
        path.is_file()
    };
    if ready {
        return false;
    }
    let Some(bytes) = provider::picture(client.clone(), url).await else {
        return false;
    };
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || write_image(&path, bytes, scene).is_ok())
        .await
        .unwrap_or(false)
}

/// Returns true if the view can display new artwork. A missing TVDB mapping,
/// an offline catalog or missing art should leave existing files untouched.
pub async fn load(
    client: Client,
    dir: PathBuf,
    id: u64,
    tvdb: Option<u64>,
    sources: Option<(String, String)>,
    backdrop: bool,
) -> bool {
    let poster = dir.join(format!("poster-{id}.jpg"));
    let background = dir.join(format!("backdrop-{id}.jpg"));
    let complete = || {
        if backdrop {
            scene_ready(&background)
        } else {
            poster.is_file()
        }
    };
    if complete() {
        return false;
    }

    // Coalesce repeated requests from navigation, filters and the detail pane.
    static LANES: [Mutex<()>; 256] = [const { Mutex::const_new(()) }; 256];
    let _guard = LANES[id as usize % LANES.len()].lock().await;
    if complete() {
        return false;
    }
    let mut changed = false;
    if backdrop
        && let Some(external) = tvdb.filter(|v| (1..TRAKT_BASE).contains(v))
        && let Ok(token) = std::env::var("TV_TIME_TMDB_READ_TOKEN")
        && !token.trim().is_empty()
    {
        let url = tmdb_scene(
            &client,
            "https://api.themoviedb.org/3",
            external,
            token.trim(),
        )
        .await;
        changed |= cache(&client, &background, url, true).await;
    }
    if let Some((cover, scene)) = sources {
        if backdrop {
            changed |= cache(&client, &background, Some(scene), true).await;
        }
        if !backdrop || !complete() {
            changed |= cache(&client, &poster, Some(cover), false).await;
        }
    }
    if !complete()
        && let Some((cover, scene)) = resolve(&client, TVMAZE, id, tvdb, backdrop).await
    {
        if backdrop {
            changed |= cache(&client, &background, scene, true).await;
        }
        changed |= cache(&client, &poster, cover, false).await;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{path, query_param},
    };

    #[tokio::test]
    async fn tmdb_uses_tv_series_backdrop_by_external_id() {
        let server = MockServer::start().await;
        Mock::given(path("/find/42"))
            .and(query_param("external_source", "tvdb_id"))
            .and(wiremock::matchers::header(
                "authorization",
                "Bearer fixture",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "tv_results":[{"backdrop_path":"/wide.jpg"}],
                "movie_results":[{"backdrop_path":"/other.jpg"}]
            })))
            .mount(&server)
            .await;
        assert_eq!(
            tmdb_scene(&Client::new(), &server.uri(), 42, "fixture")
                .await
                .as_deref(),
            Some("https://image.tmdb.org/t/p/w1280/wide.jpg")
        );
    }
    #[tokio::test]
    async fn tvdb_match_reuses_primary_poster_and_lazily_resolves_backdrop() {
        let server = MockServer::start().await;
        let client = provider::client().unwrap();
        let base = server.uri();
        Mock::given(path("/lookup/shows"))
            .and(query_param("thetvdb", "200"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id":300, "name":"Tides", "externals":{"thetvdb":200},
                "image":{"medium":"poster"}
            })))
            .expect(2)
            .mount(&server)
            .await;
        Mock::given(path("/shows/300/images"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
                "type":"background", "resolutions":{"original":{"url":"banner","width":828,"height":315}}
            },{
                "type":"background", "resolutions":{"original":{"url":"backdrop","width":1920,"height":1080}}
            }])))
            .expect(1)
            .mount(&server)
            .await;
        assert_eq!(
            resolve(&client, &base, TRAKT_BASE + 100, Some(200), false).await,
            Some((Some("poster".into()), None))
        );
        assert_eq!(
            resolve(&client, &base, TRAKT_BASE + 100, Some(200), true).await,
            Some((Some("poster".into()), Some("backdrop".into())))
        );
        assert_eq!(
            resolve(&client, &base, TRAKT_BASE + 100, None, true).await,
            None
        );
    }

    #[test]
    fn only_a_valid_landscape_replaces_a_cached_banner() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backdrop-7.jpg");
        let jpeg = |w, h| {
            let mut data = std::io::Cursor::new(Vec::new());
            image::RgbImage::new(w, h)
                .write_to(&mut data, image::ImageFormat::Jpeg)
                .unwrap();
            data.into_inner()
        };
        let banner = jpeg(83, 31);
        std::fs::write(&path, &banner).unwrap();
        assert!(!scene_ready(&path));
        assert!(write_image(&path, jpeg(40, 60), true).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), banner);
        let wide = jpeg(160, 90);
        write_image(&path, wide.clone(), true).unwrap();
        assert!(scene_ready(&path));
        assert_eq!(std::fs::read(&path).unwrap(), wide);
    }

    #[tokio::test]
    async fn cache_is_atomic_and_reused() {
        let dir = tempfile::tempdir().unwrap();
        let poster = dir.path().join("poster-100.jpg");
        write_image(&poster, vec![1, 2, 3], false).unwrap();
        assert!(write_image(&poster, vec![4], false).is_err());
        assert!(
            !load(
                provider::client().unwrap(),
                dir.path().to_owned(),
                100,
                None,
                None,
                false
            )
            .await
        );
        assert_eq!(std::fs::read(&poster).unwrap(), vec![1, 2, 3]);
    }

    #[tokio::test]
    async fn original_art_is_reused_byte_for_byte_offline() {
        let dir = tempfile::tempdir().unwrap();
        let id = TRAKT_BASE + 47;
        let mut source = std::io::Cursor::new(vec![]);
        image::RgbImage::from_pixel(12, 12, image::Rgb([205, 15, 42]))
            .write_to(&mut source, image::ImageFormat::Jpeg)
            .unwrap();
        for kind in ["poster", "backdrop"] {
            std::fs::write(
                dir.path().join(format!("{kind}-{id}.jpg")),
                source.get_ref(),
            )
            .unwrap();
        }
        // No TVDB mapping or sources, so neither pass can consult the network.
        let request = |backdrop| {
            load(
                provider::client().unwrap(),
                dir.path().to_owned(),
                id,
                None,
                None,
                backdrop,
            )
        };
        assert!(!request(false).await);
        assert!(!request(true).await);
        for kind in ["poster", "backdrop"] {
            let old = dir.path().join(format!("{kind}-{id}.jpg"));
            assert_eq!(&std::fs::read(old).unwrap(), source.get_ref());
        }
    }

    #[tokio::test]
    #[ignore = "Live TVmaze catalog artwork test, synthetic IDs and temporary cache."]
    async fn live_artwork_from_tvdb() {
        let dir = tempfile::tempdir().unwrap();
        let id = TRAKT_BASE + 1039;
        let request = || {
            load(
                provider::client().unwrap(),
                dir.path().to_owned(),
                id,
                Some(79257),
                None,
                true,
            )
        };
        assert!(request().await);
        for kind in ["poster", "backdrop"] {
            let path = dir.path().join(format!("{kind}-{id}.jpg"));
            assert!(image::open(path).is_ok());
        }
        assert!(!request().await);
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Scene {
    pub summary: String,
    pub url: Option<String>,
    pub image: Option<iced::widget::image::Handle>,
}

pub(crate) async fn episode_scene(
    client: Client,
    id: u64,
    tvdb: Option<u64>,
    season: u32,
    number: Option<u32>,
    art: bool,
) -> Option<Scene> {
    let number = number?;
    let maze = if id < TRAKT_BASE {
        id
    } else {
        let tvdb = tvdb.filter(|v| (1..TRAKT_BASE).contains(v))?;
        pace(2, true).await;
        let hit: provider::Hit = provider::fetch(
            client
                .get(format!("{TVMAZE}/lookup/shows"))
                .query(&[("thetvdb", tvdb)]),
        )
        .await
        .ok()?;
        if hit.tvdb() != Some(tvdb) {
            return None;
        }
        hit.id
    };
    pace(1, true).await;
    let data: serde_json::Value = provider::fetch(
        client
            .get(format!("{TVMAZE}/shows/{maze}/episodebynumber"))
            .query(&[("season", season), ("number", number)]),
    )
    .await
    .ok()?;
    let url = data["url"]
        .as_str()
        .filter(|s| s.starts_with("https://www.tvmaze.com/episodes/"))
        .map(String::from);
    let summary = data["summary"]
        .as_str()
        .map(|s| {
            scraper::Html::parse_fragment(s)
                .root_element()
                .text()
                .collect::<String>()
        })
        .unwrap_or_default();
    let mut image = None;
    if art && let Some(src) = data["image"]["original"].as_str() {
        image = provider::picture(client, src.to_owned())
            .await
            .map(iced::widget::image::Handle::from_bytes);
    }
    Some(Scene {
        url,
        summary,
        image,
    })
}
