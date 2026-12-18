//! The horae section: each familiar's render queue, as horaed holds it.
//!
//! horaed answers a store's whole queue in one listing, which on a busy
//! soul runs to tens of megabytes, almost all of it prompts. So this keeps
//! a slim copy of each queue it has been asked about, in memory, and after
//! the first listing asks only for what changed (`?since=`). The page gets
//! counts, everything waiting or running, and the latest finished items;
//! one item's whole record is fetched only when it is opened.
//!
//! Reads need no token while horaed's auth mode is permissive, so none is
//! sent; under enforced mode a store that refuses says so on the page.

use crate::shared::identity::{self, ServiceToken};
use crate::shared::{Health, err};
use axum::{
    Json, Router,
    extract::{Path as AxPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;


/// How long a queue answer is good for before horaed is asked again.
const FRESH: Duration = Duration::from_secs(4);
/// How much of a prompt the lists carry.
const PROMPT_HEAD: usize = 320;
/// How many of each list the page gets.
const WAITING_SHOWN: usize = 200;
const COMPOSE_SHOWN: usize = 60;
const FINISHED_SHOWN: usize = 120;

pub struct HoraeState {
    url: String,
    http: reqwest::Client,
    /// This server's token, sent on every call (crate::shared::identity).
    identity: Arc<ServiceToken>,
    queues: Mutex<HashMap<String, Arc<Mutex<Queue>>>>,
}

#[derive(Default)]
struct Queue {
    items: HashMap<String, Slim>,
    /// horaed's snapshot from the last listing: ask from here next time.
    snapshot: Option<String>,
    asked: Option<Instant>,
    error: Option<String>,
}

/// One queue item, without its payload: what a list row needs.
#[derive(Serialize, Clone)]
struct Slim {
    id: String,
    title: Option<String>,
    process: String,
    origin: Option<String>,
    status: String,
    step: Option<String>,
    priority: i64,
    attempts: i64,
    created: String,
    updated: String,
    claimed_by: Option<String>,
    last_error: Option<String>,
    /// The start of the prompt, when the item has one.
    prompt: Option<String>,
    /// The Pan image set the pictures join.
    set: Option<String>,
    /// How many pictures it asks for.
    count: Option<u64>,
    /// The Pan images it has delivered, as bare ids.
    images: Vec<String>,
}

impl Slim {
    fn from(v: &Value) -> Option<Slim> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(String::from);
        let p = v.get("payload");
        let ps = |k: &str| p.and_then(|p| p.get(k)).and_then(Value::as_str).map(String::from);
        let prompt = ps("prompt").map(|t| {
            if t.chars().count() > PROMPT_HEAD { t.chars().take(PROMPT_HEAD).collect::<String>() + "…" } else { t }
        });
        let images = v
            .get("relatedToId")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .filter_map(|r| r.trim_matches(|c| c == '<' || c == '>').strip_prefix("pan/Image/").map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        Some(Slim {
            id: s("id")?,
            title: s("title"),
            process: s("process").unwrap_or_default(),
            origin: s("origin"),
            status: s("status")?,
            step: s("step"),
            priority: v.get("priority").and_then(Value::as_i64).unwrap_or(1),
            attempts: v.get("attempts").and_then(Value::as_i64).unwrap_or(0),
            created: s("createdDate").unwrap_or_default(),
            updated: s("updatedDate").unwrap_or_default(),
            claimed_by: s("claimedBy"),
            last_error: s("lastError"),
            prompt,
            set: ps("setId"),
            count: p.and_then(|p| p.get("imageCount")).and_then(Value::as_u64),
            images,
        })
    }

    /// Where the item stands, as the page groups it.
    fn lane(&self) -> &'static str {
        match (self.status.as_str(), self.step.as_deref()) {
            ("running", _) => "running",
            ("queued", Some("compose")) => "compose",
            ("queued", _) => "waiting",
            ("completed", _) => "completed",
            ("failed", _) => "failed",
            _ => "cancelled",
        }
    }
}

impl HoraeState {
    pub fn start(url: &str, identity: Arc<ServiceToken>) -> Arc<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(60))
            .build()
            .expect("http client");
        Arc::new(Self { url: url.trim_end_matches('/').to_string(), http, identity, queues: Mutex::new(HashMap::new()) })
    }

    async fn get(&self, path: &str) -> Result<Value, (u16, String)> {
        let url = format!("{}{path}", self.url);
        let r = identity::send(&self.identity, "horaed", || self.http.get(&url))
            .await
            .map_err(|e| (502, format!("horaed is not answering on {}: {e}", self.url)))?;
        let status = r.status();
        if !status.is_success() {
            let body = r.text().await.unwrap_or_default();
            let msg = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v.get("error").and_then(Value::as_str).map(String::from))
                .unwrap_or(body);
            return Err((status.as_u16(), format!("horaed {path}: {status}: {msg}")));
        }
        r.json().await.map_err(|e| (502, format!("horaed {path}: {e}")))
    }

    pub async fn health(&self) -> Health {
        match self.get("/horae/health").await {
            Ok(h) => Health {
                up: true,
                url: self.url.clone(),
                version: h.get("version").and_then(Value::as_str).map(String::from),
                error: None,
            },
            Err((_, e)) => Health { up: false, url: self.url.clone(), version: None, error: Some(e) },
        }
    }

    /// Bring one store's slim copy up to date, unless it was a moment ago.
    async fn refresh(&self, store: &str) -> Arc<Mutex<Queue>> {
        let q = Arc::clone(self.queues.lock().await.entry(store.to_string()).or_default());
        let mut g = q.lock().await;
        if g.asked.is_some_and(|t| t.elapsed() < FRESH) {
            drop(g);
            return q;
        }
        let path = match &g.snapshot {
            Some(s) => format!("/horae/{store}/queue?since={}", s.replace('+', "%2B")),
            None => format!("/horae/{store}/queue"),
        };
        match self.get(&path).await {
            Ok(v) => {
                for it in v.get("items").and_then(Value::as_array).into_iter().flatten() {
                    if let Some(s) = Slim::from(it) {
                        g.items.insert(s.id.clone(), s);
                    }
                }
                if let Some(s) = v.get("snapshot").and_then(Value::as_str) {
                    g.snapshot = Some(s.to_string());
                }
                g.error = None;
            }
            Err((404, _)) => {
                g.items.clear();
                g.snapshot = None;
                g.error = Some("horaed holds no queue for this store".into());
            }
            Err((_, e)) => g.error = Some(e),
        }
        g.asked = Some(Instant::now());
        drop(g);
        q
    }
}

pub fn router(state: Arc<HoraeState>) -> Router {
    Router::new()
        .route("/health", get(api_health))
        .route("/stores/{org}/{store}/queue", get(api_queue))
        .route("/stores/{org}/{store}/item/{id}", get(api_item))
        .with_state(state)
}

type S = State<Arc<HoraeState>>;

fn valid(part: &str) -> bool {
    !part.is_empty() && part.len() <= 64 && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

async fn api_health(State(s): S) -> Response {
    match s.get("/horae/health").await {
        Ok(h) => Json(json!({ "horaed": h, "url": s.url, "error": null })).into_response(),
        Err((_, e)) => Json(json!({ "horaed": null, "url": s.url, "error": e })).into_response(),
    }
}

/// One store's queue, grouped as the page shows it: counts for every lane,
/// what is running, what waits in the order horaed will take it, what
/// waits for a prompt, and the latest finished.
async fn api_queue(State(s): S, AxPath((org, store)): AxPath<(String, String)>) -> Response {
    if !valid(&org) || !valid(&store) {
        return err(StatusCode::BAD_REQUEST, "a store is org/store");
    }
    let key = format!("{org}/{store}");
    let q = s.refresh(&key).await;
    let g = q.lock().await;
    Json(summarize(&key, &g, chrono::Utc::now())).into_response()
}

fn summarize(store: &str, g: &Queue, now: chrono::DateTime<chrono::Utc>) -> Value {
    let mut lanes: HashMap<&str, Vec<&Slim>> = HashMap::new();
    for it in g.items.values() {
        lanes.entry(it.lane()).or_default().push(it);
    }
    let mut take = |k: &str| lanes.remove(k).unwrap_or_default();
    let (mut running, mut waiting, mut compose) = (take("running"), take("waiting"), take("compose"));
    let (completed, failed, cancelled) = (take("completed"), take("failed"), take("cancelled"));
    let counts = json!({
        "running": running.len(),
        "waiting": waiting.len(),
        "compose": compose.len(),
        "completed": completed.len(),
        "failed": failed.len(),
        "cancelled": cancelled.len(),
    });

    // horaed's own order: lower priority first, then the oldest.
    let run_order = |a: &&Slim, b: &&Slim| (a.priority, &a.created).cmp(&(b.priority, &b.created));
    running.sort_by(run_order);
    waiting.sort_by(run_order);
    compose.sort_by(|a, b| a.created.cmp(&b.created));

    // What finished lately, and how much in the last hour and day.
    let age = |t: &str| chrono::DateTime::parse_from_rfc3339(t).ok().map(|t| now.signed_duration_since(t).num_seconds());
    let within = |list: &[&Slim], secs: i64| list.iter().filter(|i| age(&i.updated).is_some_and(|a| a <= secs)).count();
    let done = json!({
        "completed_1h": within(&completed, 3600),
        "completed_24h": within(&completed, 86400),
        "failed_24h": within(&failed, 86400),
    });
    let mut finished: Vec<&Slim> = completed.into_iter().chain(failed).chain(cancelled).collect();
    finished.sort_by(|a, b| b.updated.cmp(&a.updated));
    let oldest_wait = waiting.iter().filter_map(|i| age(&i.created)).max();

    json!({
        "store": store,
        "error": g.error,
        "snapshot": g.snapshot,
        "counts": counts,
        "done": done,
        "oldest_wait_secs": oldest_wait,
        "running": running,
        "waiting": &waiting[..waiting.len().min(WAITING_SHOWN)],
        "compose": &compose[..compose.len().min(COMPOSE_SHOWN)],
        "finished": &finished[..finished.len().min(FINISHED_SHOWN)],
    })
}

/// One item's whole record, prompt and settings included.
async fn api_item(State(s): S, AxPath((org, store, id)): AxPath<(String, String, String)>) -> Response {
    if !valid(&org) || !valid(&store) || !valid(&id) {
        return err(StatusCode::BAD_REQUEST, "a store is org/store, an item a short id");
    }
    match s.get(&format!("/horae/{org}/{store}/queue/{id}")).await {
        Ok(v) => Json(v).into_response(),
        Err((code, e)) => err(StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_GATEWAY), e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, status: &str, step: Option<&str>, priority: i64, created: &str) -> Value {
        let mut v = json!({
            "id": id, "process": "image", "status": status, "priority": priority,
            "attempts": 0, "createdDate": created, "updatedDate": created,
            "payload": { "prompt": "x".repeat(500), "setId": "a-set", "imageCount": 2 },
            "relatedToId": ["pan/Image/abc12345", "copia/Moment/zz"],
        });
        if let Some(s) = step {
            v["step"] = json!(s);
        }
        v
    }

    #[test]
    fn slims_an_item_and_keeps_only_pan_images() {
        let s = Slim::from(&item("a", "completed", None, 1, "2030-01-01T00:00:00Z")).unwrap();
        assert_eq!(s.images, ["abc12345"]);
        assert_eq!(s.set.as_deref(), Some("a-set"));
        assert_eq!(s.count, Some(2));
        assert_eq!(s.lane(), "completed");
        assert_eq!(s.prompt.unwrap().chars().count(), PROMPT_HEAD + 1);
    }

    #[test]
    fn waiting_items_come_in_horaes_order() {
        let mut q = Queue::default();
        for v in [
            item("late-urgent", "queued", Some("render"), 0, "2030-01-01T03:00:00Z"),
            item("early-bulk", "queued", Some("render"), 2, "2030-01-01T01:00:00Z"),
            item("early-urgent", "queued", Some("deliver"), 0, "2030-01-01T02:00:00Z"),
            item("needs-prompt", "queued", Some("compose"), 0, "2030-01-01T00:00:00Z"),
            item("on-it", "running", Some("render"), 1, "2030-01-01T00:00:00Z"),
        ] {
            let s = Slim::from(&v).unwrap();
            q.items.insert(s.id.clone(), s);
        }
        let now = chrono::DateTime::parse_from_rfc3339("2030-01-01T04:00:00Z").unwrap().with_timezone(&chrono::Utc);
        let v = summarize("o/s", &q, now);
        let ids = |k: &str| v[k].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(ids("waiting"), ["early-urgent", "late-urgent", "early-bulk"]);
        assert_eq!(ids("compose"), ["needs-prompt"]);
        assert_eq!(ids("running"), ["on-it"]);
        assert_eq!(v["counts"]["waiting"], 3);
        assert_eq!(v["oldest_wait_secs"], 3 * 3600);
    }
}
