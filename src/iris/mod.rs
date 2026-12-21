//! The iris section: what the door to the image models has running, and
//! (once iris offers them) the switches to change it.
//!
//! A thin pass-through. iris's own `/iris/health` already says which models
//! are loaded, which sidecars and percept nodes answer, which capabilities
//! are set up and what each did in the last two hours; the page lays that
//! out. `/iris/controls` is the stack's controls list; until iris serves it
//! the page says so instead of showing an error.
//!
//! Only reads go through here. Changing a control is left out on purpose:
//! it waits for the browser-pass gate the stack agreed for anything that
//! can start rented machines.

use crate::shared::Health;
use crate::shared::identity::{self, ServiceToken};
use axum::{
    Json, Router,
    extract::State,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

pub struct IrisState {
    url: String,
    http: reqwest::Client,
    /// This server's token, sent on every call (crate::shared::identity).
    identity: Arc<ServiceToken>,
}

/// What a read came back as: the body, or iris's status and why.
enum Got {
    Ok(Value),
    No(u16, String),
}

impl IrisState {
    pub fn start(url: &str, identity: Arc<ServiceToken>) -> Arc<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(10))
            .build()
            .expect("http client");
        Arc::new(Self { url: url.trim_end_matches('/').to_string(), http, identity })
    }

    async fn get(&self, path: &str) -> Got {
        let url = format!("{}{path}", self.url);
        let r = match identity::send(&self.identity, "iris", || self.http.get(&url)).await {
            Ok(r) => r,
            Err(e) => return Got::No(502, format!("iris is not answering on {}: {e}", self.url)),
        };
        let status = r.status();
        let body = r.text().await.unwrap_or_default();
        if !status.is_success() {
            let msg = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v.get("error").and_then(Value::as_str).map(String::from))
                .unwrap_or(body);
            return Got::No(status.as_u16(), format!("iris {path}: {status}: {msg}"));
        }
        match serde_json::from_str(&body) {
            Ok(v) => Got::Ok(v),
            Err(e) => Got::No(502, format!("iris {path}: {e}")),
        }
    }

    pub async fn health(&self) -> Health {
        match self.get("/iris/health").await {
            Got::Ok(h) => Health {
                up: true,
                url: self.url.clone(),
                version: h.get("version").and_then(Value::as_str).map(String::from),
                error: None,
            },
            Got::No(_, e) => Health { up: false, url: self.url.clone(), version: None, error: Some(e) },
        }
    }
}

pub fn router(state: Arc<IrisState>) -> Router {
    Router::new().route("/health", get(api_health)).route("/controls", get(api_controls)).with_state(state)
}

type S = State<Arc<IrisState>>;

/// iris's whole health answer, as it gave it.
async fn api_health(State(s): S) -> Response {
    match s.get("/iris/health").await {
        Got::Ok(h) => Json(json!({ "iris": h, "url": s.url, "error": null })).into_response(),
        Got::No(_, e) => Json(json!({ "iris": null, "url": s.url, "error": e })).into_response(),
    }
}

/// iris's controls list. A 404 is an iris that does not offer controls
/// yet, which is news for the page, not an error.
async fn api_controls(State(s): S) -> Response {
    Json(controls_answer(s.get("/iris/controls").await)).into_response()
}

fn controls_answer(got: Got) -> Value {
    match got {
        Got::Ok(v) => {
            // The contract is a list; accept it bare or under "controls".
            let list = if v.is_array() { v } else { v.get("controls").cloned().unwrap_or(Value::Array(vec![])) };
            json!({ "offered": true, "controls": list, "error": null })
        }
        Got::No(404, _) => json!({ "offered": false, "controls": [], "error": null }),
        Got::No(_, e) => json!({ "offered": true, "controls": [], "error": e }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_not_offered_is_not_an_error() {
        let a = controls_answer(Got::No(404, "iris /iris/controls: 404".into()));
        assert_eq!(a["offered"], false);
        assert!(a["error"].is_null());
    }

    #[test]
    fn controls_list_bare_or_wrapped() {
        let bare = controls_answer(Got::Ok(json!([{ "id": "a" }])));
        let wrapped = controls_answer(Got::Ok(json!({ "controls": [{ "id": "a" }] })));
        assert_eq!(bare["controls"], wrapped["controls"]);
        assert_eq!(bare["controls"][0]["id"], "a");
    }

    #[test]
    fn controls_refused_says_why() {
        let a = controls_answer(Got::No(403, "iris /iris/controls: 403 Forbidden: needs iris:read".into()));
        assert_eq!(a["offered"], true);
        assert!(a["error"].as_str().unwrap().contains("403"));
    }
}
