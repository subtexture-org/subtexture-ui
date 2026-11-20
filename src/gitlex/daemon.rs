//! The one door to `gitlexd`, git-lex's daemon, which holds every registered
//! repo's store and answers for each by its genesis sha.
//!
//! git-lex-ui also started gitlexd when nothing answered, read the machine
//! registry, and ran git in each repo. This section does none of that: it
//! asks gitlexd, and when gitlexd does not answer the section is shown
//! switched off (goodlux, 2026-11-06).

use serde::Serialize;
use std::time::Duration;

/// Where gitlexd listens unless told otherwise.
pub const DEFAULT_URL: &str = "http://127.0.0.1:7880";

/// One repo, as `GET /souls` reports it. Every optional field is defaulted,
/// so a field git-lex adds later never turns into "no souls are held".
#[derive(Debug, Clone, serde::Deserialize, Serialize)]
pub struct Soul {
    pub genesis: String,
    /// Where this store's addresses begin, as gitlexd reports it.
    #[serde(default)]
    pub root: Option<String>,
    pub name: Option<String>,
    pub path: String,
    #[serde(default)]
    pub synced_to: Option<String>,
    #[serde(default)]
    pub syncing: bool,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub open_error: Option<String>,
    #[serde(default)]
    pub last_sync_ms: Option<u64>,
    #[serde(default)]
    pub syncs: Option<u64>,
    /// The repo's own HEAD and how far the store trails it, once gitlexd
    /// reports them (asked of w4r3z 2026-11-06 as G1).
    #[serde(default)]
    pub head: Option<String>,
    #[serde(default)]
    pub commits_behind: Option<u64>,
}

#[derive(Clone)]
pub struct Daemon {
    http: reqwest::Client,
    base: String,
}

impl Daemon {
    pub fn new(base: &str) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(120))
            .build()
            .expect("http client");
        Daemon { http, base: base.trim_end_matches('/').to_string() }
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// The address of one soul. Every query goes through here, by genesis sha.
    pub fn soul_base(&self, genesis: &str) -> String {
        format!("{}/soul/{genesis}", self.base)
    }

    pub async fn get(&self, path: &str) -> Result<serde_json::Value, String> {
        let r = self
            .http
            .get(format!("{}{path}", self.base))
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| self.down(e))?;
        let status = r.status();
        if !status.is_success() {
            let body = r.text().await.unwrap_or_default();
            return Err(format!("gitlexd answered {status} for {path}: {}", body.trim()));
        }
        r.json().await.map_err(|e| format!("gitlexd sent something that is not JSON for {path}: {e}"))
    }

    pub async fn souls(&self) -> Result<Vec<Soul>, String> {
        #[derive(serde::Deserialize)]
        struct Envelope {
            souls: Vec<Soul>,
        }
        let v = self.get("/souls").await?;
        serde_json::from_value::<Envelope>(v).map(|e| e.souls).map_err(|e| format!("bad /souls reply: {e}"))
    }

    /// Ask gitlexd to sync one soul and wait for the result. lUX takes
    /// minutes, hence the long timeout.
    pub async fn sync(&self, genesis: &str) -> Result<Soul, String> {
        let r = self
            .http
            .post(format!("{}/sync?wait=1", self.soul_base(genesis)))
            .timeout(Duration::from_secs(900))
            .send()
            .await
            .map_err(|e| format!("the sync request failed: {e}"))?;
        let status = r.status();
        let body = r.text().await.unwrap_or_default();
        if !status.is_success() {
            // Kept verbatim: a sync failure is usually a real fact about the
            // repo, and paraphrasing it loses the fix.
            let detail = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string))
                .unwrap_or_else(|| body.trim().to_string());
            return Err(if detail.is_empty() { format!("the sync was refused ({status})") } else { detail });
        }
        serde_json::from_str::<Soul>(&body).map_err(|e| format!("the sync finished but its reply did not parse: {e}"))
    }

    fn down(&self, e: reqwest::Error) -> String {
        if e.is_connect() {
            format!("gitlexd is not answering on {} — it starts with any `git lex query`", self.base)
        } else {
            e.to_string()
        }
    }
}

/// A genesis sha as it may appear in a path: hex only. Anything else is
/// refused rather than escaped.
pub fn valid_genesis(s: &str) -> bool {
    (4..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_souls_reply_parses_with_only_the_fields_we_require() {
        let v: Soul = serde_json::from_str(r#"{"genesis":"abc","name":"W3BL0RD","path":"/x","future_field":7}"#)
            .expect("unknown fields must not fail the parse");
        assert_eq!(v.genesis, "abc");
        assert!(v.synced_to.is_none());
        assert!(v.head.is_none());
    }

    #[test]
    fn genesis_is_hex_only() {
        assert!(valid_genesis("e3d71e7f"));
        assert!(!valid_genesis("../x"));
        assert!(!valid_genesis("e3d"));
    }
}
