use chrono::{DateTime, Utc};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::time::Duration;
use tv_time_core::{Episode, Library, Show};

#[derive(Clone, Debug, Deserialize, Serialize)]
struct ExternalIds {
    thetvdb: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Hit {
    externals: Option<ExternalIds>,
    image: Option<Poster>,
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(rename = "type", default)]
    category: Option<String>,
    premiered: Option<String>,
    language: Option<String>,
    status: Option<String>,
}

impl Hit {
    // Keep provider namespaces distinct. A TVDB mapping lets discovery
    // recognize a series already added through the other provider.
    pub(crate) fn from_trakt(show: &serde_json::Value) -> Option<Self> {
        let base = crate::migration::TRAKT_BASE;
        let tid = show["ids"]["trakt"]
            .as_u64()
            .filter(|n| (1..base).contains(n))?;
        let title = show["title"].as_str()?.trim();
        if title.is_empty() {
            return None;
        }
        let tvdb = show["ids"]["tvdb"]
            .as_u64()
            .filter(|n| (1..base).contains(n));
        let poster = show["images"]["poster"][0]
            .as_str()
            .map(|path| format!("https://{}", path.trim_start_matches("https://")))
            .filter(|s| trusted_image(s));
        Some(Self {
            externals: Some(ExternalIds { thetvdb: tvdb }),
            image: poster.map(|medium| Poster {
                medium: Some(medium),
            }),
            id: base + tid,
            name: title.to_owned(),
            category: None,
            genres: show["genres"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect(),
            premiered: show["year"].as_u64().map(|v| v.to_string()),
            language: show["language"].as_str().map(str::to_owned),
            status: show["status"].as_str().map(str::to_owned),
        })
    }

    pub(crate) fn has_genre(&self, genre: &str) -> bool {
        crate::discover::matches(&self.genres, genre)
            || self
                .category
                .as_ref()
                .is_some_and(|name| crate::discover::matches(std::slice::from_ref(name), genre))
    }

    pub fn tvdb(&self) -> Option<u64> {
        self.externals.as_ref()?.thetvdb.filter(|v| *v != 0)
    }

    pub fn saved_id(&self, library: &Library) -> Option<u64> {
        if library.show(self.id).is_some() {
            return Some(self.id);
        }
        let tvdb = self.tvdb()?;
        library.tvdb.iter().find_map(|(&id, &external)| {
            (external == tvdb && library.show(id).is_some()).then_some(id)
        })
    }

    pub fn description(&self) -> String {
        [
            self.premiered.as_deref().and_then(|s| s.get(..4)),
            self.language.as_deref(),
            self.status.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("  ·  ")
    }
}

#[derive(Deserialize)]
struct ResultItem {
    show: Hit,
}

#[derive(Deserialize)]
struct Listing {
    id: u64,
    name: String,
    season: u32,
    number: Option<u32>,
    airstamp: Option<DateTime<Utc>>,
    #[serde(rename = "type")]
    kind: String,
}

impl From<Listing> for Episode {
    fn from(e: Listing) -> Self {
        Self {
            id: e.id,
            title: e.name,
            season: e.season,
            number: e.number,
            airs: e.airstamp,
            special: e.kind.contains("special") || e.season == 0,
            marks: Default::default(),
        }
    }
}

pub fn client() -> Result<Client, String> {
    Client::builder()
        .user_agent(concat!("TVTime/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(18))
        .pool_max_idle_per_host(1)
        // Only the TVDB lookup endpoint needs redirects. In particular, a URL
        // from an imported backup must never redirect to another origin.
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() < 3
                && attempt
                    .previous()
                    .iter()
                    .chain(std::iter::once(attempt.url()))
                    .all(|u| {
                        u.scheme() == "https"
                            && u.host_str() == Some("api.tvmaze.com")
                            && u.port().is_none()
                    })
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|e| e.to_string())
}

pub(crate) async fn fetch<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, String> {
    let response = request
        .send()
        .await
        .map_err(|_| "Could not reach TVmaze. Check your connection and retry.")?;
    match response.status() {
        StatusCode::TOO_MANY_REQUESTS => Err("TVmaze is busy. Try again in a minute.".into()),
        status if status.is_success() => response
            .json()
            .await
            .map_err(|_| "Could not read the TVmaze response. Saved shows are unchanged.".into()),
        other => Err(format!("TVmaze returned {other}. Try again later.")),
    }
}

pub async fn search(client: Client, query: String) -> Result<Vec<Hit>, String> {
    let items: Vec<ResultItem> = fetch(
        client
            .get("https://api.tvmaze.com/search/shows")
            .query(&[("q", query)]),
    )
    .await?;
    Ok(items.into_iter().map(|item| item.show).collect())
}

pub async fn load(client: Client, id: u64, name: String) -> Result<Show, String> {
    load_at(&client, "https://api.tvmaze.com", id, name).await
}
pub async fn load_at(client: &Client, base: &str, id: u64, name: String) -> Result<Show, String> {
    let episodes: Vec<Listing> =
        fetch(client.get(format!("{base}/shows/{id}/episodes?specials=1"))).await?;
    Ok(Show {
        id,
        name,
        episodes: episodes.into_iter().map(Episode::from).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn undated_special_survives() {
        let e: Listing = serde_json::from_str(r#"{"id":4,"name":"Bonus","season":1,"type":"insignificant_special","number":null,"airstamp":null}"#).unwrap();
        let e = Episode::from(e);
        assert!(e.special && e.airs.is_none());
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Poster {
    medium: Option<String>,
}

impl Hit {
    pub fn poster(&self) -> Option<String> {
        self.image.as_ref()?.medium.clone()
    }
}

#[derive(Deserialize)]
struct Scheduled {
    show: Hit,
}

pub async fn catalog(client: Client, page: u32) -> Result<Vec<Hit>, String> {
    let response = client
        .get("https://api.tvmaze.com/shows")
        .query(&[("page", page)])
        .send()
        .await
        .map_err(|_| "Could not load the show catalog.")?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(vec![]);
    }
    response
        .error_for_status()
        .map_err(|_| "Show catalog unavailable. Try again later.")?
        .json()
        .await
        .map_err(|_| "Could not read the show catalog.".into())
}

pub async fn airing(client: Client, date: chrono::NaiveDate) -> Result<Vec<Hit>, String> {
    let items: Vec<Scheduled> = fetch(
        client
            .get("https://api.tvmaze.com/schedule")
            .query(&[("country", "US"), ("date", &date.to_string())]),
    )
    .await?;
    let mut seen = std::collections::HashSet::new();
    Ok(items
        .into_iter()
        .map(|i| i.show)
        .filter(|h| seen.insert(h.id))
        .collect())
}

#[derive(Deserialize)]
struct Art {
    #[serde(rename = "type")]
    kind: String,
    resolutions: Resolutions,
}
#[derive(Deserialize)]
struct Resolutions {
    original: Source,
    medium: Option<Source>,
}
#[derive(Deserialize)]
struct Source {
    url: String,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
}

// TVmaze also categorizes narrow title banners as backgrounds. Choose a
// landscape that can fill the calendar without magnifying a strip of text.
pub(crate) fn landscape(width: u32, height: u32) -> bool {
    height > 0 && (1.25..=2.4).contains(&(width as f32 / height as f32))
}

pub(crate) async fn art_sources(
    client: &Client,
    base: &str,
    id: u64,
) -> (Option<String>, Option<String>) {
    let Ok(images): Result<Vec<Art>, _> =
        fetch(client.get(format!("{base}/shows/{id}/images"))).await
    else {
        return (None, None);
    };
    let poster = images
        .iter()
        .find(|a| a.kind == "poster")
        .and_then(|a| a.resolutions.medium.as_ref());
    let background = images
        .iter()
        .filter(|a| a.kind == "background")
        .map(|a| &a.resolutions.original)
        .filter(|s| s.width.zip(s.height).is_none_or(|(w, h)| landscape(w, h)))
        .min_by_key(|s| s.width.unwrap_or_default().abs_diff(1920));
    (
        poster.map(|p| p.url.clone()),
        background.map(|p| p.url.clone()),
    )
}

#[cfg(test)]
pub async fn art(client: Client, id: u64) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let (poster, background) = art_sources(&client, "https://api.tvmaze.com", id).await;
    let get = |url: Option<String>| {
        let c = client.clone();
        async move { picture(c, url?).await }
    };
    (get(poster).await, get(background).await)
}

pub(crate) fn trusted_image(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    [
        "https://image.tmdb.org/t/p/",
        "https://static.tvmaze.com/uploads/images/",
        "https://media.trakt.tv/shows/",
        "https://walter-r2.trakt.tv/images/shows/",
    ]
    .iter()
    .any(|prefix| parsed.as_str().starts_with(prefix))
}

pub(crate) const IMAGE_LIMIT: usize = 10_000_000;

pub async fn picture(client: Client, url: String) -> Option<Vec<u8>> {
    if !trusted_image(&url) {
        return None;
    }
    fetch_picture(client, url).await
}
pub(crate) async fn movie_poster(client: Client, id: u64) -> Option<Vec<u8>> {
    fetch_picture(
        client,
        format!("https://images.metahub.space/poster/small/tt{id:07}/img"),
    )
    .await
}
async fn fetch_picture(client: Client, url: String) -> Option<Vec<u8>> {
    static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
    let _permit = LIMIT.acquire().await.ok()?;
    let mut response = client.get(url).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut bytes = vec![];
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > IMAGE_LIMIT {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    tokio::task::spawn_blocking(move || as_jpeg(bytes))
        .await
        .ok()?
}

// Validate pixel limits and decode before caching. Keep original JPEG bytes
// intact. Other supported providers are normalized to color JPEG.
fn as_jpeg(bytes: Vec<u8>) -> Option<Vec<u8>> {
    let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?;
    let format = reader.format()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if w.max(h) > 8192 || w.min(h) == 0 || u64::from(w) * u64::from(h) > 16_000_000 {
        return None;
    }
    let image = image::load_from_memory_with_format(&bytes, format).ok()?;
    if format == image::ImageFormat::Jpeg {
        return Some(bytes);
    }
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
        .encode_image(&image.into_rgb8())
        .ok()?;
    Some(jpeg)
}

#[cfg(test)]
mod image_tests {
    use super::*;
    #[test]
    fn normalized_cache_rejects_invalid_images_and_encodes_jpeg() {
        assert!(as_jpeg(vec![1, 2, 3]).is_none());
        let mut png = std::io::Cursor::new(vec![]);
        image::DynamicImage::new_rgba8(12, 12)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let bytes = as_jpeg(png.into_inner()).unwrap();
        assert_eq!(
            image::guess_format(&bytes).unwrap(),
            image::ImageFormat::Jpeg
        );
    }
    #[test]
    fn original_jpeg_bytes_and_provider_colors_are_preserved() {
        use image::{ImageFormat, Rgb, RgbImage};
        let img = RgbImage::from_fn(32, 16, |x, _| {
            if x < 16 {
                Rgb([255, 220, 0])
            } else {
                Rgb([5, 0, 215])
            }
        });
        for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
            let mut source = std::io::Cursor::new(Vec::new());
            img.write_to(&mut source, format).unwrap();
            let encoded = as_jpeg(source.get_ref().clone()).unwrap();
            if format == ImageFormat::Jpeg {
                assert_eq!(&encoded, source.get_ref());
            }
            let decoded = image::load_from_memory_with_format(&encoded, ImageFormat::Jpeg)
                .unwrap()
                .to_rgb8();
            assert_eq!(decoded.dimensions(), (32, 16));
            assert!(decoded[(31, 0)][2] > 175 && decoded[(31, 0)][0] < 30);
            assert!(decoded[(0, 0)][0] > decoded[(31, 0)][0] + 100);
        }
    }
    #[test]
    fn untrusted_artwork_links_are_rejected() {
        assert!(trusted_image(
            "https://static.tvmaze.com/uploads/images/a.jpg"
        ));
        for bad in [
            "file:///etc/passwd",
            "https://static.tvmaze.com/uploads/images/../../foo",
            "https://media.trakt.tv@other.test/shows/b",
            "http://static.tvmaze.com/uploads/images/c",
            "https://static.tvmaze.com.evil.test/uploads/images/d",
        ] {
            assert!(!trusted_image(bad));
        }
    }
    #[test]
    fn discover_reuses_imported_identity() {
        let hit: Hit =
            serde_json::from_str(r#"{"id":300,"name":"Tides","externals":{"thetvdb":200}}"#)
                .unwrap();
        let mut library = Library::default();
        let saved = crate::migration::TRAKT_BASE + 100;
        library.merge(Show {
            id: saved,
            name: "Tides".into(),
            episodes: vec![],
        });
        assert_eq!(hit.saved_id(&library), None);
        library.tvdb.insert(saved, 200);
        assert_eq!(hit.saved_id(&library), Some(saved));
    }
}
