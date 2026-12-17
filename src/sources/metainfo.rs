//! Use the same metadata validation for search, local files and the embedded
//! downloader. A v2 routing key is only a prefix, never a content identity.
use super::{Input, Outcome, Url};
use data_encoding::HEXLOWER;
use tv_time_engine::meta;
#[derive(PartialEq, Eq)]
pub(super) struct Identity {
    v1: Option<[u8; 20]>,
    v2: Option<[u8; 32]>,
}
impl Identity {
    pub(super) fn from_magnet(uri: &str) -> Outcome<Self> {
        let magnet = meta::magnet(uri)?;
        let url = Url::parse(uri.trim()).map_err(|_| "Invalid magnet link.")?;
        let (mut v1, mut v2) = (false, false);
        for (_, value) in url.query_pairs().filter(|(k, _)| k == "xt") {
            let Some(prefix) = value.get(..9) else {
                continue;
            };
            let seen = if prefix.eq_ignore_ascii_case("urn:btih:") {
                &mut v1
            } else if prefix.eq_ignore_ascii_case("urn:btmh:") {
                &mut v2
            } else {
                continue;
            };
            if *seen {
                return Err("Ambiguous magnet link.".into());
            }
            *seen = true;
        }
        Ok(Self {
            v1: v1.then_some(magnet.hash),
            v2: magnet.v2,
        })
    }
    pub(super) fn from_input(input: &Input) -> Outcome<Self> {
        match input {
            Input::Magnet(uri) => Self::from_magnet(uri),
            Input::File(bytes) => {
                let m = meta::parse(bytes)?;
                Ok(Self {
                    v1: m.v2.as_ref().is_none_or(|l| l.hybrid).then_some(m.hash),
                    v2: m.v2.map(|l| l.info_hash),
                })
            }
        }
    }
    pub(super) fn key(&self) -> String {
        if let Some(v) = self.v1 {
            HEXLOWER.encode(&v)
        } else {
            HEXLOWER.encode(&self.v2.expect("metadata has at least one digest"))
        }
    }
    pub(super) fn has_digest(&self, digest: &str) -> bool {
        self.v1
            .is_some_and(|v| digest.eq_ignore_ascii_case(&HEXLOWER.encode(&v)))
            || self
                .v2
                .is_some_and(|v| digest.eq_ignore_ascii_case(&HEXLOWER.encode(&v)))
    }
    pub(super) fn matches(&self, advertised: &Self) -> bool {
        (advertised.v1.is_none() || self.v1 == advertised.v1)
            && (advertised.v2.is_none() || self.v2 == advertised.v2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn valid(bytes: &[u8]) -> Option<()> {
        meta::parse(bytes).ok().map(|_| ())
    }
    #[test]
    fn enforces_file_layout_and_digest_count() {
        let info = |payload: &str| {
            format!(
                "d4:infod{payload}4:name1:x12:piece lengthi16e6:pieces20:01234567890123456789ee"
            )
        };
        assert!(valid(info("6:lengthi4e").as_bytes()).is_some());
        assert!(valid(info("5:filesld6:lengthi4e4:pathl3:abceee").as_bytes()).is_some());
        assert!(valid(info("5:filesld6:lengthi4e4:pathl2:..eee").as_bytes()).is_none());
        assert!(valid(info("6:lengthi17e").as_bytes()).is_none());
        assert!(valid(info("6:lengthi-1e").as_bytes()).is_none());
        assert!(valid(info("").as_bytes()).is_none());
    }
}
