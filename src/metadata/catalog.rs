use super::*;
use serde::de::DeserializeOwned;
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Language {
    #[default]
    Original,
    Arabic,
    Chinese,
    Dutch,
    English,
    French,
    German,
    Hindi,
    Italian,
    Japanese,
    Korean,
    Persian,
    Polish,
    Portuguese,
    Russian,
    Spanish,
    Turkish,
}
impl Language {
    pub const ALL: [Self; 17] = [
        Self::Original,
        Self::Arabic,
        Self::Chinese,
        Self::Dutch,
        Self::English,
        Self::French,
        Self::German,
        Self::Hindi,
        Self::Italian,
        Self::Japanese,
        Self::Korean,
        Self::Persian,
        Self::Polish,
        Self::Portuguese,
        Self::Russian,
        Self::Spanish,
        Self::Turkish,
    ];
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Arabic => "ar",
            Self::Chinese => "zh",
            Self::Dutch => "nl",
            Self::English => "en",
            Self::French => "fr",
            Self::German => "de",
            Self::Hindi => "hi",
            Self::Italian => "it",
            Self::Japanese => "ja",
            Self::Korean => "ko",
            Self::Persian => "fa",
            Self::Polish => "pl",
            Self::Portuguese => "pt",
            Self::Russian => "ru",
            Self::Spanish => "es",
            Self::Turkish => "tr",
        }
    }
}
impl std::fmt::Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Details {
    pub title: String,
    pub summary: String,
    pub facts: String,
    pub cast: String,
    pub runtime: Option<u64>,
    pub(super) note: String,
}

pub(super) fn clean(text: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in text.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => {
                tag = false;
                out.push(' ')
            }
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&nbsp;", " ")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_details(show: &Value, cast: &Value) -> Outcome<Details> {
    let title = show["title"]
        .as_str()
        .or_else(|| show["name"].as_str())
        .ok_or("Missing series title.")?;
    let runtime = show["runtime"]
        .as_u64()
        .or_else(|| show["averageRuntime"].as_u64())
        .filter(|n| (1..=1440).contains(n));
    let rating = show["rating"]
        .as_f64()
        .or_else(|| show["rating"]["average"].as_f64())
        .filter(|r| (0.0..=10.0).contains(r));
    let genres = show["genres"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(3)
        .collect::<Vec<_>>()
        .join(", ");
    let network = show["network"]
        .as_str()
        .or_else(|| show["network"]["name"].as_str())
        .or_else(|| show["webChannel"]["name"].as_str());
    let facts = [
        runtime.map(|n| format!("{n} min")),
        network.map(str::to_owned),
        rating.map(|r| format!("{r:.1}/10")),
        Some(genres),
    ]
    .into_iter()
    .flatten()
    .filter(|v| !v.is_empty())
    .collect::<Vec<_>>()
    .join("  ·  ");
    let cast = cast
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["person"]["name"].as_str())
        .take(5)
        .collect::<Vec<_>>()
        .join(", ");
    let summary = clean(
        show["overview"]
            .as_str()
            .or_else(|| show["summary"].as_str())
            .unwrap_or_default(),
    );
    Ok(Details {
        title: title.to_owned(),
        summary,
        cast,
        facts,
        runtime,
        note: String::new(),
    })
}

async fn maze(api: &Api, id: u64, tvdb: Option<u64>) -> Outcome<Details> {
    let maze_id = if id < migration::TRAKT_BASE {
        id
    } else {
        let ext = tvdb.ok_or("A Trakt client ID is needed for this series.")?;
        let v: Value = provider::fetch(
            api.http
                .get(format!("{}/lookup/shows", api.maze))
                .query(&[("thetvdb", ext)]),
        )
        .await?;
        if v["externals"]["thetvdb"].as_u64() != Some(ext) {
            return Err("TVDB ID mismatch.".into());
        }
        v["id"].as_u64().ok_or("Missing TVmaze ID.")?
    };
    let show: Value = provider::fetch(
        api.http
            .get(format!("{}/shows/{maze_id}?embed=cast", api.maze)),
    )
    .await?;
    if show["id"].as_u64() != Some(maze_id) {
        return Err("TVmaze ID mismatch.".into());
    }
    parse_details(&show, &show["_embedded"]["cast"])
}

async fn trakt(api: &Api, tid: u64) -> Outcome<Details> {
    let show = api.get(&format!("/shows/{tid}?extended=full")).await?;
    if show["ids"]["trakt"].as_u64() != Some(tid) {
        return Err("Trakt ID mismatch.".into());
    }
    let people = api
        .get(&format!("/shows/{tid}/people"))
        .await
        .unwrap_or_default();
    parse_details(&show, &people["cast"])
}

pub(super) async fn trakt_id(api: &Api, id: u64, tvdb: Option<u64>) -> Outcome<u64> {
    api.validate()?;
    let tid = if let Some(tid) = id.checked_sub(migration::TRAKT_BASE) {
        tid
    } else {
        let ext = tvdb.ok_or("No TVDB identity for translated details.")?;
        let result = api.get(&format!("/search/tvdb/{ext}?type=show")).await?;
        let ids: HashSet<_> = result
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| &v["show"]["ids"])
            .filter(|ids| ids["tvdb"].as_u64() == Some(ext))
            .filter_map(|ids| ids["trakt"].as_u64())
            .collect();
        if ids.len() != 1 {
            return Err("No exact Trakt match for translations.".into());
        }
        *ids.iter().next().unwrap()
    };
    Ok(tid)
}
async fn translate(
    api: &Api,
    id: u64,
    tvdb: Option<u64>,
    lang: Language,
    details: &mut Details,
) -> Outcome<()> {
    let tid = trakt_id(api, id, tvdb).await?;
    let rows = api
        .get(&format!(
            "/shows/{tid}/translations?language={}",
            lang.code()
        ))
        .await?;
    let translation = rows
        .as_array()
        .into_iter()
        .flatten()
        .find(|v| v["language"].as_str() == Some(lang.code()));
    let mut found = false;
    if let Some(row) = translation {
        for (key, field) in [
            ("title", &mut details.title),
            ("overview", &mut details.summary),
        ] {
            if let Some(v) = row[key].as_str().filter(|s| !s.trim().is_empty()) {
                *field = clean(v);
                found = true;
            }
        }
    }
    if found {
        Ok(())
    } else {
        Err(format!("No {lang} translation available."))
    }
}

pub(super) fn cached<T: DeserializeOwned>(path: &Path) -> Option<(T, i64)> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub(super) async fn details(
    api: &Api,
    dir: &Path,
    id: u64,
    tvdb: Option<u64>,
    lang: Language,
) -> Outcome<Details> {
    let path = dir.join(format!("details-{id}-{}.json", lang.code()));
    let cache = cached::<Details>(&path);
    let now = Utc::now().timestamp();
    if let Some((detail, at)) = &cache
        && (0..INTERVAL).contains(&(now.saturating_sub(*at)))
    {
        return Ok(detail.clone());
    }
    let remote = if let Some(tid) = id.checked_sub(migration::TRAKT_BASE)
        && !api.id.is_empty()
    {
        match trakt(api, tid).await {
            Ok(detail) => Ok(detail),
            Err(_) if tvdb.is_some() => maze(api, id, tvdb).await,
            Err(err) => Err(err),
        }
    } else {
        maze(api, id, tvdb).await
    };
    let mut detail = match remote {
        Ok(detail) => detail,
        Err(e) => {
            if let Some((mut prior, _)) = cache {
                prior.note = format!("Showing saved details. {e}");
                return Ok(prior);
            } else {
                return Err(e);
            }
        }
    };
    if lang != Language::Original
        && let Err(e) = translate(api, id, tvdb, lang, &mut detail).await
    {
        if let Some((mut prior, _)) = cache {
            prior.note = format!("Showing saved {lang} details. {e}");
            return Ok(prior);
        }
        detail.note = e;
        return Ok(detail);
    }
    let _ = write(&path, &(&detail, now));
    Ok(detail)
}

// Trakt expects genre slugs, whereas TVmaze and the desktop use display names.
// Only a normalized slug may enter a cache filename, never raw UI text.
fn genre_slug(display: &str) -> Outcome<String> {
    let normalized = display.trim().to_ascii_lowercase().replace('&', " and ");
    let slug = normalized
        .split([' ', '-', '_'])
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let slug = match slug.as_str() {
        "sci-fi" | "scifi" | "sciencefiction" => "science-fiction",
        "sports" | "sport" | "sports-event" => "sporting-event",
        "children's" | "kids" => "children",
        "reality-tv" | "reality-show" => "reality",
        "miniseries" => "mini-series",
        "talkshow" => "talk-show",
        "gameshow" => "game-show",
        "home-garden" => "home-and-garden",
        "soap-opera" => "soap",
        slug => slug,
    };
    if slug.is_empty()
        || slug.len() > 64
        || !slug.bytes().all(|c| c.is_ascii_lowercase() || c == b'-')
    {
        return Err("Invalid Trakt genre.".into());
    }
    Ok(slug.into())
}

pub(super) async fn trending(
    api: &Api,
    dir: &Path,
    page: u32,
    genre: Option<&str>,
) -> Outcome<Vec<Hit>> {
    api.validate()?;
    if page == 0 {
        return Err("Trending pages start at 1.".into());
    }
    let genre = genre.map(genre_slug).transpose()?;
    // Never read pre-genre cache entries. Their hits carry no genre data.
    let path = dir.join(format!(
        "trending-v2-{page}-{}.json",
        genre.as_deref().unwrap_or("_")
    ));
    let now = Utc::now().timestamp();
    if let Some((hits, at)) = cached::<Vec<Hit>>(&path)
        && (0..86_400).contains(&(now.saturating_sub(at)))
    {
        return Ok(hits);
    }
    let mut request = api
        .request("/shows/trending", None)?
        .query(&[("limit", 24), ("page", page)])
        .query(&[("extended", "full,images")]);
    if let Some(slug) = genre.as_deref() {
        request = request.query(&[("genres", slug)]);
    }
    let entries: Vec<Value> = crate::trakt::send(request).await?;
    let mut ids = HashSet::new();
    let mut tvdb = HashSet::new();
    let hits: Vec<_> = entries
        .iter()
        .filter_map(|row| Hit::from_trakt(&row["show"]))
        .filter(|hit| ids.insert(hit.id) && hit.tvdb().is_none_or(|id| tvdb.insert(id)))
        .take(24)
        .collect();
    // An empty array marks the end of pagination. A malformed response must
    // remain retryable and must not poison the cache with a false endpoint.
    if hits.is_empty() && !entries.is_empty() {
        return Err("Invalid trending list.".into());
    }
    let _ = write(&path, &(&hits, now));
    Ok(hits)
}
