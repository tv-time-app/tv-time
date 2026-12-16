//! REST v1. Search shares an editable title, episode number and language.
//! Only an explicit file choice consumes a download credit.
use super::Result;
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde_json::{Value, json};
use std::time::Duration;
use url::Url;

const API: &str = "https://api.opensubtitles.com/api/v1";

#[derive(Clone)]
pub struct Match {
    pub id: u64,
    pub label: String,
}

pub(super) struct Catalog {
    client: Client,
    key: String,
    root: String,
}

impl Catalog {
    pub fn new(key: &str) -> Result<Self> {
        let key = key.trim();
        if key.is_empty() {
            return Err("Enter your OpenSubtitles API key.".into());
        }
        let client = Client::builder()
            .user_agent(concat!("TVTime v", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| "Could not start subtitle search.")?;
        Ok(Self {
            client,
            key: key.to_owned(),
            root: API.into(),
        })
    }

    async fn request(&self, r: RequestBuilder) -> Result<Value> {
        let bytes = read(
            r.header("Api-Key", &self.key)
                .header("Accept", "application/json")
                .send()
                .await,
        )
        .await?;
        serde_json::from_slice(&bytes).map_err(|_| "Invalid OpenSubtitles response.".into())
    }

    pub async fn search(
        &self,
        title: String,
        season: u32,
        number: Option<u32>,
        language: &str,
    ) -> Result<Vec<Match>> {
        let mut r = self
            .client
            .get(format!("{}/subtitles", self.root))
            .query(&[
                ("query", title.trim()),
                ("type", "episode"),
                ("languages", language),
                ("order_by", "download_count"),
                ("order_direction", "desc"),
            ])
            .query(&[("season_number", season)]);
        if let Some(n) = number {
            r = r.query(&[("episode_number", n)]);
        }
        let response = self.request(r).await?;
        let rows = response["data"]
            .as_array()
            .ok_or("Missing subtitle results.")?;
        let mut hits = Vec::new();
        for row in rows {
            let attrs = &row["attributes"];
            if attrs["language"]
                .as_str()
                .is_some_and(|s| !language.eq_ignore_ascii_case(s))
            {
                continue;
            }
            for file in attrs["files"].as_array().into_iter().flatten() {
                let Some(id) = file["file_id"].as_u64().filter(|id| *id > 0) else {
                    continue;
                };
                let label = file["file_name"]
                    .as_str()
                    .or_else(|| attrs["release"].as_str())
                    .unwrap_or("Subtitles");
                hits.push(Match {
                    id,
                    label: label
                        .chars()
                        .filter(|v| !v.is_control())
                        .take(100)
                        .collect(),
                });
                if hits.len() >= 20 {
                    return Ok(hits);
                }
            }
        }
        Ok(hits)
    }

    pub async fn download(&self, id: u64) -> Result<Vec<u8>> {
        let r = self
            .client
            .post(format!("{}/download", self.root))
            .json(&json!({"file_id":id,"sub_format":"srt"}));
        let response = self.request(r).await?;
        let url = response["link"]
            .as_str()
            .and_then(trusted_download)
            .ok_or("Unexpected subtitle download location.")?;
        self.fetch_srt(url).await
    }

    async fn fetch_srt(&self, url: Url) -> Result<Vec<u8>> {
        // A temporary link is its own authorization. Never send the API key to it.
        let bytes = read(self.client.get(url).send().await).await?;
        validate_srt(&bytes)?;
        Ok(bytes)
    }
}

fn trusted_download(link: &str) -> Option<Url> {
    let url = Url::parse(link).ok()?;
    let host = url.domain()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && (host == "opensubtitles.com" || host.ends_with(".opensubtitles.com")))
    .then_some(url)
}

fn validate_srt(bytes: &[u8]) -> Result<()> {
    if std::str::from_utf8(bytes)
        .is_ok_and(|v| !v.contains('\0') && v.lines().any(|s| s.contains(" --> ")))
    {
        Ok(())
    } else {
        Err("No readable SRT subtitles returned.".into())
    }
}

async fn read(result: reqwest::Result<Response>) -> Result<Vec<u8>> {
    let mut response =
        result.map_err(|_| "Could not reach OpenSubtitles. Check the connection and API key.")?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            return Err("OpenSubtitles rejected the API key or account.".into());
        }
        StatusCode::TOO_MANY_REQUESTS | StatusCode::NOT_ACCEPTABLE => {
            return Err("OpenSubtitles limit reached. Try again later.".into());
        }
        code => return Err(format!("OpenSubtitles returned HTTP {code}.")),
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Incomplete subtitle response.")?
    {
        if bytes.len() + chunk.len() > 4_000_000 {
            return Err("Subtitle response exceeds 4 MB.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{body_json, header, method, path, query_param},
    };
    #[tokio::test]
    async fn search_scopes_episode_and_only_selected_file_spends_quota() {
        let server = MockServer::start().await;
        let mut catalog = Catalog::new("example").unwrap();
        catalog.root = server.uri();
        Mock::given(method("GET")).and(path("/subtitles")).and(header("api-key","example"))
            .and(query_param("query","Synthetic Show")).and(query_param("type","episode")).and(query_param("languages","ar"))
            .and(query_param("season_number","3")).and(query_param("episode_number","7"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "data":[{"attributes":{"language":"ar","files":[{"file_id":7,"file_name":"Test release"}]}},
                {"attributes":{"language":"en","files":[{"file_id":9,"file_name":"Other"}]}}]
            }))).expect(1).mount(&server).await;
        let hits = catalog
            .search("Synthetic Show".into(), 3, Some(7), "ar")
            .await
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].label, "Test release");
        Mock::given(method("POST"))
            .and(path("/download"))
            .and(body_json(json!({"file_id":7,"sub_format":"srt"})))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"link":"https://wrong.example/media"})),
            )
            .expect(1)
            .mount(&server)
            .await;
        assert!(
            catalog
                .download(hits[0].id)
                .await
                .unwrap_err()
                .contains("location")
        );
    }
    #[tokio::test]
    async fn errors_never_echo_credentials() {
        let server = MockServer::start().await;
        let mut catalog = Catalog::new("private-key").unwrap();
        catalog.root = server.uri();
        Mock::given(path("/subtitles"))
            .respond_with(ResponseTemplate::new(403).set_body_string("private-key"))
            .mount(&server)
            .await;
        let err = catalog
            .search("Test".into(), 1, None, "en")
            .await
            .err()
            .unwrap();
        assert!(!err.contains("private-key"));
        assert!(err.contains("rejected"));
    }
    #[tokio::test]
    async fn subtitle_file_requests_do_not_send_the_api_key_or_follow_redirects() {
        let server = MockServer::start().await;
        let catalog = Catalog::new("example-key").unwrap();
        let example = "1\n00:00:01,000 --> 00:00:03,000\nTest\n";
        Mock::given(method("GET"))
            .and(path("/file.srt"))
            .respond_with(ResponseTemplate::new(200).set_body_string(example))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/redirect"))
            .respond_with(ResponseTemplate::new(302).insert_header("location", "/file.srt"))
            .expect(1)
            .mount(&server)
            .await;
        let base = Url::parse(&server.uri()).unwrap();
        assert_eq!(
            catalog
                .fetch_srt(base.join("/file.srt").unwrap())
                .await
                .unwrap(),
            example.as_bytes()
        );
        assert!(
            catalog
                .fetch_srt(base.join("/redirect").unwrap())
                .await
                .is_err()
        );
        let requests = server.received_requests().await.unwrap();
        assert!(requests.iter().all(|r| !r.headers.contains_key("api-key")));
    }
    #[test]
    fn validates_location_and_srt() {
        assert!(trusted_download("https://www.opensubtitles.com/download/token").is_some());
        for url in [
            "https://opensubtitles.com.evil.invalid/example",
            "file:///tmp/test",
            "https://user@dl.opensubtitles.com/",
            "http://dl.opensubtitles.com/",
        ] {
            assert!(trusted_download(url).is_none());
        }
        assert!(validate_srt(b"<html>Invalid</html>").is_err());
        assert!(validate_srt(b"1\n00:00:01,000 --> 00:00:03,000\nTest\n").is_ok());
    }
}
