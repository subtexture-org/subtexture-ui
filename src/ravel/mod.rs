//! The ravel section: every soul's memory, as raveld keeps it. Ported from
//! ravel-ui (repolex-ai/ravel-ui, main at 6b08556).
//!
//! The data comes from `raveld`, the one ravel daemon, which holds every
//! soul's transcript store and memory index and answers for each by its short
//! id. This section only ever asks raveld to READ; see `raveld.rs` for why
//! that is enforced here rather than trusted. It talks to nothing else.

mod raveld;
mod tree;

use crate::shared::{Health, err};
use axum::{
    Json, Router,
    extract::{Path as AxPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use raveld::{MEMORY_GRAPH, RAVEL, Raveld, sparql_string, valid_id, valid_store};
use serde_json::{Value, json};
use std::sync::Arc;


pub struct RavelState {
    raveld: Raveld,
}

type S = State<Arc<RavelState>>;

impl RavelState {
    pub fn start(raveld_url: &str, identity: Arc<crate::shared::identity::ServiceToken>) -> Arc<Self> {
        Arc::new(RavelState { raveld: Raveld::new(raveld_url, identity) })
    }

    pub async fn health(&self) -> Health {
        match self.raveld.get("/health").await {
            Ok(h) => Health {
                up: true,
                url: self.raveld.port_url().to_string(),
                version: h.get("version").and_then(Value::as_str).map(String::from),
                error: None,
            },
            Err(e) => Health { up: false, url: self.raveld.port_url().to_string(), version: None, error: Some(e) },
        }
    }
}

/// Every route, relative to where the shell mounts the section
/// (`/api/ravel`).
pub fn router(state: Arc<RavelState>) -> Router {
    Router::new()
        .route("/health", get(api_health))
        .route("/souls", get(api_souls))
        .route("/souls/{org}/{store}/stats", get(api_stats))
        .route("/souls/{org}/{store}/tree", get(api_tree))
        .route("/souls/{org}/{store}/node/{node}", get(api_node))
        .route("/souls/{org}/{store}/search", get(api_search))
        .route("/souls/{org}/{store}/wake", get(api_wake))
        .with_state(state)
}

fn bad_gateway(msg: String) -> Response {
    err(StatusCode::BAD_GATEWAY, msg)
}

/// A soul as raveld names it: `{org}/{store}`, from a row of /ravel/stores.
/// A soul with no squad and username yet has neither; it is still listed,
/// as `_/{folder name}`, and `named` says raveld cannot be asked about it.
fn store_of(soul: &Value) -> String {
    let part = |k: &str| soul.get(k).and_then(Value::as_str).unwrap_or_default();
    if named(soul) {
        format!("{}/{}", part("org"), part("store"))
    } else {
        format!("_/{}", folder_of(soul).trim_end_matches('/').rsplit('/').next().unwrap_or_default())
    }
}

/// Where the soul's repository is on disk. raveld calls it `folder`; an
/// older raveld called it `path`, and is still read.
fn folder_of(soul: &Value) -> &str {
    ["folder", "path"].iter().find_map(|k| soul.get(*k).and_then(Value::as_str)).unwrap_or_default()
}

/// The soul's name on screen: its folder's last part, or its store when
/// raveld leaves the folder out (it does for other people's souls when its
/// auth is enforced).
fn shown_name(soul: &Value) -> String {
    let folder = folder_of(soul).trim_end_matches('/');
    match folder.rsplit('/').next() {
        Some(n) if !n.is_empty() => n.to_string(),
        _ => soul.get("store").and_then(Value::as_str).unwrap_or_default().to_string(),
    }
}

fn named(soul: &Value) -> bool {
    ["org", "store"].iter().all(|k| soul.get(*k).and_then(Value::as_str).is_some_and(|v| !v.is_empty()))
}

const UNNAMED: &str = "raveld cannot be asked about this soul: it has no squad and username yet";

fn check_store(id: &str) -> Result<(), Response> {
    if valid_store(id) { Ok(()) } else { Err(err(StatusCode::BAD_REQUEST, format!("`{id}` is not a soul; a soul is org/store"))) }
}

fn check(id: &str) -> Result<(), Response> {
    if valid_id(id) { Ok(()) } else { Err(err(StatusCode::BAD_REQUEST, format!("`{id}` is not an id"))) }
}

// --------------------------------------------------------------------- api

/// The daemon's own health, passed through, or the reason it cannot be had.
/// Asked fresh every time: a page left open for an hour must find out its
/// feed died.
async fn api_health(State(s): S) -> Response {
    match s.raveld.get("/health").await {
        Ok(mut h) => {
            // raveld's health includes the memory index's API spend. That is
            // not this page's business, so it never reaches the browser.
            if let Some(o) = h.as_object_mut() {
                o.remove("memory");
            }
            Json(json!({ "raveld": h, "raveld_url": s.raveld.port_url() })).into_response()
        }
        Err(e) => Json(json!({ "raveld": null, "raveld_url": s.raveld.port_url(), "error": e })).into_response(),
    }
}

/// Every soul raveld holds, with what its memory index contains.
///
/// The counts come from one aggregate query per soul, run together. They are
/// reported as `null`, not zero, when the query fails: a soul whose store
/// cannot be read and a soul with nothing indexed yet are different answers.
async fn api_souls(State(s): S) -> Response {
    let list = match s.raveld.get("/stores").await {
        Ok(v) => v,
        Err(e) => return bad_gateway(e),
    };
    let Some(souls) = list.as_array() else {
        return bad_gateway("raveld's /ravel/stores is not a list".into());
    };
    let q = format!(
        "PREFIX r: <{RAVEL}>
         SELECT (SUM(IF(?l = 0, 1, 0)) AS ?memories) (SUM(IF(?l > 0, 1, 0)) AS ?summaries)
                (MIN(?ws) AS ?first) (MAX(?we) AS ?last)
         WHERE {{ GRAPH <{MEMORY_GRAPH}> {{ ?m r:memoryLevel ?l ; r:windowStart ?ws ; r:windowEnd ?we }} }}"
    );
    let jobs = souls.iter().map(|soul| {
        let id = store_of(soul);
        let named = named(soul);
        let q = q.clone();
        let rv = s.raveld.clone();
        async move {
            if !named {
                return Err(UNNAMED.to_string());
            }
            if !valid_store(&id) {
                return Err("unusable id".to_string());
            }
            rv.select(&id, &q).await.map(|rows| rows.into_iter().next().unwrap_or_default())
        }
    });
    // How far the memory index has got through each soul's turns. Asked
    // alongside the counts: an index that has read most of a soul and one
    // that has read all of it draw the same tree and mean different things.
    let progress = souls.iter().map(|soul| {
        let id = store_of(soul);
        let named = named(soul);
        let rv = s.raveld.clone();
        async move {
            if !named || !valid_store(&id) {
                return Value::Null;
            }
            rv.get(&format!("/{id}/memory-progress")).await.unwrap_or(Value::Null)
        }
    });
    let (counts, progress) =
        tokio::join!(futures_util::future::join_all(jobs), futures_util::future::join_all(progress));
    let out: Vec<Value> = souls
        .iter()
        .zip(counts)
        .zip(progress)
        .map(|((soul, c), progress)| {
            let path = folder_of(soul);
            let name = shown_name(soul);
            let num = |row: &serde_json::Map<String, Value>, k: &str| {
                row.get(k).and_then(Value::as_str).and_then(|v| v.parse::<u64>().ok()).or(Some(0))
            };
            let (memories, summaries, first, last, index_error) = match &c {
                Ok(row) => (
                    num(row, "memories"),
                    num(row, "summaries"),
                    row.get("first").cloned().unwrap_or(Value::Null),
                    row.get("last").cloned().unwrap_or(Value::Null),
                    Value::Null,
                ),
                Err(e) => (None, None, Value::Null, Value::Null, Value::from(e.clone())),
            };
            json!({
                "id": store_of(soul),
                "name": name,
                "path": path,
                "last_sync": soul.get("last_sync"),
                "last_error": soul.get("last_error"),
                "memories": memories,
                "summaries": summaries,
                "first": first,
                "last": last,
                "index_error": index_error,
                "progress": progress,
            })
        })
        .collect();
    Json(out).into_response()
}

async fn api_stats(State(s): S, AxPath((org, store)): AxPath<(String, String)>) -> Response {
    let id = format!("{org}/{store}");
    if let Err(r) = check_store(&id) {
        return r;
    }
    match s.raveld.get(&format!("/{id}/stats")).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => bad_gateway(e),
    }
}

/// The whole memory tree of one soul, packed by column. See `tree.rs`.
async fn api_tree(State(s): S, AxPath((org, store)): AxPath<(String, String)>) -> Response {
    let id = format!("{org}/{store}");
    if let Err(r) = check_store(&id) {
        return r;
    }
    let shape = format!(
        "PREFIX r: <{RAVEL}>
         SELECT ?id ?l ?ws ?we WHERE {{ GRAPH <{MEMORY_GRAPH}> {{
             ?m r:memoryId ?id ; r:memoryLevel ?l ; r:windowStart ?ws ; r:windowEnd ?we }} }}"
    );
    // Summaries carry their text up front, so hovering the upper levels needs
    // no round trip. Single memories do not: on a large soul that would be 34,000
    // texts shipped to draw a picture of their timing.
    let texts = format!(
        "PREFIX r: <{RAVEL}>
         SELECT ?id ?t WHERE {{ GRAPH <{MEMORY_GRAPH}> {{
             ?m r:memoryId ?id ; r:memoryLevel ?l ; r:memoryText ?t FILTER(?l > 0) }} }}"
    );
    let (shape, texts) = tokio::join!(s.raveld.select(&id, &shape), s.raveld.select(&id, &texts));
    let shape = match shape {
        Ok(r) => r,
        Err(e) => return bad_gateway(e),
    };
    let texts = texts.unwrap_or_default();
    match tree::pack(&id, shape, texts) {
        Ok(t) => Json(t).into_response(),
        Err(e) => bad_gateway(e),
    }
}

/// One node: its own text and window, plus raveld's opening of it — the
/// children of a window, or the source turns of a memory.
async fn api_node(State(s): S, AxPath((org, store, node)): AxPath<(String, String, String)>) -> Response {
    let id = format!("{org}/{store}");
    if let Err(r) = check_store(&id).and(check(&node)) {
        return r;
    }
    let me = format!(
        "PREFIX r: <{RAVEL}>
         SELECT ?l ?ws ?we ?t ?model WHERE {{ GRAPH <{MEMORY_GRAPH}> {{
             ?m r:memoryId {lit} ; r:memoryLevel ?l ; r:windowStart ?ws ; r:windowEnd ?we .
             OPTIONAL {{ ?m r:memoryText ?t }} OPTIONAL {{ ?m r:memoryModel ?model }} }} }} LIMIT 1",
        lit = sparql_string(&node)
    );
    let open_path = format!("/{id}/memory/{node}");
    let (me, open) = tokio::join!(s.raveld.select(&id, &me), s.raveld.get(&open_path));
    let me = match me {
        Ok(rows) => rows.into_iter().next(),
        Err(e) => return bad_gateway(e),
    };
    let Some(me) = me else {
        return err(StatusCode::NOT_FOUND, format!("no memory or summary `{node}` in {id}"));
    };
    Json(json!({
        "id": node,
        "level": me.get("l").and_then(Value::as_str).and_then(|v| v.parse::<u32>().ok()),
        "from": me.get("ws"),
        "to": me.get("we"),
        "text": me.get("t"),
        "model": me.get("model"),
        // raveld's own answer, or the reason it had none. A window that has
        // not been summarized yet still opens to its children.
        "open": open.unwrap_or_else(|e| json!({ "error": e })),
    }))
    .into_response()
}

/// What the soul wakes up with: raveld's own startup view, the same lines
/// `ravel memory` prints. Fine detail near now, coarser summaries further
/// back. Passed through unchanged except for a size count, so the page shows
/// the view the soul actually gets and not a reconstruction of it.
async fn api_wake(State(s): S, AxPath((org, store)): AxPath<(String, String)>) -> Response {
    let id = format!("{org}/{store}");
    if let Err(r) = check_store(&id) {
        return r;
    }
    match s.raveld.get(&format!("/{id}/memory")).await {
        Ok(mut v) => {
            let chars: usize = v
                .get("lines")
                .and_then(Value::as_array)
                .map(|ls| ls.iter().filter_map(|l| l.get("text").and_then(Value::as_str)).map(|t| t.chars().count()).sum())
                .unwrap_or(0);
            if let Some(o) = v.as_object_mut() {
                o.insert("chars".into(), Value::from(chars));
            }
            Json(v).into_response()
        }
        Err(e) => bad_gateway(e),
    }
}

#[derive(serde::Deserialize)]
struct SearchQuery {
    q: String,
}

/// Memories and summaries whose text contains the words, oldest first.
async fn api_search(State(s): S, AxPath((org, store)): AxPath<(String, String)>, Query(q): Query<SearchQuery>) -> Response {
    let id = format!("{org}/{store}");
    if let Err(r) = check_store(&id) {
        return r;
    }
    let needle = q.q.trim().to_lowercase();
    if needle.len() < 2 {
        return Json(json!({ "query": needle, "hits": [], "truncated": false })).into_response();
    }
    const LIMIT: usize = 400;
    let query = format!(
        "PREFIX r: <{RAVEL}>
         SELECT ?id ?l ?ws ?t WHERE {{ GRAPH <{MEMORY_GRAPH}> {{
             ?m r:memoryId ?id ; r:memoryLevel ?l ; r:windowStart ?ws ; r:memoryText ?t
             FILTER(CONTAINS(LCASE(?t), {lit})) }} }}
         ORDER BY ?ws ?l LIMIT {cap}",
        lit = sparql_string(&needle),
        cap = LIMIT + 1
    );
    match s.raveld.select(&id, &query).await {
        Ok(mut rows) => {
            // One extra row asked for, so "exactly the limit" and "more than
            // the limit" are told apart instead of both reading as complete.
            let truncated = rows.len() > LIMIT;
            rows.truncate(LIMIT);
            let hits: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    json!({
                        "id": r.get("id"),
                        "level": r.get("l").and_then(Value::as_str).and_then(|v| v.parse::<u32>().ok()),
                        "from": r.get("ws"),
                        "text": r.get("t"),
                    })
                })
                .collect();
            Json(json!({ "query": needle, "hits": hits, "truncated": truncated })).into_response()
        }
        Err(e) => bad_gateway(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_without_a_folder_is_keyed_and_shown_by_its_store() {
        let hidden = json!({"org": "q", "store": "u", "base": "https://subtexture.org/q/u/", "graphs": []});
        assert_eq!(store_of(&hidden), "q/u");
        assert_eq!(shown_name(&hidden), "u");
        let unnamed = json!({"org": null, "store": null, "folder": "/r/plain/", "names_error": "no squad"});
        assert_eq!(store_of(&unnamed), "_/plain");
        assert_eq!(shown_name(&unnamed), "plain");
        let old = json!({"org": "q", "store": "u", "path": "/r/w"});
        assert_eq!(shown_name(&old), "w");
    }
}
