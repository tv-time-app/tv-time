//! An explicit read-only check. No auto-updater, redirects or installation.
use reqwest::StatusCode;
use serde::Deserialize;
pub(super) const ENDPOINT: &str =
    "https://api.github.com/repos/airlume-tv/releases/releases/latest";
pub(super) const RELEASES: &str = "https://github.com/airlume-tv/releases/releases/latest";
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{method, path},
    };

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
