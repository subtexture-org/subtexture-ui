//! The one door to `pand`, Pan's daemon.
//!
//! pand holds every store on the machine and answers for each by its short
//! id. The Pan section reads from it (store list, SPARQL, thumbnails, full images,
//! facts) and writes exactly three properties back: `pan:rating`,
//! `pan:isPicked` and `pan:isRejected`. Every other route pand has — deliver,
//! delete, redo, rename-namespace, set membership — is out of reach because
//! no function here calls it.

use crate::shared::identity::ServiceToken;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

pub const PAN: &str = "https://subtexture.org/ontology/pan/";
/// Where every stored address begins. A store's own things go on with
/// `{org}/{store}/pan/{Class}/{id}`, and a store is named `{org}/{store}`
/// everywhere, in pand's URLs and in ours (per goodlux).
pub const ROOT: &str = "https://subtexture.org/";

/// The stored address of one thing in one store.
pub fn iri(store: &str, class: &str, id: &str) -> String {
    format!("{ROOT}{store}/pan/{class}/{id}")
}

/// The short id in a stored address of the given class, whichever store it
/// is in; None for any other address.
pub fn local<'a>(iri: &'a str, class: &str) -> Option<&'a str> {
    let rest = iri.strip_prefix(ROOT)?;
    let mark = format!("/pan/{class}/");
    let at = rest.find(&mark)?;
    Some(&rest[at + mark.len()..])
}

#[derive(Clone)]
pub struct Pand {
    http: reqwest::Client,
    base: String,
    /// This server's service token, sent on every call when a grant is in
    /// force (see crate::shared::identity).
    identity: Arc<ServiceToken>,
}

/// One SPARQL result row: each variable's value, by position, or None when
/// the variable is unbound in that row.
pub type Row = Vec<Option<String>>;

impl Pand {
    pub fn new(base: &str, identity: Arc<ServiceToken>) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(120))
            .build()
            .expect("http client");
        Pand { http, base: base.trim_end_matches('/').to_string(), identity }
    }

    /// Send a request with this server's token when there is one. pand refuses
    /// a token it cannot verify on every route (401); then the token is
    /// asked for once more and the request sent again, with the new token or
    /// with none. Never a stale token twice, and never a failure for the
    /// lack of one: pand serves an unknown caller as it always has.
    async fn send(&self, build: impl Fn() -> reqwest::RequestBuilder) -> Result<reqwest::Response, reqwest::Error> {
        let token = self.identity.get().await;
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
        // A fresh token refused too: a grant pand does not accept (revoked,
        // ended, unlisted). Carry on as an unknown caller rather than fail.
        let why = r.headers().get(reqwest::header::WWW_AUTHENTICATE).and_then(|v| v.to_str().ok()).unwrap_or("401").to_string();
        self.identity.distrust(format!("pand refused this server's token: {why}")).await;
        build().send().await
    }

    /// Who pand takes the caller to be, as pand says it (GET /whoami).
    pub async fn whoami(&self) -> Result<Value, String> {
        self.get("/whoami").await
    }

    /// Why no token is being sent, or None when one is.
    pub async fn identity_note(&self) -> Option<String> {
        self.identity.why_not().await
    }

    pub fn url(&self) -> &str {
        &self.base
    }

    pub async fn get(&self, path: &str) -> Result<Value, String> {
        let url = format!("{}/pan{path}", self.base);
        let r = self.send(|| self.http.get(&url)).await.map_err(|e| self.down(e))?;
        let status = r.status();
        if !status.is_success() {
            return Err(format!("pand {path}: {status}: {}", r.text().await.unwrap_or_default()));
        }
        r.json().await.map_err(|e| format!("pand {path}: {e}"))
    }

    /// Bytes and content type, for thumbnails and full images.
    pub async fn bytes(&self, path: &str) -> Result<(Vec<u8>, String), (u16, String)> {
        let url = format!("{}/pan{path}", self.base);
        let r = self.send(|| self.http.get(&url)).await.map_err(|e| (502, self.down(e)))?;
        let status = r.status();
        if !status.is_success() {
            return Err((status.as_u16(), r.text().await.unwrap_or_default()));
        }
        let ct = r
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_string();
        let b = r.bytes().await.map_err(|e| (502, e.to_string()))?;
        Ok((b.to_vec(), ct))
    }

    /// A media file as pand sends it, not read into memory: a video is
    /// megabytes, and a browser plays it by asking for pieces. The browser's
    /// Range header goes to pand as it came, so pand's 206 and Content-Range
    /// come back as pand wrote them.
    pub async fn stream(&self, path: &str, range: Option<&str>) -> Result<reqwest::Response, (u16, String)> {
        let url = format!("{}/pan{path}", self.base);
        let r = self
            .send(|| {
                let req = self.http.get(&url);
                match range {
                    Some(r) => req.header(reqwest::header::RANGE, r),
                    None => req,
                }
            })
            .await
            .map_err(|e| (502, self.down(e)))?;
        let status = r.status();
        if !status.is_success() {
            return Err((status.as_u16(), r.text().await.unwrap_or_default()));
        }
        Ok(r)
    }

    /// A SELECT against one store. A reply with no `results.bindings` is an
    /// error, never an empty answer: "pand could not run it" and "nothing
    /// matched" must not look the same.
    pub async fn select(&self, store: &str, vars: &[&str], query: &str) -> Result<Vec<Row>, String> {
        let url = format!("{}/pan/{store}/sparql", self.base);
        let r = self
            .send(|| {
                self.http
                    .post(&url)
                    .header("Content-Type", "application/sparql-query")
                    .header("Accept", "application/sparql-results+json")
                    .body(query.to_string())
            })
            .await
            .map_err(|e| self.down(e))?;
        let status = r.status();
        if !status.is_success() {
            return Err(format!("pand sparql: {status}: {}", r.text().await.unwrap_or_default()));
        }
        let v: Value = r.json().await.map_err(|e| format!("pand sparql: {e}"))?;
        let Some(rows) = v.pointer("/results/bindings").and_then(Value::as_array) else {
            return Err("pand sparql: reply has no results.bindings".into());
        };
        Ok(rows
            .iter()
            .map(|b| {
                vars.iter()
                    .map(|k| b.get(*k).and_then(|c| c.get("value")).and_then(Value::as_str).map(String::from))
                    .collect()
            })
            .collect())
    }

    /// The store's images changed since `since` (pand's own snapshot from
    /// the last call), with their marks as they are now, and the snapshot
    /// to ask from next time. Rows are (id, rating, flag). A `since` in the
    /// future gives no rows, only the snapshot: how to start the clock.
    pub async fn changed(&self, store: &str, since: &str) -> Result<(Vec<(String, u8, i8)>, String), String> {
        // An RFC3339 time: only + and : need escaping in a query string.
        let since = since.replace('+', "%2B").replace(':', "%3A");
        let v = self.get(&format!("/{store}/images?since={since}")).await?;
        let snapshot = v.get("snapshot").and_then(Value::as_str).ok_or("pand: no snapshot in /images")?.to_string();
        let rows = v
            .get("images")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|r| {
                        let id = r.get("id")?.as_str()?.strip_prefix("<pan/Image/")?.strip_suffix('>')?.to_string();
                        let rating = r.get("rating").and_then(Value::as_u64).unwrap_or(0).min(5) as u8;
                        let on = |k: &str| r.get(k).and_then(Value::as_bool) == Some(true);
                        // A reject wins over a pick, as in the index.
                        let flag = if on("is_rejected") { -1 } else if on("is_picked") { 1 } else { 0 };
                        Some((id, rating, flag))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok((rows, snapshot))
    }

    /// Marks name their store: an id can be held by more than one.
    pub async fn set(&self, store: &str, id: &str, fields: Value) -> Result<(), String> {
        self.post(&format!("/media/{id}/set?store={store}"), fields).await
    }

    pub async fn unset(&self, store: &str, id: &str, names: &[&str]) -> Result<(), String> {
        self.post(&format!("/media/{id}/unset?store={store}"), json!(names)).await
    }

    /// A POST whose answer is read: search.
    pub async fn post_json(&self, path: &str, body: Value) -> Result<Value, String> {
        let url = format!("{}/pan{path}", self.base);
        let r = self.send(|| self.http.post(&url).json(&body)).await.map_err(|e| self.down(e))?;
        let status = r.status();
        if status.is_success() {
            r.json().await.map_err(|e| format!("pand {path}: {e}"))
        } else {
            Err(format!("pand {path}: {status}: {}", r.text().await.unwrap_or_default()))
        }
    }

    async fn post(&self, path: &str, body: Value) -> Result<(), String> {
        let url = format!("{}/pan{path}", self.base);
        let r = self.send(|| self.http.post(&url).json(&body)).await.map_err(|e| self.down(e))?;
        let status = r.status();
        if status.is_success() {
            Ok(())
        } else {
            Err(format!("pand {path}: {status}: {}", r.text().await.unwrap_or_default()))
        }
    }

    fn down(&self, e: reqwest::Error) -> String {
        if e.is_connect() {
            format!("pand is not answering on {}. Is it running?", self.base)
        } else {
            format!("pand: {e}")
        }
    }
}

fn with(req: reqwest::RequestBuilder, token: Option<&str>) -> reqwest::RequestBuilder {
    match token {
        Some(t) => req.bearer_auth(t),
        None => req,
    }
}

/// Store and image ids go into URLs and queries unescaped, so only plain
/// ones are accepted. pand's own ids are lowercase letters and digits.
/// A store's name: `{org}/{store}`, each half an id.
pub fn valid_store(store: &str) -> bool {
    store.split_once('/').is_some_and(|(o, s)| valid_id(o) && valid_id(s))
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
        && !id.starts_with('.')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A stand-in pand that refuses any token, the way the real one refuses
    /// a stale or forged one, and serves a request with no token.
    async fn refusing_pand() -> (String, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        use axum::{Router, http::HeaderMap, routing::get};
        let with_token = Arc::new(AtomicUsize::new(0));
        let without = Arc::new(AtomicUsize::new(0));
        let (w, n) = (with_token.clone(), without.clone());
        let app = Router::new().route(
            "/pan/whoami",
            get(move |h: HeaderMap| {
                let (w, n) = (w.clone(), n.clone());
                async move {
                    if h.contains_key("authorization") {
                        w.fetch_add(1, Ordering::SeqCst);
                        (axum::http::StatusCode::UNAUTHORIZED, [("www-authenticate", "Bearer error=\"invalid_token\"")], "{}")
                    } else {
                        n.fetch_add(1, Ordering::SeqCst);
                        (axum::http::StatusCode::OK, [("content-type", "application/json")], "{\"caller\":null}")
                    }
                }
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        (url, with_token, without)
    }

    #[tokio::test]
    async fn a_refused_token_falls_back_to_no_token_and_is_not_sent_again() {
        let (url, with_token, without) = refusing_pand().await;
        let owner = Arc::new(ServiceToken::with_command(["sh", "-c", "echo forged.token.here"]));
        let p = Pand::new(&url, owner.clone());
        // Refused, asked again, refused again, then served without a token.
        assert!(p.whoami().await.is_ok());
        assert_eq!((with_token.load(Ordering::SeqCst), without.load(Ordering::SeqCst)), (2, 1));
        assert!(owner.why_not().await.unwrap().contains("refused"));
        // The next call sends no token at all.
        assert!(p.whoami().await.is_ok());
        assert_eq!((with_token.load(Ordering::SeqCst), without.load(Ordering::SeqCst)), (2, 2));
    }

    #[tokio::test]
    async fn no_token_means_no_header() {
        let (url, with_token, without) = refusing_pand().await;
        let p = Pand::new(&url, Arc::new(ServiceToken::with_command(["sh", "-c", "echo 'fatal: this is the Claude Code session' >&2; exit 1"])));
        assert!(p.whoami().await.is_ok());
        assert_eq!((with_token.load(Ordering::SeqCst), without.load(Ordering::SeqCst)), (0, 1));
    }

    #[test]
    fn ids() {
        assert!(valid_id("700c5b"));
        assert!(valid_id("bgsqxfv6"));
        assert!(valid_id("20260906-thesewingloft-take72-square"));
        assert!(!valid_id(""));
        assert!(!valid_id("../x"));
        assert!(!valid_id("a/b"));
        assert!(!valid_id("a b"));
        assert!(!valid_id(".hidden"));
    }
}
