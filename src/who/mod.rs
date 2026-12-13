//! Who is on screen: the list of familiars and shared stores the shell's
//! sidebar shows, so one choice carries from app to app.
//!
//! Read from syrinx alone: `/syrinx/stores` names every store each daemon
//! holds, keyed `org/store`, with which apps hold it; git-lex's `/info`,
//! passed through syrinx, says which kit each repo uses. A repo on the soul
//! kit is a familiar; everything else (a squad repo, a commonplace, a Pan
//! store with no soul) is a shared store.
//!
//! The list changes rarely, so it is kept for a minute and asked again
//! after that; a failed ask keeps the last good list and says why.

use axum::{Json, Router, extract::State, response::IntoResponse, routing::get};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub const DEFAULT_URL: &str = "http://127.0.0.1:7405";
const KEEP: Duration = Duration::from_secs(60);

pub struct WhoState {
    url: String,
    http: reqwest::Client,
    cache: Mutex<Option<(Instant, Vec<Entry>)>>,
}

/// One row of the sidebar.
#[derive(Serialize, Clone)]
pub struct Entry {
    /// `org/store`: the key every app uses for this store.
    id: String,
    org: String,
    store: String,
    /// `familiar` for a repo on the soul kit, `store` for everything else.
    kind: &'static str,
    /// The apps that hold this store: git-lex, pan, ravel, horae, punctum.
    apps: Vec<String>,
    kit: Option<String>,
}

#[derive(Deserialize)]
struct Row {
    org: String,
    store: String,
    #[serde(default)]
    apps: Vec<String>,
}

impl WhoState {
    pub fn start(url: &str) -> Arc<Self> {
        let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().expect("http client");
        Arc::new(Self { url: url.trim_end_matches('/').to_string(), http, cache: Mutex::new(None) })
    }

    async fn get(&self, path: &str) -> Result<Value, String> {
        let r = self.http.get(format!("{}{path}", self.url)).send().await.map_err(|e| format!("syrinx at {} is not answering: {e}", self.url))?;
        if !r.status().is_success() {
            return Err(format!("syrinx {path}: {}", r.status()));
        }
        r.json().await.map_err(|e| format!("syrinx {path}: {e}"))
    }

    async fn fetch(&self) -> Result<Vec<Entry>, String> {
        let rows: Vec<Row> = serde_json::from_value(self.get("/syrinx/stores").await?).map_err(|e| format!("syrinx /syrinx/stores: {e}"))?;
        let mut out: Vec<Entry> = futures_util::future::join_all(rows.into_iter().map(|r| async move {
            let info = if r.apps.iter().any(|a| a == "git-lex") {
                self.get(&format!("/git-lex/{}/{}/info", r.org, r.store)).await.ok()
            } else {
                None
            };
            let kit = info.as_ref().and_then(|i| i.get("kit")).and_then(Value::as_str).map(String::from);
            Entry {
                id: format!("{}/{}", r.org, r.store),
                kind: if is_soul(kit.as_deref()) { "familiar" } else { "store" },
                org: r.org,
                store: r.store,
                apps: r.apps,
                kit,
            }
        }))
        .await;
        out.sort_by(|a, b| (a.org.to_lowercase(), a.store.to_lowercase()).cmp(&(b.org.to_lowercase(), b.store.to_lowercase())));
        Ok(out)
    }
}

/// The soul kit, however the repo names it: `soul` or `org/git-lex-kit-soul`.
fn is_soul(kit: Option<&str>) -> bool {
    kit.map(|k| k.rsplit('/').next().unwrap_or(k).trim_start_matches("git-lex-kit-") == "soul").unwrap_or(false)
}

async fn api_who(State(s): State<Arc<WhoState>>) -> impl IntoResponse {
    let mut c = s.cache.lock().await;
    if let Some((at, list)) = c.as_ref() {
        if at.elapsed() < KEEP {
            return Json(serde_json::json!({ "entries": list, "error": null }));
        }
    }
    match s.fetch().await {
        Ok(list) => {
            *c = Some((Instant::now(), list.clone()));
            Json(serde_json::json!({ "entries": list, "error": null }))
        }
        Err(e) => {
            let old = c.as_ref().map(|(_, l)| l.clone()).unwrap_or_default();
            Json(serde_json::json!({ "entries": old, "error": e }))
        }
    }
}

pub fn router(s: Arc<WhoState>) -> Router {
    Router::new().route("/", get(api_who)).with_state(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_soul_kit_is_known_by_either_name() {
        assert!(is_soul(Some("soul")));
        assert!(is_soul(Some("some-org/git-lex-kit-soul")));
        assert!(!is_soul(Some("some-org/git-lex-kit-squad")));
        assert!(!is_soul(None));
    }
}
