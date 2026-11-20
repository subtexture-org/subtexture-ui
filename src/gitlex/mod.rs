//! The git-lex section: every git-lex repo gitlexd holds, and the whole-repo
//! spiral of each. Ported from git-lex-ui (repolex-ai/git-lex-ui, main at
//! 7954d6e).
//!
//! Everything comes from `gitlexd` over HTTP: the list of souls, their kits,
//! their commits, the spiral's inputs, and syncs. git-lex-ui also read the
//! machine registry, ran git in each repo and read documents off disk; none
//! of that survives here. What gitlexd does not serve yet (a repo's HEAD,
//! a document's text, each commit's changed files) was asked of w4r3z on
//! 2026-11-06, and until it lands the section says so where it would be
//! shown (goodlux, 2026-11-06: what a UI needs from a daemon is built into
//! the daemon).

mod daemon;
mod layout;
mod layout_api;
mod sparql;

use crate::shared::{Health, err};
use axum::{
    Json, Router,
    extract::{Path as AxPath, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use daemon::{Daemon, Soul, valid_part};
use serde::Serialize;
use serde_json::{Value, json};
use sparql::SparqlClient;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;

pub use daemon::DEFAULT_URL;

pub struct GitlexState {
    lexd: Daemon,
    /// Where computed spirals are kept, by repo key and the commit they
    /// were built from.
    cache_dir: PathBuf,
    /// Packed spiral payloads, by repo key, for the companion data route.
    layouts: RwLock<HashMap<String, Arc<Vec<u8>>>>,
    /// What each sync this section asked for is doing, by repo key.
    syncs: RwLock<HashMap<String, SyncState>>,
}

type S = State<Arc<GitlexState>>;

impl GitlexState {
    pub fn start(gitlexd_url: &str, data: PathBuf) -> Arc<Self> {
        Arc::new(GitlexState {
            lexd: Daemon::new(gitlexd_url),
            cache_dir: data.join("layout"),
            layouts: RwLock::new(HashMap::new()),
            syncs: RwLock::new(HashMap::new()),
        })
    }

    pub async fn health(&self) -> Health {
        match self.lexd.health().await {
            Ok(h) => Health {
                up: true,
                url: self.lexd.base().to_string(),
                version: h.get("version").and_then(Value::as_str).map(String::from),
                error: None,
            },
            Err(e) => Health { up: false, url: self.lexd.base().to_string(), version: None, error: Some(e) },
        }
    }
}

/// Every route, relative to where the shell mounts the section
/// (`/api/gitlex`).
pub fn router(state: Arc<GitlexState>) -> Router {
    Router::new()
        .route("/souls", get(api_souls))
        .route("/layout/{org}/{store}", get(api_layout_meta))
        .route("/layout/{org}/{store}/data", get(api_layout_data))
        .route("/sync", get(api_sync_status))
        .route("/sync/{org}/{store}", post(api_sync_start))
        .route("/file/{org}/{store}", get(api_file))
        .route("/souls/{org}/{store}/sparql", get(proxy_sparql).post(proxy_sparql))
        .with_state(state)
}

/// A repo's key out of our own path, `{org}/{store}`: squad and username,
/// or `_` and the folder's name for a repo that has neither.
fn key_of(org: &str, store: &str) -> Result<String, Response> {
    if valid_part(org) && valid_part(store) {
        Ok(format!("{org}/{store}"))
    } else {
        Err(err(StatusCode::BAD_REQUEST, format!("`{org}/{store}` does not name a repo")))
    }
}

fn now_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

// -------------------------------------------------------------------- souls

/// Which kind of repo: the soul kit, some other kit, or none. The kit has two
/// spellings in the wild (`soul` and `repolex-ai/git-lex-kit-soul`), so the
/// trailing segment decides.
#[derive(Serialize)]
#[serde(tag = "family", rename_all = "kebab-case")]
enum Family {
    Soul,
    Kitted { kit: String },
    Plain,
}

fn family(kit: Option<&str>) -> Family {
    match kit.map(|k| k.rsplit('/').next().unwrap_or(k).trim_start_matches("git-lex-kit-")) {
        // Base is the floor every repo stands on, not a kind of repo.
        None | Some("") | Some("base") => Family::Plain,
        Some("soul") => Family::Soul,
        Some(k) => Family::Kitted { kit: k.to_string() },
    }
}

/// How current a soul's graph is, as gitlexd reports it. `current` and
/// `behind` need the repo's HEAD, which gitlexd does not report yet; until
/// it does, a healthy soul reads `synced` with the commit it is built to,
/// and nothing claims it is up to date.
#[derive(Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
enum Graph {
    Current { sha: String },
    Behind { sha: String, commits: Option<u64> },
    Synced { sha: String },
    Syncing { sha: Option<String> },
    Error { message: String },
    Empty,
}

fn graph_of(s: &Soul) -> Graph {
    if let Some(e) = s.open_error.as_ref().or(s.last_error.as_ref()) {
        return Graph::Error { message: e.clone() };
    }
    if s.syncing {
        return Graph::Syncing { sha: s.synced_to.clone() };
    }
    let Some(sha) = s.synced_to.clone() else { return Graph::Empty };
    match &s.head {
        Some(h) if *h == sha => Graph::Current { sha },
        Some(_) => Graph::Behind { sha, commits: s.commits_behind },
        None => Graph::Synced { sha },
    }
}

#[derive(serde::Deserialize, Default)]
struct CountRow {
    n: Option<String>,
    last: Option<String>,
}

/// Every soul gitlexd holds, with its kit and how much history its graph
/// has, newest activity first. Two calls per soul, run together: `/info`
/// and one count over the commits graph.
async fn api_souls(State(s): S) -> Response {
    let souls = match s.lexd.souls().await {
        Ok(v) => v,
        Err(e) => return err(StatusCode::BAD_GATEWAY, e),
    };
    let rows = futures_util::future::join_all(souls.into_iter().map(|soul| {
        let lexd = s.lexd.clone();
        async move {
            // A repo gitlexd cannot be asked about is still listed, with
            // what the list itself says of it and the reason in `error`.
            let base = lexd.soul_base(&soul.key);
            let c = SparqlClient::for_soul(lexd.http().clone(), base.clone().unwrap_or_default());
            let q = "PREFIX g2: <https://repolex.ai/ontology/git-lex/git2/> \
                     SELECT (COUNT(DISTINCT ?c) AS ?n) (MAX(?t) AS ?last) WHERE { \
                     GRAPH <git-lex/NamedGraph/commits> { \
                     ?c g2:ordinalDerived ?o ; g2:committer ?s . ?s g2:xsdDateTimeDerived ?t } }";
            let (info, count) = match base {
                Ok(_) => tokio::join!(lexd.soul_get(&soul.key, "/info"), c.query::<CountRow>(q)),
                Err(ref e) => (Err(e.clone()), Err(e.clone())),
            };
            let info = info.unwrap_or(Value::Null);
            let count = count.ok().and_then(|v| v.into_iter().next()).unwrap_or_default();
            let kit = info.get("kit").and_then(Value::as_str).map(String::from);
            let name = soul
                .name
                .clone()
                .unwrap_or_else(|| soul.path.rsplit('/').next().unwrap_or(&soul.path).to_string());
            json!({
                "id": soul.key,
                "unreachable": base.err(),
                "name": name,
                "path": soul.path,
                "kit": kit,
                "family": family(kit.as_deref()),
                "optional_kits": info.get("optional_kits").cloned().unwrap_or(json!([])),
                "quads": info.get("quads"),
                "graph": graph_of(&soul),
                "synced_to": soul.synced_to,
                "head": soul.head,
                "commits": count.n.and_then(|n| n.parse::<u64>().ok()),
                "last_commit": count.last,
                "last_sync_ms": soul.last_sync_ms,
            })
        }
    }))
    .await;
    let mut rows = rows;
    // Most recent activity first; a soul with no dated commit sinks.
    rows.sort_by(|a, b| {
        let t = |v: &Value| v.get("last_commit").and_then(Value::as_str).and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok());
        t(b).cmp(&t(a))
    });
    Json(json!({ "souls": rows })).into_response()
}

// ------------------------------------------------------------------- layout

/// The soul as gitlexd holds it now, or a reason it cannot be drawn.
async fn soul_for(s: &GitlexState, key: &str) -> Result<Soul, Response> {
    let souls = s.lexd.souls().await.map_err(|e| err(StatusCode::BAD_GATEWAY, e))?;
    souls
        .into_iter()
        .find(|x| x.key == key)
        .ok_or_else(|| err(StatusCode::NOT_FOUND, format!("gitlexd holds no repo called {key}")))
}

/// Build (or reuse) the spiral and return its metadata. The binary payload
/// comes from the companion `/data` route. Cached against the commit the
/// store was built to, so a soul that has not synced since is not laid out
/// twice.
async fn api_layout_meta(State(s): S, AxPath((org, store)): AxPath<(String, String)>) -> Response {
    let key = match key_of(&org, &store) {
        Ok(k) => k,
        Err(r) => return r,
    };
    let soul = match soul_for(&s, &key).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let Some(built_to) = soul.synced_to.clone() else {
        return err(StatusCode::CONFLICT, "this soul has no graph yet — ask gitlexd to sync it");
    };
    let base = match s.lexd.soul_base(&key) {
        Ok(b) => b,
        Err(e) => return err(StatusCode::CONFLICT, e),
    };
    if let Some(c) = layout_api::load(&s.cache_dir, &key, &built_to) {
        s.layouts.write().await.insert(key, Arc::new(c.data));
        return ([(header::CONTENT_TYPE, "application/json"), (header::HeaderName::from_static("x-layout-source"), "cache")], c.meta_json)
            .into_response();
    }
    let commits_behind = soul.commits_behind.map(|n| n as usize);
    let built = match layout_api::build_from_server(s.lexd.http(), &base, &key, soul.root.as_deref().unwrap_or(self::layout::PLAIN_ROOT), &built_to, commits_behind).await {
        Ok(l) => l,
        Err(e) => return err(StatusCode::BAD_GATEWAY, e),
    };
    let meta_json = match layout_api::store(&s.cache_dir, &key, &built_to, &built) {
        Ok(j) => j,
        // A cache we could not write is a slow path, not a failure.
        Err(_) => serde_json::to_string(&built.meta).unwrap_or_default(),
    };
    s.layouts.write().await.insert(key, Arc::new(built.data));
    ([(header::CONTENT_TYPE, "application/json"), (header::HeaderName::from_static("x-layout-source"), "computed")], meta_json)
        .into_response()
}

/// The packed typed arrays: positions, colours, sizes, edge indices. They go
/// straight into GPU buffers, so they travel as bytes and never as JSON.
async fn api_layout_data(State(s): S, AxPath((org, store)): AxPath<(String, String)>) -> Response {
    let found = s.layouts.read().await.get(&format!("{org}/{store}")).map(Arc::clone);
    match found {
        Some(d) => ([(header::CONTENT_TYPE, "application/octet-stream")], (*d).clone()).into_response(),
        None => err(StatusCode::NOT_FOUND, "no layout has been built for this soul yet — request its metadata first"),
    }
}

// --------------------------------------------------------------------- file

#[derive(serde::Deserialize)]
struct FileQuery {
    #[allow(dead_code)]
    path: String,
}

/// A document's text. git-lex-ui read it off disk; this section may not, and
/// gitlexd does not serve file text yet (asked of w4r3z 2026-11-06 as G2).
async fn api_file(AxPath((org, store)): AxPath<(String, String)>, axum::extract::Query(_q): axum::extract::Query<FileQuery>) -> Response {
    if let Err(r) = key_of(&org, &store) {
        return r;
    }
    err(
        StatusCode::NOT_IMPLEMENTED,
        "gitlexd does not serve a document's text yet (requested 2026-11-06); its facts are in the info tab",
    )
}

// --------------------------------------------------------------------- sync

/// The one write this section asks for: a sync, which rebuilds a derived
/// store from commits that already exist. It creates no commits and changes
/// no tracked file. gitlexd syncs on its own within seconds of a commit, so
/// this is the button for when that did not happen.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
enum SyncState {
    Running { started_ms: u128 },
    Done { ms: u128, summary: String },
    Failed { ms: u128, message: String },
}

async fn api_sync_status(State(s): S) -> Response {
    Json(s.syncs.read().await.clone()).into_response()
}

async fn api_sync_start(State(s): S, AxPath((org, store)): AxPath<(String, String)>) -> Response {
    let key = match key_of(&org, &store) {
        Ok(k) => k,
        Err(r) => return r,
    };
    let soul = match soul_for(&s, &key).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    let g = soul.key.clone();
    if matches!(s.syncs.read().await.get(&g), Some(SyncState::Running { .. })) {
        return err(StatusCode::CONFLICT, "already syncing");
    }
    let started = now_ms();
    s.syncs.write().await.insert(g.clone(), SyncState::Running { started_ms: started });
    let st = Arc::clone(&s);
    tokio::spawn(async move {
        let out = st.lexd.sync(&g).await;
        let ms = now_ms().saturating_sub(started);
        let next = match out {
            // A sync that failed inside the daemon still answers 200 with
            // `last_error` set, so a reply that parsed is not by itself a
            // success.
            Ok(soul) => match soul.last_error {
                Some(e) => SyncState::Failed { ms, message: e },
                None => SyncState::Done {
                    ms,
                    summary: format!(
                        "synced to {}",
                        soul.synced_to.as_deref().map(|x| &x[..x.len().min(8)]).unwrap_or("?")
                    ),
                },
            },
            Err(e) => SyncState::Failed { ms, message: e },
        };
        st.syncs.write().await.insert(g, next);
    });
    (StatusCode::ACCEPTED, Json(json!({ "ok": true }))).into_response()
}

// -------------------------------------------------------------------- proxy

/// Pass a SPARQL query through to one soul on gitlexd. Read queries only:
/// gitlexd's SPARQL endpoint takes no updates.
async fn proxy_sparql(State(s): S, AxPath((org, store)): AxPath<(String, String)>, headers: HeaderMap, body: axum::body::Bytes) -> Response {
    let key = match key_of(&org, &store) {
        Ok(k) => k,
        Err(r) => return r,
    };
    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/sparql-query")
        .to_string();
    // After a restart of this server the page may ask before any list of
    // souls has been read; read one so the address is in the right shape.
    if !s.lexd.has_looked() {
        let _ = s.lexd.souls().await;
    }
    let base = match s.lexd.soul_base(&key) {
        Ok(b) => b,
        Err(e) => return err(StatusCode::CONFLICT, e),
    };
    let r = s
        .lexd
        .http()
        .post(format!("{base}/sparql"))
        .header("content-type", ct)
        .header("accept", "application/sparql-results+json")
        .body(body)
        .send()
        .await;
    match r {
        Ok(r) => {
            let status = StatusCode::from_u16(r.status().as_u16()).unwrap_or(StatusCode::OK);
            let ct = r
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("application/json")
                .to_string();
            match r.bytes().await {
                Ok(b) => (status, [(header::CONTENT_TYPE, ct)], b).into_response(),
                Err(e) => err(StatusCode::BAD_GATEWAY, format!("gitlexd's reply was cut off: {e}")),
            }
        }
        Err(e) => err(StatusCode::BAD_GATEWAY, format!("gitlexd: {e}")),
    }
}
