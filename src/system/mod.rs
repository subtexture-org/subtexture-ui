//! The System section: every subtexture daemon on one page, read from each
//! one's own `/health`.
//!
//! For each daemon: whether it answers and how fast, its version, its auth
//! mode, how long it has been up, what it did in the last two hours
//! (`last2h`, the activity window the daemons share: 24 buckets of five
//! minutes; shown as worked, failed and total), and the last answer it had from the
//! daemons and servers it depends on (`upstreamLastAnswer`). It only reads
//! `/health`, so it needs no grant and cannot change anything.
//!
//! The daemons do not all send every field yet; a missing one is shown as
//! missing, never as zero.

use axum::{Json, Router, extract::State, response::IntoResponse, routing::get};
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// One daemon this page asks: its name, where it listens and its health route.
#[derive(Clone)]
pub struct Daemon {
    pub name: &'static str,
    pub what: &'static str,
    pub url: String,
    pub health: &'static str,
}

/// Where each daemon listens, as the shell resolved it from flags, the
/// stack config and the standard ports.
pub struct Addrs<'a> {
    pub pand: &'a str,
    pub punctumd: &'a str,
    pub syrinx: &'a str,
    pub raveld: &'a str,
    pub gitlexd: &'a str,
    pub horaed: &'a str,
    pub iris: &'a str,
    pub arke: &'a str,
    pub copia: &'a str,
}

/// The daemons the page asks, in the order shown.
pub fn daemons(a: &Addrs) -> Vec<Daemon> {
    let d = |name, what, url: &str, health| Daemon { name, what, url: url.trim_end_matches('/').to_string(), health };
    vec![
        d("pand", "images, captions, embeddings", a.pand, "/pan/health"),
        d("punctumd", "taste trials", a.punctumd, "/punctum/health"),
        d("syrinx", "queries across stores", a.syrinx, "/syrinx/health"),
        d("raveld", "transcripts and memory", a.raveld, "/ravel/health"),
        d("gitlexd", "soul graphs", a.gitlexd, "/git-lex/health"),
        d("horae", "render queue", a.horaed, "/horae/health"),
        d("iris", "the door to the image models", a.iris, "/iris/health"),
        d("arke", "render servers", a.arke, "/health"),
        d("copia", "image sets", a.copia, "/copia/health"),
    ]
}

pub struct SystemState {
    http: reqwest::Client,
    daemons: Vec<Daemon>,
}

impl SystemState {
    pub fn start(daemons: Vec<Daemon>) -> Arc<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(1))
            .timeout(Duration::from_secs(4))
            .build()
            .expect("http client");
        Arc::new(SystemState { http, daemons })
    }
}

pub fn router(state: Arc<SystemState>) -> Router {
    Router::new().route("/", get(api_system)).with_state(state)
}

/// What one daemon said, cut to what the page shows.
#[derive(Serialize, Debug, Default)]
pub struct Row {
    pub name: String,
    pub what: String,
    pub url: String,
    pub up: bool,
    /// How long `/health` took to answer, in milliseconds.
    pub ms: Option<u64>,
    pub error: Option<String>,
    pub version: Option<String>,
    /// `permissive`, `enforced`, or None when the daemon does not say.
    pub auth_mode: Option<String>,
    pub uptime_secs: Option<u64>,
    pub started_at: Option<String>,
    /// The whole last two hours; None when the daemon sends no `last2h`.
    pub last2h: Option<Activity>,
    /// The same, by kind of work, where the daemon splits it.
    pub kinds: Vec<Kind>,
    /// The last answer from each thing this daemon depends on.
    pub upstream: Vec<Upstream>,
    /// The daemon's own verdict on itself (`ok`), when it gives one. A daemon
    /// that answers but says false is up and in trouble, not down.
    pub ok: Option<bool>,
    /// What it names as the trouble: iris's `down`, raveld's `failing`.
    pub trouble: Vec<String>,
    /// The kinds of work it is set up to do (`configuredCapabilities`), when
    /// it says. A kind called for that is not among them is not set up.
    pub configured: Option<Vec<String>>,
    /// Who writes the daemon's memory, in a line, when it names a writer
    /// (raveld's `memory_writer`).
    pub writer: Option<String>,
}

#[derive(Serialize, Debug, Default, Clone, PartialEq)]
pub struct Activity {
    pub worked: u64,
    pub failed: u64,
    pub total: u64,
    pub p95_ms: Option<f64>,
    pub mean_ms: Option<f64>,
    /// Oldest first. Empty when the daemon gives only totals.
    pub worked_buckets: Vec<u64>,
    pub failed_buckets: Vec<u64>,
    pub bucket_seconds: Option<u64>,
    pub bucket_start_epoch: Option<u64>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Kind {
    pub kind: String,
    pub activity: Activity,
    /// Called for, but not among the daemon's configured capabilities: a
    /// caller asking for something switched off, not the daemon failing.
    pub not_set_up: bool,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Upstream {
    pub name: String,
    pub ok: Option<bool>,
    pub at: Option<String>,
    pub detail: Option<String>,
    /// The upstream's own word for its state, such as `up` or `busy`. Busy
    /// means it is in a call, which is normal.
    pub status: Option<String>,
}

/// Every daemon asked at once; the page gets them back in the list's order.
async fn api_system(State(s): State<Arc<SystemState>>) -> impl IntoResponse {
    let tasks: Vec<_> = s
        .daemons
        .iter()
        .cloned()
        .map(|d| {
            let http = s.http.clone();
            tokio::spawn(async move { ask(&http, &d).await })
        })
        .collect();
    let mut rows = Vec::with_capacity(tasks.len());
    for t in tasks {
        if let Ok(r) = t.await {
            rows.push(r);
        }
    }
    Json(rows)
}

async fn ask(http: &reqwest::Client, d: &Daemon) -> Row {
    let mut row = Row { name: d.name.into(), what: d.what.into(), url: d.url.clone(), ..Default::default() };
    let t = Instant::now();
    let r = match http.get(format!("{}{}", d.url, d.health)).send().await {
        Ok(r) => r,
        Err(e) => {
            row.error = Some(if e.is_connect() { "not answering".into() } else { e.to_string() });
            return row;
        }
    };
    row.ms = Some(t.elapsed().as_millis() as u64);
    if !r.status().is_success() {
        row.error = Some(format!("/health answered {}", r.status()));
        return row;
    }
    match r.json::<Value>().await {
        Ok(v) => read_health(&mut row, &v),
        Err(e) => row.error = Some(format!("/health is not JSON: {e}")),
    }
    row
}

/// Fill a row from a `/health` body. Every field is optional.
pub fn read_health(row: &mut Row, v: &Value) {
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    row.up = true;
    row.ok = v.get("ok").and_then(Value::as_bool);
    for k in ["down", "failing"] {
        for t in v.get(k).and_then(Value::as_array).into_iter().flatten() {
            let name = t.as_str().map(str::to_string).or_else(|| {
                ["name", "store", "service", "id"].iter().find_map(|f| t.get(*f).and_then(Value::as_str)).map(str::to_string)
            });
            row.trouble.push(name.unwrap_or_else(|| t.to_string()));
        }
    }
    row.version = s("version");
    // raveld reports it inside identity, as auth_mode.
    row.auth_mode = s("authMode").or_else(|| v.pointer("/identity/auth_mode").and_then(Value::as_str).map(str::to_string));
    row.started_at = s("startedAt").or_else(|| s("started"));
    row.uptime_secs = v.get("uptime_secs").or_else(|| v.get("uptimeSeconds")).and_then(Value::as_u64);
    row.configured = v.get("configuredCapabilities").and_then(Value::as_array).map(|a| {
        a.iter().filter_map(Value::as_str).map(str::to_string).collect()
    });
    if let Some(l) = v.get("last2h").filter(|l| l.is_object()) {
        let (total, mut kinds) = read_last2h(l);
        if let Some(c) = &row.configured {
            for k in &mut kinds {
                k.not_set_up = !set_up(&k.kind, c);
            }
        }
        row.last2h = Some(total);
        row.kinds = kinds;
    }
    // Either one answer per upstream, by name, or a single answer from the
    // one thing the daemon depends on.
    if let Some(up) = v.get("upstreamLastAnswer").and_then(Value::as_object) {
        if up.contains_key("ok") {
            let name = up.get("name").or_else(|| up.get("service")).and_then(Value::as_str).unwrap_or("upstream");
            row.upstream.push(upstream(name, &Value::Object(up.clone())));
        } else {
            for (name, a) in up {
                row.upstream.push(upstream(name, a));
            }
        }
    }
    // horae keeps the render server's last answer apart from its upstreams.
    if let Some(a) = v.pointer("/imageServers/lastAnswer") {
        row.upstream.push(upstream("render server", a));
    }
    row.upstream.sort_by(|a, b| a.name.cmp(&b.name));
    row.writer = v.get("memory_writer").and_then(writer_line);
}

/// raveld's memory writer as one line: `antigravity (gemini-helium-low) via
/// agy -p, on the subscription, every 10 min`. Parts it does not send are
/// left out; None when no writer is set.
fn writer_line(w: &Value) -> Option<String> {
    let s = |k: &str| w.get(k).and_then(Value::as_str).filter(|x| !x.is_empty());
    let mut line = s("harness").or(s("model"))?.to_string();
    if let (Some(_), Some(m)) = (s("harness"), s("model")) {
        line.push_str(&format!(" ({m})"));
    }
    if let Some(v) = s("via") {
        line.push_str(&format!(" via {v}"));
    }
    if let Some(a) = s("account") {
        line.push_str(&format!(", {a}"));
    }
    if let Some(n) = w.get("interval_secs").and_then(Value::as_u64) {
        line.push_str(&if n % 60 == 0 { format!(", every {} min", n / 60) } else { format!(", every {n} s") });
    }
    Some(line)
}

fn upstream(name: &str, a: &Value) -> Upstream {
    Upstream {
        name: name.to_string(),
        ok: a.get("ok").and_then(Value::as_bool),
        at: a.get("at").and_then(Value::as_str).map(str::to_string),
        detail: a.get("detail").and_then(Value::as_str).map(str::to_string),
        status: a.get("status").and_then(Value::as_str).map(str::to_string),
    }
}

/// A kind of work is set up when it, or any part of its name, is one of the
/// configured capabilities: `percept/embed` is set up by `embed`, `gen/ltx`
/// by `gen`.
fn set_up(kind: &str, configured: &[String]) -> bool {
    configured.iter().any(|c| kind == c || kind.strip_prefix(c.as_str()).is_some_and(|rest| rest.starts_with('/')))
}

/// `last2h` comes in two shapes: one activity at the top, or `byKind` with an
/// activity per kind of work (or a bare count per kind). The total is the top
/// one when there is one, else the kinds added up bucket by bucket.
/// By the stack's standard, `processed` counts only the calls that worked and
/// `failed` the ones that did not, so the total is the two added.
pub fn read_last2h(l: &Value) -> (Activity, Vec<Kind>) {
    let mut kinds = Vec::new();
    if let Some(by) = l.get("byKind").and_then(Value::as_object) {
        for (k, a) in by {
            let activity = match a.as_u64() {
                Some(n) => Activity { worked: n, total: n, ..Default::default() },
                None => activity(a),
            };
            kinds.push(Kind { kind: k.clone(), activity, not_set_up: false });
        }
    }
    kinds.sort_by(|a, b| b.activity.total.cmp(&a.activity.total).then(a.kind.cmp(&b.kind)));
    let total = if l.get("processed").is_some() {
        activity(l)
    } else {
        let mut t = Activity {
            bucket_seconds: l.get("bucketSeconds").and_then(Value::as_u64),
            bucket_start_epoch: l.get("bucketStartEpoch").and_then(Value::as_u64),
            ..Default::default()
        };
        for k in &kinds {
            t.worked += k.activity.worked;
            t.failed += k.activity.failed;
            t.total += k.activity.total;
            add(&mut t.worked_buckets, &k.activity.worked_buckets);
            add(&mut t.failed_buckets, &k.activity.failed_buckets);
        }
        t
    };
    (total, kinds)
}

fn add(into: &mut Vec<u64>, from: &[u64]) {
    if into.len() < from.len() {
        into.resize(from.len(), 0);
    }
    for (a, b) in into.iter_mut().zip(from) {
        *a += b;
    }
}

fn activity(a: &Value) -> Activity {
    let u = |k: &str| a.get(k).and_then(Value::as_u64);
    let f = |k: &str| a.get(k).and_then(Value::as_f64);
    let list = |k: &str| -> Vec<u64> {
        a.get(k).and_then(Value::as_array).map(|x| x.iter().map(|n| n.as_u64().unwrap_or(0)).collect()).unwrap_or_default()
    };
    let failed = u("failed").unwrap_or(0);
    let worked = u("processed").unwrap_or(0);
    Activity {
        worked,
        failed,
        total: worked + failed,
        p95_ms: f("p95Ms"),
        mean_ms: f("meanMs"),
        worked_buckets: list("processedBuckets"),
        failed_buckets: list("failedBuckets"),
        bucket_seconds: u("bucketSeconds"),
        bucket_start_epoch: u("bucketStartEpoch"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_memory_writer_in_one_line() {
        let w = json!({"harness": "h", "model": "m", "via": "cli -p", "account": "on a plan", "interval_secs": 600});
        assert_eq!(writer_line(&w).as_deref(), Some("h (m) via cli -p, on a plan, every 10 min"));
        assert_eq!(writer_line(&json!({"model": "m", "interval_secs": 90})).as_deref(), Some("m, every 90 s"));
        assert_eq!(writer_line(&json!({})), None);
        let mut row = Row::default();
        read_health(&mut row, &json!({"memory_writer": null}));
        assert_eq!(row.writer, None);
    }
    use serde_json::json;

    #[test]
    fn a_flat_window_is_its_own_total() {
        let (t, k) = read_last2h(&json!({"bucketSeconds": 300, "processed": 5, "failed": 1, "p95Ms": 12.5,
            "processedBuckets": [1, 4], "failedBuckets": [0, 1]}));
        assert_eq!((t.worked, t.failed, t.total, t.p95_ms, t.worked_buckets), (5, 1, 6, Some(12.5), vec![1, 4]));
        assert!(k.is_empty());
    }

    #[test]
    fn kinds_without_a_total_are_added_up_bucket_by_bucket() {
        let (t, k) = read_last2h(&json!({"bucketSeconds": 300, "byKind": {
            "caption": {"processed": 3, "failed": 1, "processedBuckets": [1, 2], "failedBuckets": [1, 0]},
            "embed": {"processed": 4, "failed": 0, "processedBuckets": [4, 0], "failedBuckets": [0, 0]}}}));
        assert_eq!((t.worked, t.failed), (7, 1));
        assert_eq!(t.worked_buckets, vec![5, 2]);
        assert_eq!((t.total, k[0].kind.as_str()), (8, "caption"));
    }

    #[test]
    fn a_kind_given_as_a_bare_count_is_a_count() {
        let (t, k) = read_last2h(&json!({"processed": 9, "failed": 0, "byKind": {"directory": 7, "git-lex": 2}}));
        assert_eq!(t.worked, 9);
        assert_eq!((k[0].kind.as_str(), k[0].activity.worked), ("directory", 7));
    }

    #[test]
    fn a_kind_outside_the_configured_capabilities_is_not_set_up() {
        let mut r = Row { name: "iris".into(), ..Default::default() };
        read_health(&mut r, &json!({"ok": true, "configuredCapabilities": ["percept/embed", "gen", "render"],
            "last2h": {"processed": 9, "failed": 6, "byKind": {
                "percept/depth": {"processed": 5, "failed": 5},
                "gen/ltx": {"processed": 2, "failed": 1},
                "percept/embed": {"processed": 2, "failed": 0}}}}));
        let by = |n: &str| r.kinds.iter().find(|k| k.kind == n).unwrap();
        assert!(by("percept/depth").not_set_up);
        assert!(!by("gen/ltx").not_set_up && !by("percept/embed").not_set_up);
        assert_eq!(r.last2h.unwrap().total, 15);
    }

    #[test]
    fn set_up_is_an_exact_name_or_a_name_and_a_slash() {
        let c = vec!["embed".to_string(), "gen".to_string()];
        assert!(set_up("embed", &c));
        assert!(set_up("gen/ltx", &c));
        // A name matching only one part of a kind does not set it up.
        assert!(!set_up("percept/embed", &c));
        assert!(!set_up("generate", &c));
    }

    #[test]
    fn an_upstream_keeps_its_own_status() {
        let mut r = Row::default();
        read_health(&mut r, &json!({"ok": true, "upstreamLastAnswer": {"irisd": {"ok": true, "status": "busy"}}}));
        assert_eq!(r.upstream[0].status.as_deref(), Some("busy"));
    }

    #[test]
    fn a_missing_field_stays_missing() {
        let mut r = Row::default();
        read_health(&mut r, &json!({"ok": true, "version": "0.0.1"}));
        assert!(r.up);
        assert_eq!((r.auth_mode, r.last2h, r.uptime_secs), (None, None, None));
    }

    #[test]
    fn an_auth_mode_kept_under_identity_is_read() {
        let mut r = Row::default();
        read_health(&mut r, &json!({"ok": true, "identity": {"auth_mode": "permissive"}}));
        assert_eq!(r.auth_mode.as_deref(), Some("permissive"));
    }

    #[test]
    fn the_render_server_shows_among_the_upstreams() {
        let mut r = Row::default();
        read_health(&mut r, &json!({"ok": true, "authMode": "permissive",
            "upstreamLastAnswer": {"pand": {"ok": true, "at": "t"}},
            "imageServers": {"lastAnswer": {"ok": false, "at": "t", "detail": "unreachable"}}}));
        assert_eq!(r.auth_mode.as_deref(), Some("permissive"));
        assert_eq!(r.upstream.len(), 2);
        assert_eq!(r.upstream[1].ok, Some(false));
    }

    #[test]
    fn a_single_upstream_answer_is_one_upstream_not_its_keys() {
        let mut r = Row::default();
        read_health(&mut r, &json!({"ok": true, "upstreamLastAnswer": {"ok": true, "at": "t", "detail": null}}));
        assert_eq!(r.upstream.len(), 1);
        assert_eq!((r.upstream[0].name.as_str(), r.upstream[0].ok), ("upstream", Some(true)));
    }

    #[test]
    fn a_daemon_that_answers_not_ok_is_up_and_says_why() {
        let mut row = Row::default();
        read_health(&mut row, &json!({"ok": false, "version": "0.3.0", "down": ["gliner"]}));
        assert!(row.up);
        assert_eq!(row.ok, Some(false));
        assert_eq!(row.trouble, vec!["gliner".to_string()]);
        let mut rv = Row::default();
        read_health(&mut rv, &json!({"ok": false, "failing": [{"store": "q/u", "error": "x"}]}));
        assert_eq!(rv.trouble, vec!["q/u".to_string()]);
    }
}
