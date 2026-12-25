//! The punctum section: judging pictures, two at a time, into a judge's
//! Punctum store.
//!
//! Every screen comes from punctumd (`/queue`), and every choice goes back
//! to it (`/trials`), on one AXIS, the question being asked. A picture that
//! should not be judged at all is REJECTED (`/reject`): punctumd marks it
//! rejected in its Pan store and hands back a clean screen to show instead.
//!
//! The JUDGE is whose taste is being mapped: the punctumd store every trial
//! goes to, named with `--punctum-judge org/store`. With none named,
//! punctumd's only store is the judge; with several there is nothing to
//! choose by, and the page says what to pass. The familiar on screen only
//! says whose pictures are shown (`panStore`).
//!
//! This talks only to punctumd. The pictures and the list of sets come from
//! the Pan section's own routes, by address, as any page could load them.

use crate::shared::identity::ServiceToken;
use crate::shared::{Health, err};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;


pub struct PunctumState {
    url: String,
    http: reqwest::Client,
    /// The judge named at startup, if one was.
    named: Option<String>,
    /// The judge found by asking punctumd, once it has answered.
    found: Mutex<Option<String>>,
    identity: Arc<ServiceToken>,
}

impl PunctumState {
    pub fn start(url: &str, judge: Option<String>, identity: Arc<ServiceToken>) -> Arc<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(60))
            .build()
            .expect("http client");
        if let Some(j) = &judge {
            if !valid_store(j) {
                eprintln!("subtexture-ui: --punctum-judge must be org/store, got {j:?}; judging is off");
            }
        }
        Arc::new(PunctumState {
            url: url.trim_end_matches('/').to_string(),
            http,
            named: judge.filter(|j| valid_store(j)),
            found: Mutex::new(None),
            identity,
        })
    }

    /// Send with this server's token when there is one. A token punctumd
    /// cannot verify is asked for once more; refused again, the request goes
    /// without one, so a missing grant never fails a call that needs none.
    async fn send(&self, build: impl Fn() -> reqwest::RequestBuilder) -> Result<reqwest::Response, reqwest::Error> {
        let token = self.identity.get().await;
        let with = |rb: reqwest::RequestBuilder, t: Option<&str>| match t {
            Some(t) => rb.bearer_auth(t),
            None => rb,
        };
        let r = with(build(), token.as_deref()).send().await?;
        if r.status() != reqwest::StatusCode::UNAUTHORIZED || token.is_none() {
            return Ok(r);
        }
        let Some(again) = self.identity.refused().await else {
            return build().send().await;
        };
        let r = with(build(), Some(&again)).send().await?;
        if r.status() != reqwest::StatusCode::UNAUTHORIZED {
            return Ok(r);
        }
        let why = r.headers().get(reqwest::header::WWW_AUTHENTICATE).and_then(|v| v.to_str().ok()).unwrap_or("401").to_string();
        self.identity.distrust(format!("punctumd refused this server's token: {why}")).await;
        build().send().await
    }

    async fn get(&self, path: &str) -> Result<(u16, Value), String> {
        let url = format!("{}{path}", self.url);
        let r = self.send(|| self.http.get(&url)).await.map_err(|e| format!("punctumd is not answering at {}: {e}", self.url))?;
        let code = r.status().as_u16();
        Ok((code, r.json::<Value>().await.unwrap_or(Value::Null)))
    }

    async fn post(&self, path: &str, body: &Value) -> Result<(u16, Value), String> {
        let url = format!("{}{path}", self.url);
        let r = self.send(|| self.http.post(&url).json(body)).await.map_err(|e| format!("punctumd is not answering at {}: {e}", self.url))?;
        let code = r.status().as_u16();
        Ok((code, r.json::<Value>().await.unwrap_or(Value::Null)))
    }

    pub async fn health(&self) -> Health {
        match self.get("/punctum/health").await {
            Ok((c, h)) if c < 300 => Health {
                up: true,
                url: self.url.clone(),
                version: h.get("version").and_then(Value::as_str).map(String::from),
                error: None,
            },
            Ok((c, _)) => Health { up: false, url: self.url.clone(), version: None, error: Some(format!("/punctum/health answered {c}")) },
            Err(e) => Health { up: false, url: self.url.clone(), version: None, error: Some(e) },
        }
    }

    /// The judge's store, or why there is none.
    async fn judge(&self) -> Result<String, String> {
        if let Some(j) = &self.named {
            return Ok(j.clone());
        }
        if let Some(j) = self.found.lock().await.clone() {
            return Ok(j);
        }
        let listed = match self.get("/punctum/stores").await {
            Ok((200, Value::Array(rows))) => Ok(rows
                .iter()
                .filter_map(|r| Some(format!("{}/{}", r.get("org")?.as_str()?, r.get("store")?.as_str()?)))
                .filter(|id| valid_store(id))
                .collect()),
            Ok((c, _)) => Err(format!("punctumd's /punctum/stores answered {c}")),
            Err(e) => Err(e),
        };
        let j = pick_judge(listed)?;
        *self.found.lock().await = Some(j.clone());
        Ok(j)
    }
}

/// With no judge named, punctumd's only store is the judge. With several,
/// or none, there is nothing to choose by, and the reply says what to pass.
fn pick_judge(listed: Result<Vec<String>, String>) -> Result<String, String> {
    let mut stores = listed?;
    stores.sort();
    match stores.len() {
        1 => Ok(stores.remove(0)),
        0 => Err("punctumd serves no stores yet; start subtexture-ui with --punctum-judge org/store".into()),
        n => Err(format!("punctumd serves {n} stores, so whose choices these are is not known; start subtexture-ui with --punctum-judge org/store")),
    }
}

pub fn router(state: Arc<PunctumState>) -> Router {
    Router::new()
        .route("/health", get(api_health))
        .route("/axes", get(api_axes))
        .route("/queue", get(api_queue))
        .route("/trials", post(api_trials))
        .route("/reject", post(api_reject))
        .with_state(state)
}

type S = State<Arc<PunctumState>>;

/// Both halves of "org/store" must be plain names: they go into URLs.
fn valid_store(s: &str) -> bool {
    s.split_once('/').is_some_and(|(o, n)| valid_part(o) && valid_part(n))
}

fn valid_part(p: &str) -> bool {
    !p.is_empty() && p.len() <= 128 && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

fn gateway(msg: impl Into<String>) -> Response {
    err(StatusCode::BAD_GATEWAY, msg)
}

fn bad(msg: impl Into<String>) -> Response {
    err(StatusCode::BAD_REQUEST, msg)
}

/// punctumd up, the judge, and whether a screen can be had for that judge.
async fn api_health(State(s): S) -> Response {
    let (h, judge) = tokio::join!(s.health(), s.judge());
    let queue = match &judge {
        Ok(j) => matches!(s.get(&format!("/punctum/{j}/queue?format=duel&limit=1")).await, Ok((c, _)) if c < 300),
        Err(_) => false,
    };
    Json(json!({
        "punctumd": h,
        "judge": judge.as_ref().ok(),
        "judgeError": judge.as_ref().err(),
        "queue": queue,
        "identity": { "sending": s.identity.why_not().await.is_none() },
    }))
    .into_response()
}

/// The questions a picture can be judged on, each with its prompt and how
/// many trials it has.
async fn api_axes(State(s): S) -> Response {
    let j = match s.judge().await {
        Ok(j) => j,
        Err(e) => return err(StatusCode::SERVICE_UNAVAILABLE, e),
    };
    match s.get(&format!("/punctum/{j}/axes")).await {
        Ok((200, v)) => Json(v).into_response(),
        Ok((c, _)) => gateway(format!("punctumd's /axes answered {c}")),
        Err(e) => gateway(e),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueQ {
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    axis: Option<String>,
    #[serde(default)]
    pan_store: Option<String>,
    #[serde(default)]
    set_id: Option<String>,
    /// Comma-separated media ids to leave out: pictures the page already
    /// holds, has just shown, or has rejected.
    #[serde(default)]
    exclude_ids: Option<String>,
}

/// Every screen is two pictures side by side.
const PER_SLATE: usize = 2;

/// The media id inside a Pan image address: `.../pan/Image/<id>`.
fn media_id(iri: &str) -> Option<&str> {
    let t = iri.trim_start_matches('<').trim_end_matches('>');
    let at = t.rfind("pan/Image/")?;
    if at > 0 && !t[..at].ends_with('/') {
        return None;
    }
    let id = &t[at + "pan/Image/".len()..];
    valid_part(id).then_some(id)
}

/// The Pan store inside a full image address,
/// `https://subtexture.org/<org>/<name>/pan/Image/<id>`, so the page can name
/// it when it asks for the picture. A short address carries none.
fn media_store(iri: &str) -> Option<String> {
    let t = iri.trim_start_matches('<').trim_end_matches('>');
    let head = t[..t.rfind("/pan/Image/")?].trim_end_matches('/');
    let mut parts = head.rsplitn(3, '/');
    let (name, org) = (parts.next()?, parts.next()?);
    parts.next()?;
    let store = format!("{org}/{name}");
    valid_store(&store).then_some(store)
}

/// A set address goes into a query string as is, less what would end it.
fn escape_query(s: &str) -> String {
    s.replace('%', "%25").replace('&', "%26").replace('#', "%23").replace('?', "%3F").replace('+', "%2B").replace(' ', "%20")
}

async fn api_queue(State(s): S, Query(q): Query<QueueQ>) -> Response {
    let j = match s.judge().await {
        Ok(j) => j,
        Err(e) => return err(StatusCode::SERVICE_UNAVAILABLE, e),
    };
    let limit = q.limit.unwrap_or(20).clamp(1, 50);
    let mut path = format!("/punctum/{j}/queue?format=duel&limit={limit}");
    if let Some(a) = &q.axis {
        if !valid_part(a) {
            return bad("axis must be an axis slug");
        }
        path.push_str(&format!("&axis={a}"));
    }
    if let Some(p) = &q.pan_store {
        if !valid_store(p) {
            return bad("panStore must be org/store");
        }
        path.push_str(&format!("&panStore={p}"));
    }
    if let Some(set) = &q.set_id {
        path.push_str("&setId=");
        path.push_str(&escape_query(set));
    }
    if let Some(ex) = &q.exclude_ids {
        let ids: Vec<&str> = ex.split(',').filter(|id| valid_part(id)).take(300).collect();
        if !ids.is_empty() {
            path.push_str("&excludeIds=");
            path.push_str(&ids.join(","));
        }
    }
    // An empty list is an answer: punctumd has nothing left to show.
    match s.get(&path).await {
        Ok((200, v)) => {
            let rows = v.get("slates").cloned().unwrap_or(v);
            Json(json!({ "slates": normalise(&rows) })).into_response()
        }
        Ok((c, _)) => gateway(format!("punctumd's /queue answered {c}")),
        Err(e) => gateway(e),
    }
}

/// punctumd's screens, cut down to what the page needs. A screen without
/// exactly two pictures, or whose image address has no media id in it, is
/// dropped rather than half-shown.
fn normalise(rows: &Value) -> Vec<Value> {
    let Some(rows) = rows.as_array() else { return vec![] };
    rows.iter()
        .filter_map(|s| {
            let cands = s.get("candidates")?.as_array()?;
            if cands.len() != PER_SLATE {
                return None;
            }
            let mut out = Vec::new();
            for (i, c) in cands.iter().enumerate() {
                let image = c.get("imageId")?.as_str()?;
                out.push(json!({
                    "imageId": image.trim_start_matches('<').trim_end_matches('>'),
                    "mediaId": media_id(image)?,
                    "mediaStore": media_store(image),
                    "slotIndex": c.get("slotIndex").and_then(Value::as_u64).unwrap_or(i as u64),
                    "priorScore": c.get("priorScore").cloned().unwrap_or(Value::Null),
                }));
            }
            out.sort_by_key(|c| c["slotIndex"].as_u64());
            Some(json!({
                "samplingStrategy": s.get("samplingStrategy").cloned().unwrap_or(Value::Null),
                "stimulusId": s.get("stimulusId").cloned().unwrap_or(Value::Null),
                "candidates": out,
            }))
        })
        .collect()
}

/// The page's choice, passed to punctumd unchanged, into the judge's store.
async fn api_trials(State(s): S, Json(body): Json<Value>) -> Response {
    let j = match s.judge().await {
        Ok(j) => j,
        Err(e) => return err(StatusCode::SERVICE_UNAVAILABLE, e),
    };
    match s.post(&format!("/punctum/{j}/trials"), &body).await {
        Ok((c, v)) => (StatusCode::from_u16(c).unwrap_or(StatusCode::BAD_GATEWAY), Json(v)).into_response(),
        Err(e) => gateway(e),
    }
}

/// A picture that should never have been on screen. punctumd marks it
/// rejected in its own Pan store, takes it out of every future screen,
/// records no trial, and answers with a clean screen to show in its place.
async fn api_reject(State(s): S, Json(body): Json<Value>) -> Response {
    let Some(image) = body.get("imageId").and_then(Value::as_str) else {
        return bad("imageId is required");
    };
    if media_id(image).is_none() {
        return bad("imageId must be a Pan image address");
    }
    let j = match s.judge().await {
        Ok(j) => j,
        Err(e) => return err(StatusCode::SERVICE_UNAVAILABLE, e),
    };
    let (c, mut v) = match s.post(&format!("/punctum/{j}/reject"), &body).await {
        Ok(r) => r,
        Err(e) => return gateway(e),
    };
    if (200..300).contains(&c) {
        let slate = match v.get("replacementSlate") {
            Some(r) if !r.is_null() => normalise(&json!([r])).pop().unwrap_or(Value::Null),
            _ => Value::Null,
        };
        if let Some(o) = v.as_object_mut() {
            o.insert("replacementSlate".into(), slate);
        }
    }
    (StatusCode::from_u16(c).unwrap_or(StatusCode::BAD_GATEWAY), Json(v)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_store_comes_out_of_a_full_image_address_only() {
        assert_eq!(media_store("https://subtexture.org/o/s/pan/Image/abc123").as_deref(), Some("o/s"));
        assert_eq!(media_store("<https://subtexture.org/o/s/pan/Image/abc123>").as_deref(), Some("o/s"));
        assert_eq!(media_store("<pan/Image/abc123>"), None);
        assert_eq!(media_store("https://subtexture.org/x/y/pan/ImageSet/a"), None);
    }

    #[test]
    fn media_id_comes_out_of_any_spelling_of_an_image_address() {
        assert_eq!(media_id("https://subtexture.org/o/s/pan/Image/abc123"), Some("abc123"));
        assert_eq!(media_id("<pan/Image/abc123>"), Some("abc123"));
        assert_eq!(media_id("https://subtexture.org/x/y/pan/ImageSet/a"), None);
        assert_eq!(media_id("https://subtexture.org/x/y/pan/Image/a b"), None);
    }

    #[test]
    fn a_screen_without_two_pictures_is_dropped_and_slots_are_ordered() {
        let rows = json!([
            { "samplingStrategy": "gray-zone", "candidates": [
                { "imageId": "https://subtexture.org/o/s/pan/Image/b", "slotIndex": 1, "priorScore": 0.4 },
                { "imageId": "https://subtexture.org/o/s/pan/Image/a", "slotIndex": 0, "priorScore": 0.6 } ] },
            { "samplingStrategy": "explore", "candidates": [
                { "imageId": "https://subtexture.org/o/s/pan/Image/c", "slotIndex": 0 } ] }
        ]);
        let out = normalise(&rows);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["candidates"][0]["mediaId"], "a");
        assert_eq!(out[0]["samplingStrategy"], "gray-zone");
    }

    #[test]
    fn the_judge_is_the_only_store_and_never_a_guess() {
        assert_eq!(pick_judge(Ok(vec!["squad/alpha".into()])).unwrap(), "squad/alpha");
        assert!(pick_judge(Ok(vec!["squad/b".into(), "squad/a".into()])).unwrap_err().contains("--punctum-judge"));
        assert!(pick_judge(Ok(vec![])).unwrap_err().contains("no stores"));
        assert!(pick_judge(Err("down".into())).is_err());
    }

    #[test]
    fn names_that_could_break_a_url_are_refused() {
        assert!(valid_store("squad/alpha"));
        assert!(!valid_store("alpha"));
        assert!(!valid_store("a/b\"> }"));
        assert!(!valid_store("a/../b"));
        assert_eq!(escape_query("https://x/y?a=1&b#c"), "https://x/y%3Fa=1%26b%23c");
    }
}
