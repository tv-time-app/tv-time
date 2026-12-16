use chrono::{DateTime, Utc};
use airlume_core::{Episode, Show};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde::{Deserialize, de::DeserializeOwned};
use std::time::Duration;

#[derive(Clone, Debug, Deserialize)]
pub struct Hit {
    image: Option<Poster>,
    pub id: u64,
    pub name: String,
    premiered: Option<String>,
    language: Option<String>,
    status: Option<String>,
}

impl Hit {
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
        .user_agent(concat!("Airlume/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(18))
        .pool_max_idle_per_host(1)
        .build()
        .map_err(|e| e.to_string())
}

async fn fetch<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, String> {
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
    let episodes: Vec<Listing> = fetch(client.get(format!(
        "https://api.tvmaze.com/shows/{id}/episodes?specials=1"
    )))
    .await?;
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

#[derive(Clone, Debug, Deserialize)]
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

pub async fn airing(client: Client) -> Result<Vec<Hit>, String> {
    let items: Vec<Scheduled> = fetch(
        client
            .get("https://api.tvmaze.com/schedule")
            .query(&[("country", "US")]),
    )
    .await?;
    let mut seen = std::collections::HashSet::new();
    Ok(items
        .into_iter()
        .map(|i| i.show)
        .filter(|h| h.poster().is_some() && seen.insert(h.id))
        .take(24)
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
}

pub async fn art(client: Client, id: u64) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let Ok(images): Result<Vec<Art>, _> =
        fetch(client.get(format!("https://api.tvmaze.com/shows/{id}/images"))).await
    else {
        return (None, None);
    };
    let poster = images
        .iter()
        .find(|a| a.kind == "poster")
        .and_then(|a| a.resolutions.medium.as_ref());
    let background = images
        .iter()
        .find(|a| a.kind == "background")
        .map(|a| &a.resolutions.original);
    let get = |src: Option<&Source>| {
        let url = src.map(|s| s.url.clone());
        let c = client.clone();
        async move { picture(c, url?).await }
    };
    (get(poster).await, get(background).await)
}

pub async fn picture(client: Client, url: String) -> Option<Vec<u8>> {
    static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
    let _permit = LIMIT.acquire().await.ok()?;
    if !url.starts_with("https://static.tvmaze.com/uploads/images/") {
        return None;
    }
    let mut response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    let mut bytes = vec![];
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 10_000_000 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    (u64::from(w) * u64::from(h) <= 16_000_000).then_some(bytes)
}
