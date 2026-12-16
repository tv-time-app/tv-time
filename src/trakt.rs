//! Trakt device flow for a public desktop client. No embedded client secret.
use chrono::Utc;
use reqwest::{Client, RequestBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

pub type Outcome<T> = Result<T, String>;

#[derive(Clone, Deserialize, Serialize)]
pub struct Session {
    pub client_id: String,
    pub access_token: String,
    refresh_token: String,
    expires_in: i64,
    created_at: i64,
}
impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Trakt session")
    }
}
#[derive(Clone, Deserialize)]
pub struct Device {
    pub user_code: String,
    pub verification_url: String,
    device_code: String,
    interval: u64,
    expires_in: u64,
}
impl std::fmt::Debug for Device {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Device authorization")
    }
}

#[derive(Clone)]
pub struct Api {
    pub http: Client,
    pub trakt: String,
    pub auth: String,
    pub maze: String,
    pub id: String,
    pub session: Option<Session>,
}
impl Api {
    pub fn new(id: &str, session: Option<Session>) -> Outcome<Self> {
        let http = Client::builder()
            .user_agent(concat!("TVTime/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(25))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() < 3
                    && attempt.url().scheme() == "https"
                    && attempt.url().host_str() == Some("api.tvmaze.com")
                    && attempt
                        .previous()
                        .iter()
                        .all(|u| u.host_str() == Some("api.tvmaze.com"))
                {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            http,
            id: id.trim().into(),
            session,
            trakt: "https://api.trakt.tv".into(),
            auth: "https://auth.trakt.tv".into(),
            maze: "https://api.tvmaze.com".into(),
        })
    }
    pub fn validate(&self) -> Outcome<()> {
        if self.id.trim().is_empty() {
            return Err("Enter your public Trakt client ID in Settings first.".into());
        }
        Ok(())
    }
    pub async fn device(&self) -> Outcome<Device> {
        self.validate()?;
        let device: Device = send(
            self.http
                .post(format!("{}/oauth/device/code", self.auth))
                .json(&json!({"client_id":self.id})),
        )
        .await?;
        let u =
            url::Url::parse(&device.verification_url).map_err(|_| "Invalid Trakt sign-in URL.")?;
        if u.scheme() != "https"
            || !matches!(
                u.host_str(),
                Some("trakt.tv" | "auth.trakt.tv" | "app.trakt.tv")
            )
        {
            return Err("Invalid Trakt sign-in site.".into());
        }
        if device.interval > 600
            || device.expires_in > 86400
            || device.expires_in <= device.interval
            || device.user_code.trim().is_empty()
            || device.device_code.trim().is_empty()
        {
            return Err("Invalid Trakt device response.".into());
        }
        Ok(device)
    }
    pub async fn poll(&self, d: Device) -> Outcome<Session> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(d.expires_in);
        let mut wait = d.interval.max(1);
        while tokio::time::Instant::now() + Duration::from_secs(wait) < deadline {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            let response = self
                .http
                .post(format!("{}/oauth/device/token", self.auth))
                .json(&json!({"client_id":self.id,"code":d.device_code}))
                .send()
                .await
                .map_err(|_| "Cannot reach Trakt.")?;
            match response.status().as_u16() {
                200 => {
                    return self.parse_token(
                        response
                            .json()
                            .await
                            .map_err(|_| "Invalid token response.")?,
                    );
                }
                400 | 428 => continue,
                410 => return Err("Your Trakt code expired. Request another code.".into()),
                429 => wait += 5,
                403 | 418 => return Err("Trakt sign-in was declined.".into()),
                _ => return Err("Authorization stopped. Start a new Trakt sign-in.".into()),
            }
        }
        Err("Your Trakt code expired. Request another code.".into())
    }
    fn parse_token(&self, mut value: Value) -> Outcome<Session> {
        value
            .as_object_mut()
            .ok_or("Invalid Trakt response.")?
            .insert("client_id".into(), json!(self.id));
        let token: Session =
            serde_json::from_value(value).map_err(|_| "Incomplete Trakt token.")?;
        if token.access_token.is_empty() || token.refresh_token.is_empty() {
            return Err("Trakt returned empty credentials.".into());
        }
        Ok(token)
    }
    pub async fn refresh(&self) -> Outcome<Option<Session>> {
        let Some(s) = &self.session else {
            return Err("Connect Trakt first.".into());
        };
        if s.created_at.saturating_add(s.expires_in) > Utc::now().timestamp() + 120 {
            return Ok(None);
        }
        let value = send(
            self.http
                .post(format!("{}/oauth/token", self.auth))
                .json(&json!({
            "client_id":s.client_id,"grant_type":"refresh_token","refresh_token":s.refresh_token,
            "redirect_uri":"urn:ietf:wg:oauth:2.0:oob"})),
        )
        .await?;
        self.parse_token(value).map(Some)
    }
    pub fn request(&self, path: &str, body: Option<&Value>) -> Outcome<RequestBuilder> {
        self.validate()?;
        let url = format!("{}{path}", self.trakt);
        let mut r = if let Some(body) = body {
            self.http.post(url).json(body)
        } else {
            self.http.get(url)
        };
        if path.starts_with("/sync/") || path == "/users/settings" {
            r = r.bearer_auth(
                &self
                    .session
                    .as_ref()
                    .ok_or("Connect Trakt first.")?
                    .access_token,
            );
        }
        Ok(r.header("trakt-api-key", &self.id)
            .header("trakt-api-version", "2")
            .header("Content-Type", "application/json"))
    }
    pub async fn get(&self, path: &str) -> Outcome<Value> {
        send(self.request(path, None)?).await
    }
    pub async fn rows(&self, path: &str) -> Outcome<Vec<Value>> {
        let mut out = Vec::new();
        let mut expected_pages = None;
        for page in 1..=1000 {
            let mut request = self.request(path, None)?;
            if path == "/sync/watched/shows" {
                request = request.query(&[("extended", "progress,images")]);
            } else if path == "/sync/collection/shows" {
                request = request.query(&[("extended", "images")]);
            }
            if page > 1 {
                request = request.query(&[("page", page)])
            }
            let response = response(request).await?;
            let pages = response
                .headers()
                .get("x-pagination-page-count")
                .map(|v| v.to_str().ok()?.parse::<u32>().ok())
                .unwrap_or(Some(expected_pages.unwrap_or(1)))
                .ok_or("Invalid Trakt pagination.")?;
            if expected_pages
                .replace(pages)
                .is_some_and(|expected| expected != pages)
            {
                return Err("Trakt data changed during sync. Please review again.".into());
            }
            let rows: Vec<Value> = response.json().await.map_err(|_| "Malformed Trakt list.")?;
            let empty = rows.is_empty();
            out.extend(rows);
            if empty && pages > 1 {
                return Err("Incomplete Trakt list. Please review again.".into());
            }
            if page >= pages {
                return Ok(out);
            }
        }
        Err("Trakt returned too many pages. No changes applied.".into())
    }
}
async fn response(request: RequestBuilder) -> Outcome<reqwest::Response> {
    let mut retries = 0;
    let res = loop {
        let copy = request.try_clone().ok_or("Cannot prepare Trakt request.")?;
        let result = copy
            .send()
            .await
            .map_err(|_| "Cannot reach Trakt. Check your connection.")?;
        if result.status() != 429 || retries == 2 {
            break result;
        }
        let seconds = result
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            .unwrap_or(3 << retries)
            .max(1);
        if seconds > 300 {
            break result;
        }
        tokio::time::sleep(Duration::from_secs(seconds)).await;
        retries += 1;
    };
    match res.status().as_u16() {
        200..=299 => Ok(res),
        401 => Err("Trakt authorization expired. Reconnect in Settings.".into()),
        429 => Err("Trakt has rate limited requests. Wait and retry.".into()),
        code => Err(format!("Trakt returned HTTP {code}.")),
    }
}
pub async fn send<T: serde::de::DeserializeOwned>(request: RequestBuilder) -> Outcome<T> {
    response(request)
        .await?
        .json()
        .await
        .map_err(|_| "Unexpected Trakt response.".to_owned())
}

#[derive(Clone, Default, Debug)]
pub struct Upload {
    pub history: Vec<Value>,
    pub collection: Vec<Value>,
    pub(crate) plan: Option<std::sync::Arc<crate::reconcile::Plan>>,
}
impl Upload {
    pub fn len(&self) -> usize {
        self.history.len() + self.collection.len() + self.removal_count()
    }
    pub fn removal_count(&self) -> usize {
        self.plan.as_ref().map_or(0, |p| p.removal_count())
    }
    pub async fn publish(&self, api: &Api) -> Outcome<()> {
        let mut sent = false;
        let (unwatch, uncollect) = if let Some(plan) = &self.plan {
            plan.validate(api).await?;
            (plan.unwatch.as_slice(), plan.uncollect.as_slice())
        } else {
            (&[][..], &[][..])
        };
        for (path, shows, key) in [
            ("/sync/history/remove", unwatch, "deleted"),
            ("/sync/collection/remove", uncollect, "deleted"),
            ("/sync/history", self.history.as_slice(), "added"),
            ("/sync/collection", self.collection.as_slice(), "added"),
        ] {
            for chunk in shows.chunks(50) {
                if sent {
                    tokio::time::sleep(Duration::from_millis(1100)).await;
                }
                sent = true;
                let value: Value = send(api.request(path, Some(&json!({"shows":chunk})))?).await?;
                if value[key]["episodes"]
                    .as_u64()
                    .is_none_or(|n| n < chunk.len() as u64)
                    || value["not_found"].as_object().is_some_and(|items| {
                        items
                            .values()
                            .any(|v| v.as_array().is_some_and(|a| !a.is_empty()))
                    })
                {
                    return Err(
                        "Trakt did not accept every episode. Review sync again before retrying."
                            .into(),
                    );
                }
            }
        }
        if let Some(plan) = &self.plan {
            plan.confirm(api).await?;
        }
        Ok(())
    }
}

pub fn vault(key: &str) -> Outcome<keyring::Entry> {
    keyring::Entry::new("tv.airlume.desktop", key)
        .map_err(|_| "System credential store unavailable.".into())
}
pub fn persist(session: &Session) -> Outcome<()> {
    vault("trakt")?
        .set_password(
            &serde_json::to_string(session).map_err(|_| "Could not encode Trakt session.")?,
        )
        .map_err(|_| "Could not save Trakt session in your system credential store.".into())
}
pub fn saved() -> Outcome<Session> {
    serde_json::from_str(
        &vault("trakt")?
            .get_password()
            .map_err(|_| "No accessible Trakt session. Connect again.")?,
    )
    .map_err(|_| "Reconnect Trakt to renew your credentials.".into())
}

#[cfg(test)]
mod authorization_tests {
    use super::*;
    #[tokio::test]
    #[ignore = "Interactive. Requires Trakt user authorization. Reads counts only."]
    async fn live_device_sign_in() {
        let mut api = Api::new(&std::env::var("TV_TIME_TRAKT_CLIENT_ID").unwrap(), None).unwrap();
        let device = api.device().await.unwrap();
        println!(
            "Trakt sign-in site {} · user code {}",
            device.verification_url, device.user_code
        );
        let token = api.poll(device).await.unwrap();
        api.session = Some(token);
        for endpoint in ["/sync/watched/shows", "/sync/collection/shows"] {
            let data = api.rows(endpoint).await.unwrap();
            println!("{endpoint} returned {} rows", data.len());
        }
        if std::env::var_os("TV_TIME_KEEP_SESSION").is_some() {
            persist(api.session.as_ref().unwrap()).unwrap()
        }
    }
}
