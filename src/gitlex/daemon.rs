//! The one door to `gitlexd`, git-lex's daemon, which holds every registered
//! repo's store and answers for each by its squad and username.
//!
//! git-lex-ui also started gitlexd when nothing answered, read the machine
//! registry, and ran git in each repo. This section does none of that: it
//! asks gitlexd, and when gitlexd does not answer the section is shown
//! switched off (per goodlux).

use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use crate::shared::identity::{self, ServiceToken};


/// One repo, as `GET /souls` reports it. Every optional field is defaulted,
/// so a field git-lex adds later never turns into "no souls are held".
#[derive(Debug, Clone, serde::Deserialize, Serialize)]
pub struct Soul {
    /// What this section calls the repo everywhere: `{squad}/{username}`, or
    /// `_/{folder name}` for a repo that has neither yet. Worked out here,
    /// never sent by gitlexd.
    #[serde(default, skip_deserializing)]
    pub key: String,
    /// Only the old list (`/souls`) carries it, and only the old routes
    /// need it; the stack's shape has no genesis anywhere (the
    /// Subtexture standard, section 1).
    #[serde(default, skip_serializing)]
    pub genesis: Option<String>,
    /// Where this store's addresses begin, as gitlexd reports it (`root`
    /// in the old list, `base` in the new).
    #[serde(default, alias = "base")]
    pub root: Option<String>,
    /// The squad and username the store is addressed by, once the repo has
    /// them; a repo with neither stays on the plain root.
    #[serde(default)]
    pub squad: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    /// The same two under the names pand and raveld use. gitlexd may send
    /// either pair or both, so they are read as fields of their own (an
    /// alias would make a row carrying both a duplicate and refuse the whole
    /// list) and fill in squad and username where those are missing.
    #[serde(default, skip_serializing)]
    pub org: Option<String>,
    #[serde(default, skip_serializing)]
    pub store: Option<String>,
    pub name: Option<String>,
    /// The repo's folder (`path` in the old list, `folder` in the new).
    /// Under enforced auth gitlexd sends it only for the caller's own
    /// repos, so it may be missing: empty then, never a refusal.
    #[serde(default, alias = "folder")]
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
    /// reports them (asked of w4r3z as G1).
    #[serde(default)]
    pub head: Option<String>,
    #[serde(default)]
    pub commits_behind: Option<u64>,
}

#[derive(Clone)]
pub struct Daemon {
    http: reqwest::Client,
    base: String,
    /// This server's token, sent on every call (crate::shared::identity).
    identity: Arc<ServiceToken>,
    /// Which URL shape gitlexd answers, and each soul's place in it, learnt
    /// from the last list of souls.
    seen: Arc<RwLock<Seen>>,
}

/// gitlexd is moving from `/souls` and `/soul/{genesis}/...` to the shape
/// the whole stack uses, `/git-lex/stores` and `/git-lex/{squad}/{username}/...`
/// (per goodlux), with no time when both answer. Nothing here is
/// told which one is running: the list of souls is asked for in the new
/// shape first and the old one second, and every later call follows
/// whichever answered. The new routes are w4r3z's plan, not
/// yet built when this was written.
#[derive(Default)]
struct Seen {
    stack_shape: bool,
    looked: bool,
    /// A repo's key -> its path on gitlexd, `/git-lex/{squad}/{username}`
    /// or `/soul/{genesis}`. A repo gitlexd cannot be asked about (no squad
    /// and username, in the stack's shape) is not in here.
    place: HashMap<String, String>,
}

impl Daemon {
    pub fn new(base: &str, identity: Arc<ServiceToken>) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(120))
            .build()
            .expect("http client");
        Daemon { http, base: base.trim_end_matches('/').to_string(), identity, seen: Arc::default() }
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// Send a request built on `http()`, with this server's token. Under
    /// enforced auth gitlexd serves a private graph only to a caller it may
    /// read it for.
    pub async fn send(&self, build: impl Fn() -> reqwest::RequestBuilder) -> Result<reqwest::Response, reqwest::Error> {
        identity::send(&self.identity, "gitlexd", build).await
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// The address of one repo, named by its key. Every query goes through
    /// here. A repo with no squad and username has no address in the
    /// stack's shape, and that is said in a sentence, not left to a 404.
    pub fn soul_base(&self, key: &str) -> Result<String, String> {
        let seen = self.seen.read().unwrap();
        match seen.place.get(key) {
            Some(place) => Ok(format!("{}{place}", self.base)),
            None => Err(format!(
                "gitlexd cannot be asked about `{key}`: it has no squad and username yet (`git lex kit-update` gives a soul both)"
            )),
        }
    }

    /// Whether a list of repos has been read at all. Until one has, no
    /// repo's address is known.
    pub fn has_looked(&self) -> bool {
        self.seen.read().unwrap().looked
    }

    /// GET a path under one repo's address, `/info` for example.
    pub async fn soul_get(&self, key: &str, path: &str) -> Result<serde_json::Value, String> {
        let base = self.soul_base(key)?;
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
        let url = format!("{}{path}", self.base);
        let r = self
            .send(|| self.http.get(&url).timeout(Duration::from_secs(20)))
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
        let mut souls = parse_souls(v)?;
        let mut place = HashMap::new();
        for s in &mut souls {
            let pair = match (s.squad.as_deref(), s.username.as_deref()) {
                (Some(q), Some(u)) if !q.is_empty() && !u.is_empty() => Some(format!("{q}/{u}")),
                _ => None,
            };
            s.key = pair.clone().unwrap_or_else(|| format!("_/{}", s.path.trim_end_matches('/').rsplit('/').next().unwrap_or("")));
            let at = if stack_shape { pair.map(|p| format!("/git-lex/{p}")) } else { s.genesis.as_ref().map(|g| format!("/soul/{g}")) };
            if let Some(at) = at {
                place.insert(s.key.clone(), at);
            }
        }
        let mut seen = self.seen.write().unwrap();
        seen.stack_shape = stack_shape;
        seen.looked = true;
        seen.place = place;
        Ok(souls)
    }

    /// Ask gitlexd to sync one soul and wait for the result. A large soul takes
    /// minutes, hence the long timeout.
    pub async fn sync(&self, key: &str) -> Result<Soul, String> {
        let url = format!("{}/sync?wait=1", self.soul_base(key)?);
        let r = self
            .send(|| self.http.post(&url).timeout(Duration::from_secs(900)))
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
    let mut souls: Vec<Soul> = serde_json::from_value(list).map_err(|e| format!("bad list of souls from gitlexd: {e}"))?;
    for s in &mut souls {
        if s.squad.is_none() {
            s.squad = s.org.take();
        }
        if s.username.is_none() {
            s.username = s.store.take();
        }
    }
    Ok(souls)
}

/// One half of a repo's key as it may appear in a path: letters, digits,
/// dash, underscore and dot. Anything else is refused rather than escaped.
pub fn valid_part(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && !s.starts_with('.')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_list_in_all_three_forms() {
        let row = json!({"genesis": "abcd", "path": "/x", "name": "X"});
        for v in [json!({"souls": [row]}), json!({"stores": [row]}), json!([row])] {
            assert_eq!(parse_souls(v).unwrap()[0].genesis.as_deref(), Some("abcd"));
        }
        assert!(parse_souls(json!({"other": []})).is_err());
        // pand's and raveld's names for squad and username are read too.
        let s = parse_souls(json!([{"genesis": "abcd", "path": "/x", "name": null, "org": "q", "store": "u"}])).unwrap();
        assert_eq!((s[0].squad.as_deref(), s[0].username.as_deref()), (Some("q"), Some("u")));
        // gitlexd sends both pairs on one row; that is one soul, not a duplicate.
        let both = json!([{"folder": "/x", "name": "X", "org": "q", "squad": "q", "store": "u", "username": "u",
                           "base": "https://subtexture.org/q/u/", "graphs": [], "as_of": {"commit": "abc", "syncing": false}}]);
        let s = parse_souls(both).unwrap();
        assert_eq!((s[0].squad.as_deref(), s[0].username.as_deref()), (Some("q"), Some("u")));
        // Under enforced auth another squaddie's row comes without its folder.
        let s = parse_souls(json!([{"name": "X", "org": "q", "store": "u", "base": "https://subtexture.org/q/u/"}])).unwrap();
        assert_eq!((s[0].path.as_str(), s[0].username.as_deref()), ("", Some("u")));
    }

    #[test]
    fn a_repo_with_no_place_is_refused_in_a_sentence() {
        let d = Daemon::new("http://h", Arc::new(ServiceToken::none()));
        assert!(!d.has_looked());
        d.seen.write().unwrap().place.insert("q/u".into(), "/git-lex/q/u".into());
        assert_eq!(d.soul_base("q/u").unwrap(), "http://h/git-lex/q/u");
        assert!(d.soul_base("_/plain").unwrap_err().contains("no squad and username"));
    }

    /// A gitlexd in the stack's shape, answering with the row w4r3z gave
    /// as what the new build writes. There is no second gitlexd
    /// to try against (its port is its lock), so this stands in for it.
    #[tokio::test]
    async fn follows_the_stack_shape_when_it_answers() {
        use axum::{Json, Router, routing::{get, post}};
        let stores = json!({"stores": [
            {"squad": "mysquad", "username": "alice", "base": "https://subtexture.org/mysquad/alice/",
             "folder": "/srv/repos/mysquad/alice", "as_of": {"commit": null, "syncing": false}, "name": null,
             "synced_to": null, "syncing": false, "last_error": null, "open_error": null, "last_sync_ms": 1234, "syncs": 7},
            {"squad": null, "username": null, "base": "https://subtexture.org/", "folder": "/r/plain", "as_of": {"commit": null, "syncing": false},
             "name": null, "synced_to": null, "syncing": false, "last_error": null, "open_error": null, "last_sync_ms": null, "syncs": 0}]});
        let app = Router::new()
            .route("/git-lex/stores", get(move || { let s = stores.clone(); async move { Json(s) } }))
            .route("/git-lex/health", get(|| async { Json(json!({"ok": true, "stores": 2})) }))
            .route("/git-lex/{squad}/{username}/info", get(|| async { Json(json!({"kit": "soul"})) }))
            .route("/git-lex/{squad}/{username}/sync", post(|| async { Json(json!({"squad": "mysquad", "username": "alice", "folder": "/x", "name": null})) }));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });

        let d = Daemon::new(&url, Arc::new(ServiceToken::none()));
        let souls = d.souls().await.unwrap();
        assert_eq!(souls.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(), ["mysquad/alice", "_/plain"]);
        assert_eq!(d.soul_base("mysquad/alice").unwrap(), format!("{url}/git-lex/mysquad/alice"));
        assert!(d.soul_base("_/plain").is_err());
        assert_eq!(d.soul_get("mysquad/alice", "/info").await.unwrap()["kit"], "soul");
        assert_eq!(d.health().await.unwrap()["stores"], 2);
        assert!(d.sync("mysquad/alice").await.is_ok());
    }

    #[test]
    fn reads_a_row_of_the_new_list() {
        // The stack's shape: no genesis, base for root, folder for path.
        let s = parse_souls(json!({"stores": [{"squad": "q", "username": "u", "base": "https://subtexture.org/q/u/",
            "folder": "/r/u", "name": "U", "synced_to": "abc", "as_of": {"commit": "abc", "syncing": false}},
            {"squad": null, "username": null, "base": "https://subtexture.org/", "folder": "/r/plain", "name": null}]})).unwrap();
        assert_eq!((s[0].root.as_deref(), s[0].path.as_str(), s[0].genesis.as_deref()), (Some("https://subtexture.org/q/u/"), "/r/u", None));
        assert_eq!(s[1].squad, None);
    }

    #[test]
    fn a_souls_reply_parses_with_only_the_fields_we_require() {
        let v: Soul = serde_json::from_str(r#"{"genesis":"abc","name":"ALPHA","path":"/x","future_field":7}"#)
            .expect("unknown fields must not fail the parse");
        assert_eq!(v.genesis.as_deref(), Some("abc"));
        assert!(v.synced_to.is_none());
        assert!(v.head.is_none());
    }

    #[test]
    fn genesis_is_hex_only() {
        assert!(valid_part("mysquad01") && valid_part("git-lex-kit-soul") && valid_part("_"));
        assert!(!valid_part("..") && !valid_part("a/b") && !valid_part(""));
    }
}
