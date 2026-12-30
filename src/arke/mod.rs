//! Arke's machine switches: which server a machine that can run one of
//! several (a GPU box) is running, and the switch to change it.
//!
//! Reads pass Arke's controls list through, cut to the `machine.<name>.use`
//! entries. A change is forwarded to Arke's own route, the one `arke set`
//! uses, with this server's token (crate::shared::identity). Arke accepts it
//! from the machine owner, or from a service whose grant from the owner holds
//! `arke:admin`; on a permissive machine with no token sent, from anyone.
//! Arke says per entry whether this caller may change it (`canChange`), and
//! the page shows that instead of failing on the click.
//!
//! Before forwarding, the request has to come from this page: the browser
//! marks it same-origin, or its Origin names the host it was sent to. That
//! keeps another site open in the same browser from switching a machine. It
//! does not stop a local process, which can send any header it likes; the
//! owner-issued browser pass in the stack's control plan is still to come.
//!
//! A switch waits for the work in hand, stops the old server, starts the new
//! one and waits for it to answer, which can take minutes. Arke answers 202
//! while it runs; the page reads the list again until the entry is ready or
//! failed.

use crate::shared::identity::{self, ServiceToken};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

pub struct ArkeState {
    url: String,
    http: reqwest::Client,
    identity: Arc<ServiceToken>,
}

impl ArkeState {
    pub fn start(url: &str, identity: Arc<ServiceToken>) -> Arc<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(20))
            .build()
            .expect("http client");
        Arc::new(Self { url: url.trim_end_matches('/').to_string(), http, identity })
    }
}

pub fn router(state: Arc<ArkeState>) -> Router {
    Router::new()
        .route("/machines", get(api_machines))
        .route("/controls/{id}", post(api_change))
        .with_state(state)
}

type S = State<Arc<ArkeState>>;

/// The `machine.<name>.use` entries of Arke's controls list, in its order.
async fn api_machines(State(s): S) -> Response {
    let url = format!("{}/arke/controls", s.url);
    let r = match identity::send(&s.identity, "arke", || s.http.get(&url)).await {
        Ok(r) => r,
        Err(e) => return Json(json!({ "machines": [], "error": format!("arke is not answering on {}: {e}", s.url) })).into_response(),
    };
    let status = r.status();
    let body: Value = r.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        return Json(json!({ "machines": [], "error": format!("arke /arke/controls: {status}: {}", why(&body)) })).into_response();
    }
    Json(json!({ "machines": machines(&body), "error": null })).into_response()
}

/// Forward one change to Arke and answer with what Arke answered: the
/// updated entry (200 done, 202 under way) or its refusal.
async fn api_change(State(s): S, Path(id): Path<String>, headers: HeaderMap, body: Bytes) -> Response {
    if !is_machine_use(&id) {
        return refuse(StatusCode::NOT_FOUND, "not-offered", format!("this page only switches machines, not {id}"));
    }
    if !from_this_page(&headers) {
        return refuse(StatusCode::FORBIDDEN, "not-from-this-page", "a change has to come from subtexture-ui's own page".into());
    }
    let url = format!("{}/arke/controls/{id}", s.url);
    let send = || s.http.post(&url).header(header::CONTENT_TYPE, "application/json").body(body.clone());
    let r = match identity::send(&s.identity, "arke", send).await {
        Ok(r) => r,
        Err(e) => return refuse(StatusCode::BAD_GATEWAY, "arke-not-answering", format!("arke is not answering on {}: {e}", s.url)),
    };
    let status = StatusCode::from_u16(r.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let body: Value = r.json().await.unwrap_or(Value::Null);
    (status, Json(body)).into_response()
}

fn refuse(status: StatusCode, code: &str, detail: String) -> Response {
    (status, Json(json!({ "error": code, "detail": detail }))).into_response()
}

fn why(body: &Value) -> String {
    ["detail", "error"]
        .iter()
        .find_map(|k| body.get(*k).and_then(Value::as_str))
        .map(str::to_string)
        .unwrap_or_else(|| "no reason given".into())
}

fn is_machine_use(id: &str) -> bool {
    id.strip_prefix("machine.").and_then(|r| r.strip_suffix(".use")).is_some_and(|name| !name.is_empty())
}

fn machines(body: &Value) -> Vec<Value> {
    let list = body.get("controls").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut out: Vec<Value> =
        list.into_iter().filter(|c| c.get("id").and_then(Value::as_str).is_some_and(is_machine_use)).collect();
    out.sort_by_key(|c| c.get("order").and_then(Value::as_i64).unwrap_or(i64::MAX));
    out
}

/// Whether the request came from this server's own page: the browser says
/// same-origin, or the Origin it sends names the host the request went to.
/// A request with neither (a script, another site's form) is refused.
fn from_this_page(h: &HeaderMap) -> bool {
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok());
    if let Some(site) = get("sec-fetch-site") {
        return site == "same-origin";
    }
    match (get("origin"), get("host")) {
        (Some(o), Some(host)) => o.strip_prefix("http://").or_else(|| o.strip_prefix("https://")) == Some(host),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(*k, HeaderValue::from_static(v));
        }
        h
    }

    #[test]
    fn only_machine_use_controls_are_switched_here() {
        assert!(is_machine_use("machine.gpu-box.use"));
        assert!(!is_machine_use("machine..use"));
        assert!(!is_machine_use("render.active"));
        assert!(!is_machine_use("group.cloud.run"));
    }

    #[test]
    fn a_change_must_come_from_this_page() {
        assert!(from_this_page(&headers(&[("sec-fetch-site", "same-origin")])));
        assert!(!from_this_page(&headers(&[("sec-fetch-site", "cross-site"), ("origin", "http://h:1"), ("host", "h:1")])));
        assert!(from_this_page(&headers(&[("origin", "http://127.0.0.1:8400"), ("host", "127.0.0.1:8400")])));
        assert!(!from_this_page(&headers(&[("origin", "http://elsewhere.test"), ("host", "127.0.0.1:8400")])));
        assert!(!from_this_page(&headers(&[("host", "127.0.0.1:8400")])));
    }

    #[test]
    fn the_list_is_cut_to_machines_in_order() {
        let body = json!({"controls": [
            {"id": "render.active", "order": 1},
            {"id": "machine.b.use", "order": 9},
            {"id": "machine.a.use", "order": 5}]});
        let ids: Vec<_> = machines(&body).iter().map(|c| c["id"].as_str().unwrap().to_string()).collect();
        assert_eq!(ids, ["machine.a.use", "machine.b.use"]);
    }
}
