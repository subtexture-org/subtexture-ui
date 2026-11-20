//! The one door to `gitlexd`, git-lex's daemon, which holds every registered
//! repo's store and answers for each by its genesis sha.
//!
//! git-lex-ui also started gitlexd when nothing answered, read the machine
//! registry, and ran git in each repo. This section does none of that: it
//! asks gitlexd, and when gitlexd does not answer the section is shown
//! switched off (goodlux, 2026-11-06).

use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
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
    /// The squad and username the store is addressed by, once the repo has
    /// them; a repo with neither stays on the plain root. `org` and `store`
    /// are read as the same two, the names pand and raveld use.
    #[serde(default, alias = "org")]
    pub squad: Option<String>,
    #[serde(default, alias = "store")]
    pub username: Option<String>,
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
    /// Which URL shape gitlexd answers, and each soul's place in it, learnt
    /// from the last list of souls.
    seen: Arc<RwLock<Seen>>,
}

/// gitlexd is moving from `/souls` and `/soul/{genesis}/...` to the shape
/// the whole stack uses, `/git-lex/stores` and `/git-lex/{squad}/{username}/...`
/// (goodlux, 2026-11-20), with no time when both answer. Nothing here is
/// told which one is running: the list of souls is asked for in the new
/// shape first and the old one second, and every later call follows
/// whichever answered. The new routes are w4r3z's plan of 2026-11-20, not
/// yet built when this was written.
#[derive(Default)]
struct Seen {
    stack_shape: bool,
    /// genesis sha -> "squad/username".
    place: HashMap<String, String>,
}

impl Daemon {
    pub fn new(base: &str) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(120))
            .build()
            .expect("http client");
        Daemon { http, base: base.trim_end_matches('/').to_string(), seen: Arc::default() }
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// The address of one soul. Every query goes through here. Callers name
    /// a soul by its genesis sha; in the stack's shape that is turned into
    /// the soul's squad and username. A soul with neither has no address in
    /// that shape, which gitlexd will say for itself (a 404 on the old form).
    pub fn soul_base(&self, genesis: &str) -> String {
        let seen = self.seen.read().unwrap();
        match seen.place.get(genesis) {
            Some(place) if seen.stack_shape => format!("{}/git-lex/{place}", self.base),
            _ => format!("{}/soul/{genesis}", self.base),
        }
    }

    /// Whether the last list of souls has been read at all. Until it has,
    /// nothing is known about the shape gitlexd answers.
    pub fn has_looked(&self) -> bool {
        let seen = self.seen.read().unwrap();
        seen.stack_shape || !seen.place.is_empty()
    }

    /// GET a path under one soul's address, `/info` for example.
    pub async fn soul_get(&self, genesis: &str, path: &str) -> Result<serde_json::Value, String> {
        let base = self.soul_base(genesis);
        self.get(&format!("{}{path}", &base[self.base.len()..])).await
    }

    /// gitlexd's own health, in whichever shape it answers.
    pub async fn health(&self) -> Result<serde_json::Value, String> {
        match self.get("/git-lex/health").await {
            Ok(v) => Ok(v),
            Err(_) => self.get("/health").await,
        }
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
        let (v, stack_shape) = match self.get("/git-lex/stores").await {
            Ok(v) => (v, true),
            Err(_) => (self.get("/souls").await?, false),
        };
        let souls = parse_souls(v)?;
        let mut seen = self.seen.write().unwrap();
        seen.stack_shape = stack_shape;
        seen.place = souls
            .iter()
            .filter_map(|s| match (s.squad.as_deref(), s.username.as_deref()) {
                (Some(q), Some(u)) if !q.is_empty() && !u.is_empty() => Some((s.genesis.clone(), format!("{q}/{u}"))),
                _ => None,
            })
            .collect();
        Ok(souls)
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

/// The list of souls out of gitlexd's reply: `{"souls": [...]}` as `/souls`
/// has always sent it, or `{"stores": [...]}` or a bare list, the two forms
/// the other daemons use for the same route.
fn parse_souls(v: serde_json::Value) -> Result<Vec<Soul>, String> {
    let list = match v {
        serde_json::Value::Array(_) => v,
        serde_json::Value::Object(mut o) => {
            o.remove("souls").or_else(|| o.remove("stores")).ok_or("gitlexd's list of souls has neither `souls` nor `stores`")?
        }
        _ => return Err("gitlexd's list of souls is not a list".into()),
    };
    serde_json::from_value(list).map_err(|e| format!("bad list of souls from gitlexd: {e}"))
}

/// A genesis sha as it may appear in a path: hex only. Anything else is
/// refused rather than escaped.
pub fn valid_genesis(s: &str) -> bool {
    (4..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_list_in_all_three_forms() {
        let row = json!({"genesis": "abcd", "path": "/x", "name": "X"});
        for v in [json!({"souls": [row]}), json!({"stores": [row]}), json!([row])] {
            assert_eq!(parse_souls(v).unwrap()[0].genesis, "abcd");
        }
        assert!(parse_souls(json!({"other": []})).is_err());
        // pand's and raveld's names for squad and username are read too.
        let s = parse_souls(json!([{"genesis": "abcd", "path": "/x", "name": null, "org": "q", "store": "u"}])).unwrap();
        assert_eq!((s[0].squad.as_deref(), s[0].username.as_deref()), (Some("q"), Some("u")));
    }

    #[test]
    fn a_soul_is_addressed_by_genesis_until_the_stack_shape_answers() {
        let d = Daemon::new("http://h");
        assert_eq!(d.soul_base("abcd"), "http://h/soul/abcd");
        d.seen.write().unwrap().place.insert("abcd".into(), "q/u".into());
        assert_eq!(d.soul_base("abcd"), "http://h/soul/abcd");
        d.seen.write().unwrap().stack_shape = true;
        assert_eq!(d.soul_base("abcd"), "http://h/git-lex/q/u");
        // No squad and username: no address in the new shape.
        assert_eq!(d.soul_base("ffff"), "http://h/soul/ffff");
    }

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
