//! The Pan section: look through a Pan store fast, and rate it from the
//! keyboard. Ported from pan-ui (repolex-ai/pan-ui, main at c1d2e9f).
//!
//! Everything comes from `pand`, Pan's one daemon, over HTTP. This keeps an
//! index of each store it has been asked about (`index.rs`), a queue of marks
//! Pan has not saved yet (`queue.rs`), and otherwise passes requests to pand.
//! It talks to nothing else.

mod index;
mod pand;
mod queue;
mod poses;
mod regions;
mod videos;

use crate::shared::{Health, err};
use axum::{
    Json, Router,
    body::Body,
    extract::{Path as AxPath, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use index::Index;
use pand::{PAN, Pand, iri, local, valid_id, valid_store};
use queue::{Mark, Queue};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;


pub struct PanState {
    pand: Pand,
    queue: Arc<Queue>,
    data: PathBuf,
    /// One slot per store that has been opened. The mutex orders a mark
    /// against an index being swapped in, so neither loses the other.
    slots: Mutex<HashMap<String, Slot>>,
}

#[derive(Default)]
struct Slot {
    index: Option<Arc<RwLock<Index>>>,
    building: bool,
    error: Option<String>,
    /// pand's snapshot from the last changes call: ask from here next time.
    since: Option<String>,
    /// How many reads of pand (a rebuild, a changes call) are under way.
    readers: u32,
    /// Every mark made since the oldest of those reads began, merged per
    /// image. A read answers for pand as it was when it began; a mark made
    /// after that may already be in pand and gone from the queue by the
    /// time the answer arrives, so it is in neither and would be lost from
    /// the index until the next read. These are laid over every answer
    /// (found: ten marks made 4 s into a rebuild came back as
    /// one).
    during: HashMap<String, Mark>,
    /// New images pand had no record date for when they were looked up
    /// (still being written), with the marks pand gave for them: looked up
    /// again on the next poll.
    unseen: HashMap<String, (u8, i8)>,
    /// New images whose date could not be read: counted in `undated` once,
    /// and not looked up again until the next full build.
    unlisted: HashSet<String>,
    /// pand's image count for the store at the last poll. pand's count and
    /// the index's need not agree (pand leaves out some records the index
    /// lists), so the two are never compared; only pand's count falling
    /// from one poll to the next says images were taken away.
    counted: Option<u64>,
}

impl Slot {
    fn begin_read(&mut self) {
        self.readers += 1;
    }
    fn end_read(&mut self) {
        self.readers = self.readers.saturating_sub(1);
        if self.readers == 0 {
            self.during.clear();
        }
    }
}

/// Mark the start or end of a read of pand for one store.
fn reading(s: &PanState, store: &str, begin: bool) {
    let mut slots = s.slots.lock().unwrap();
    let slot = slots.entry(store.to_string()).or_default();
    if begin { slot.begin_read() } else { slot.end_read() }
}

/// Mark a store as being built, unless it already is. Every full build
/// goes through this, so two never run at once for the same store.
fn claim(s: &PanState, store: &str) -> bool {
    let mut slots = s.slots.lock().unwrap();
    let slot = slots.entry(store.to_string()).or_default();
    !std::mem::replace(&mut slot.building, true)
}

type S = State<Arc<PanState>>;

impl PanState {
    /// `data` is where this section keeps its store indexes and its save
    /// queue. Starts draining the queue and watching pand for changes.
    /// `identity` is this server's service token, shared by every section
    /// that sends it (crate::shared::identity).
    pub fn start(pand_url: &str, data: PathBuf, identity: Arc<crate::shared::identity::ServiceToken>) -> Arc<Self> {
        let pand = Pand::new(pand_url, identity);
        let queue = Queue::open(data.join("queue.json"));
        let state = Arc::new(PanState { pand: pand.clone(), queue: Arc::clone(&queue), data, slots: Mutex::new(HashMap::new()) });
        tokio::spawn(Arc::clone(&queue).drain(pand));
        tokio::spawn(watch(Arc::clone(&state)));
        state
    }

    /// Marks still waiting for pand, for the shutdown message.
    pub fn waiting(&self) -> usize {
        self.queue.status().pending
    }

    pub async fn health(&self) -> Health {
        match self.pand.get("/health").await {
            Ok(h) => Health {
                up: true,
                url: self.pand.url().to_string(),
                version: h.get("version").and_then(Value::as_str).map(String::from),
                error: None,
            },
            Err(e) => Health { up: false, url: self.pand.url().to_string(), version: None, error: Some(e) },
        }
    }
}

/// Every route, relative to where the shell mounts the section
/// (`/api/pan`).
pub fn router(state: Arc<PanState>) -> Router {
    Router::new()
        .route("/health", get(api_health))
        .route("/stores", get(api_stores))
        .route("/stores/{org}/{store}/index", get(api_index))
        .route("/stores/{org}/{store}/images", get(api_images))
        .route("/everyone", get(api_everyone))
        .route("/stores/{org}/{store}/marks", post(api_marks))
        .route("/stores/{org}/{store}/rebuild", post(api_rebuild))
        .route("/stores/{org}/{store}/sets-of/{id}", get(api_sets_of))
        .route("/stores/{org}/{store}/search", post(api_search))
        .route("/stores/{org}/{store}/videos", get(api_videos))
        .route("/stores/{org}/{store}/regions/{id}", get(api_regions))
        .route("/stores/{org}/{store}/poses/{id}", get(api_poses))
        .route("/thumb/{id}", get(api_thumb))
        .route("/media/{id}", get(api_media))
        .route("/facts/{id}", get(api_facts))
        .with_state(state)
}

fn check_store(store: &str) -> Result<(), Response> {
    if valid_store(store) { Ok(()) } else { Err(err(StatusCode::BAD_REQUEST, format!("`{store}` is not a store; a store is org/store"))) }
}

/// `?store=org/name` on a media route. An id can live in more than one store
/// (an export keeps the ids it copies), and pand answers a bare id held in
/// two stores with 400 ambiguous, so the page names the store whenever it
/// knows it.
#[derive(Deserialize)]
struct InStore {
    store: Option<String>,
}

/// The query string to hand pand: empty when no store was named, else
/// `?store=org/name` once the name is checked.
fn in_store(q: &InStore) -> Result<String, Response> {
    match q.store.as_deref() {
        None | Some("") => Ok(String::new()),
        Some(st) => check_store(st).map(|_| format!("?store={st}")),
    }
}

fn check(id: &str) -> Result<(), Response> {
    if valid_id(id) { Ok(()) } else { Err(err(StatusCode::BAD_REQUEST, format!("`{id}` is not an id"))) }
}

// ------------------------------------------------------------------ indexes

fn cache_path(s: &PanState, store: &str) -> PathBuf {
    s.data.join("index").join(format!("{}.json", store.replace('/', ".")))
}

/// Start building a store's index unless it is already being built. The
/// first time, the copy on disk is loaded so the page has something at once;
/// pand is asked anyway, because the copy may be days old.
fn ensure(s: &Arc<PanState>, store: &str) {
    {
        let slots = s.slots.lock().unwrap();
        if slots.get(store).is_some_and(|x| x.index.is_some()) {
            return;
        }
    }
    if !claim(s, store) {
        return;
    }
    let s = Arc::clone(s);
    let store = store.to_string();
    tokio::spawn(async move {
        let path = cache_path(&s, &store);
        if let Ok(Ok(Some(mut ix))) = tokio::task::spawn_blocking(move || {
            std::fs::read(&path).map(|b| serde_json::from_slice::<Index>(&b).ok())
        })
        .await
        {
            ix.reindex();
            install(&s, &store, ix, true);
        }
        rebuild(s, store).await;
    });
}

/// Ask pand for a fresh index and swap it in. The caller has claimed the
/// store (`claim`).
async fn rebuild(s: Arc<PanState>, store: String) {
    reading(&s, &store, true);
    // Start the changes clock before the listing is read, so a mark made
    // while it is being read comes in on the next poll instead of being
    // lost between the two. Seeing a change twice does no harm.
    let since = s.pand.changed(&store, "9999-01-01T00:00:00Z").await.ok().map(|(_, snap)| snap);
    match Index::build(&s.pand, &store).await {
        Ok(ix) => {
            s.slots.lock().unwrap().entry(store.clone()).or_default().since = since;
            let body = serde_json::to_vec(&ix);
            let path = cache_path(&s, &store);
            install(&s, &store, ix, false);
            reading(&s, &store, false);
            if let Ok(body) = body {
                let _ = tokio::task::spawn_blocking(move || {
                    if let Some(dir) = path.parent() {
                        std::fs::create_dir_all(dir)?;
                    }
                    let tmp = path.with_extension("json.tmp");
                    std::fs::write(&tmp, body)?;
                    std::fs::rename(&tmp, &path)
                })
                .await;
            }
        }
        Err(e) => {
            let mut slots = s.slots.lock().unwrap();
            let slot = slots.entry(store).or_default();
            slot.building = false;
            slot.error = Some(e);
            slot.end_read();
        }
    }
}

/// Swap an index in, with every mark Pan has not saved yet laid over it,
/// and every mark made while it was being read.
fn install(s: &PanState, store: &str, mut ix: Index, still_building: bool) {
    let mut slots = s.slots.lock().unwrap();
    for (id, m) in s.queue.pending_for(store) {
        apply(&mut ix, &id, m);
    }
    let slot = slots.entry(store.to_string()).or_default();
    for (id, m) in &slot.during {
        apply(&mut ix, id, *m);
    }
    slot.index = Some(Arc::new(RwLock::new(ix)));
    slot.building = still_building;
    slot.error = None;
    slot.unseen.clear();
    slot.unlisted.clear();
}

fn apply(ix: &mut Index, id: &str, m: Mark) {
    if let Some(&p) = ix.pos.get(id) {
        if let Some(r) = m.rating {
            ix.rating[p as usize] = r.min(5);
        }
        if let Some(f) = m.flag {
            ix.flag[p as usize] = f.signum();
        }
    }
}

/// Every minute, ask pand which images of each open store changed since
/// last time. That list carries new images too (Horae delivers them all
/// the time), and ratings and flags set anywhere else (the pan command,
/// another client), so both show up without reading the whole store again.
/// A store whose image count falls between polls has lost images, which no
/// changes list reports: that one is built again in full.
async fn watch(s: Arc<PanState>) {
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let Ok(h) = s.pand.get("/health").await else { continue };
        let counts: HashMap<String, u64> = h
            .get("counts")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|c| Some((c.get("store")?.as_str()?.to_string(), c.get("images")?.as_u64()?)))
                    .collect()
            })
            .unwrap_or_default();
        let mut shrunk = Vec::new();
        let mut fresh = Vec::new();
        {
            let mut slots = s.slots.lock().unwrap();
            for (store, slot) in slots.iter_mut().filter(|(_, x)| !x.building && x.index.is_some()) {
                let n = counts.get(store).copied();
                let fell = matches!((slot.counted, n), (Some(was), Some(now)) if now < was);
                if n.is_some() {
                    slot.counted = n;
                }
                match &slot.since {
                    _ if fell => shrunk.push(store.clone()),
                    Some(since) => fresh.push((store.clone(), since.clone())),
                    None => shrunk.push(store.clone()),
                }
            }
        }
        for store in shrunk {
            if claim(&s, &store) {
                rebuild(Arc::clone(&s), store).await;
            }
        }
        for (store, since) in fresh {
            take_changes(&s, &store, &since).await;
        }
    }
}

/// Lay pand's changed marks into the index, under the marks still waiting
/// to save (those are newer). An image the index has never seen is a new
/// one: only those are looked up, and laid in. `built` moves on only if
/// something differs, which is what tells an open page to reload.
async fn take_changes(s: &Arc<PanState>, store: &str, since: &str) {
    reading(s, store, true);
    let answer = s.pand.changed(store, since).await;
    // Marks made while pand was answering win over its answer, as do marks
    // it has not been handed yet.
    let (slot, mut pending, retry, unlisted) = {
        let mut slots = s.slots.lock().unwrap();
        let x = slots.entry(store.to_string()).or_default();
        let during: HashSet<String> = x.during.keys().cloned().collect();
        x.end_read();
        (x.index.clone(), during, std::mem::take(&mut x.unseen), x.unlisted.clone())
    };
    let (Ok((rows, snapshot)), Some(slot)) = (answer, slot) else {
        s.slots.lock().unwrap().entry(store.to_string()).or_default().unseen.extend(retry);
        return;
    };
    pending.extend(s.queue.pending_for(store).into_iter().map(|(id, _)| id));
    let mut new: HashMap<String, (u8, i8)> = retry;
    {
        let mut ix = slot.write().unwrap();
        let mut moved = false;
        for (id, rating, flag) in rows {
            let Some(&p) = ix.pos.get(&id) else {
                if !unlisted.contains(&id) {
                    new.insert(id, (rating, flag));
                }
                continue;
            };
            let p = p as usize;
            if pending.contains(&id) || (ix.rating[p] == rating && ix.flag[p] == flag) {
                continue;
            }
            ix.rating[p] = rating;
            ix.flag[p] = flag;
            moved = true;
        }
        new.retain(|id, _| !ix.pos.contains_key(id));
        if moved {
            ix.built = chrono::Utc::now().to_rfc3339();
        }
    }
    if let Some(x) = s.slots.lock().unwrap().get_mut(store) {
        x.since = Some(snapshot);
    }
    if !new.is_empty() {
        take_new(s, store, &slot, new).await;
    }
}

/// Look up the images a changes list named that the index has never seen,
/// and lay them in. Only those images are asked about, never the whole
/// store.
async fn take_new(s: &Arc<PanState>, store: &str, slot: &Arc<RwLock<Index>>, new: HashMap<String, (u8, i8)>) {
    let ids: Vec<String> = new.keys().cloned().collect();
    let (mut fresh, missing) = match Index::build_for(&s.pand, store, &ids).await {
        Ok(x) => x,
        Err(_) => {
            s.slots.lock().unwrap().entry(store.to_string()).or_default().unseen.extend(new);
            return;
        }
    };
    for (p, id) in fresh.ids.iter().enumerate() {
        if let Some(&(rating, flag)) = new.get(id) {
            fresh.rating[p] = rating;
            fresh.flag[p] = flag;
        }
    }
    let listed: HashSet<&String> = fresh.ids.iter().collect();
    let missing_set: HashSet<&String> = missing.iter().collect();
    let undated: Vec<String> =
        ids.iter().filter(|id| !listed.contains(id) && !missing_set.contains(id)).cloned().collect();
    let mut slots = s.slots.lock().unwrap();
    let x = slots.entry(store.to_string()).or_default();
    // A full build swapped in while pand was answering already has these.
    if x.building || !x.index.as_ref().is_some_and(|i| Arc::ptr_eq(i, slot)) {
        return;
    }
    let mut ix = slot.write().unwrap();
    let added = !fresh.ids.is_empty() || fresh.undated > 0;
    ix.add(fresh);
    for (id, m) in s.queue.pending_for(store) {
        apply(&mut ix, &id, m);
    }
    for (id, m) in &x.during {
        apply(&mut ix, id, *m);
    }
    if added {
        ix.built = chrono::Utc::now().to_rfc3339();
    }
    drop(ix);
    x.unseen.extend(missing.into_iter().filter_map(|id| new.get(&id).map(|&m| (id, m))));
    x.unlisted.extend(undated);
}

// --------------------------------------------------------------------- api

async fn api_health(State(s): S) -> Response {
    let q = s.queue.status();
    // Who pand takes this server's caller to be: who granted it, and the
    // service acting for them; null when no grant is in force.
    let (h, who, note) = tokio::join!(s.pand.get("/health"), s.pand.whoami(), s.pand.identity_note());
    let caller = who
        .ok()
        .and_then(|w| {
            let agent = w.get("caller")?.as_str()?.to_string();
            Some(json!({ "agent": agent, "actor": w.get("actor").cloned().unwrap_or(Value::Null) }))
        })
        .unwrap_or(Value::Null);
    match h {
        Ok(h) => Json(json!({
            "pand": { "ok": h.get("ok"), "version": h.get("version"), "uptime_secs": h.get("uptime_secs") },
            "pand_url": s.pand.url(),
            "queue": q,
            "caller": caller,
            "identity_note": note,
        }))
        .into_response(),
        Err(e) => Json(json!({ "pand": null, "pand_url": s.pand.url(), "error": e, "queue": q })).into_response(),
    }
}

/// Every store pand holds, named after the folder it lives in, with its
/// image count from pand's health.
async fn api_stores(State(s): S) -> Response {
    let (stores, health) = tokio::join!(s.pand.get("/stores"), s.pand.get("/health"));
    let stores = match stores {
        Ok(v) => v,
        Err(e) => return err(StatusCode::BAD_GATEWAY, e),
    };
    let counts: HashMap<String, Value> = health
        .ok()
        .and_then(|h| h.get("counts").cloned())
        .and_then(|c| c.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|c| Some((c.get("store")?.as_str()?.to_string(), c)))
        .collect();
    let Some(list) = stores.as_array() else {
        return err(StatusCode::BAD_GATEWAY, "pand's /stores is not a list");
    };
    let out: Vec<Value> = list
        .iter()
        .map(|st| {
            let part = |k: &str| st.get(k).and_then(Value::as_str).unwrap_or_default();
            let id = format!("{}/{}", part("org"), part("store"));
            let id = id.as_str();
            let root = st.get("root").and_then(Value::as_str).unwrap_or_default();
            let c = counts.get(id);
            let n = |k: &str| c.and_then(|c| c.get(k)).and_then(Value::as_u64);
            json!({
                "id": id,
                "name": store_name(root),
                "root": root,
                "is_default": st.get("is_default"),
                "images": n("images"),
                "captions": n("captions"),
                "embeddings": n("embeddings"),
            })
        })
        .collect();
    Json(out).into_response()
}

/// `/…/<squad>/<name>/.pan` is the store of `<name>`; a bare `.pan` in a home folder
/// is the machine's default store.
fn store_name(root: &str) -> String {
    let trimmed = root.trim_end_matches('/');
    match trimmed.strip_suffix("/.pan") {
        Some(parent) => {
            let home = std::env::var("HOME").unwrap_or_default();
            if !home.is_empty() && parent == home {
                "~/.pan".into()
            } else {
                parent.rsplit('/').next().unwrap_or(parent).to_string()
            }
        }
        None => trimmed.rsplit('/').next().unwrap_or(trimmed).to_string(),
    }
}

/// Where a store's index stands, and its sets.
async fn api_index(State(s): S, AxPath((org, store)): AxPath<(String, String)>) -> Response {
    let store = format!("{org}/{store}");
    if let Err(r) = check_store(&store) {
        return r;
    }
    ensure(&s, &store);
    let slots = s.slots.lock().unwrap();
    let slot = slots.get(&store);
    let building = slot.is_some_and(|x| x.building);
    let error = slot.and_then(|x| x.error.clone());
    let Some(ix) = slot.and_then(|x| x.index.clone()) else {
        return Json(json!({ "store": store, "ready": false, "building": building, "error": error })).into_response();
    };
    let ix = ix.read().unwrap();
    Json(json!({
        "store": store,
        "ready": true,
        "building": building,
        "error": error,
        "built": ix.built,
        "count": ix.ids.len(),
        "undated": ix.undated,
        "first": ix.t.first(),
        "last": ix.t.last(),
        "sets": ix.sets,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct EveryoneQuery {
    /// Unix seconds: only images made at or after this. None is from the start.
    since: Option<i64>,
    /// Unix seconds: only images made at or before this. None is up to now.
    /// A fixed end lets a curation pass work through a frozen range while new
    /// renders keep arriving (per goodlux).
    until: Option<i64>,
}

/// Every store's images in one timeline, oldest first, between `since` and
/// `until`, so
/// a pass can be made over everyone's pictures at once (per goodlux). Each
/// image carries its store (`si`, a position in `stores`), because an id is
/// only an address together with its store, and marks go to that store.
/// Stores whose index is not read yet are named in `waiting`; asking again
/// later brings them in.
async fn api_everyone(State(s): S, Query(q): Query<EveryoneQuery>) -> Response {
    let list = match s.pand.get("/stores").await {
        Ok(v) => v,
        Err(e) => return err(StatusCode::BAD_GATEWAY, e),
    };
    let Some(list) = list.as_array() else {
        return err(StatusCode::BAD_GATEWAY, "pand's /stores is not a list");
    };
    let names: Vec<String> = list
        .iter()
        .filter_map(|st| Some(format!("{}/{}", st.get("org")?.as_str()?, st.get("store")?.as_str()?)))
        .filter(|st| valid_store(st))
        .collect();
    let mut ready = Vec::new();
    let mut waiting = Vec::new();
    for st in names {
        ensure(&s, &st);
        let slots = s.slots.lock().unwrap();
        match slots.get(&st).and_then(|x| x.index.clone()) {
            Some(ix) => ready.push(ix),
            None => waiting.push(st),
        }
    }
    let guards: Vec<_> = ready.iter().map(|ix| ix.read().unwrap()).collect();
    let parts: Vec<&Index> = guards.iter().map(|g| &**g).collect();
    let mut out = merge_range(&parts, q.since.unwrap_or(i64::MIN), q.until.unwrap_or(i64::MAX));
    out["waiting"] = json!(waiting);
    Json(out).into_response()
}

/// The images of several indexes made from `since` to `until`, both ends
/// included, merged into one time order, oldest first, in the columns a
/// store's images come in, plus each image's store. Images made at the same
/// second keep their store's order.
fn merge_range(parts: &[&Index], since: i64, until: i64) -> Value {
    let mut rows: Vec<(i64, u32, u32)> = Vec::new();
    for (k, ix) in parts.iter().enumerate() {
        let start = ix.t.partition_point(|&t| t < since);
        let end = ix.t.partition_point(|&t| t <= until).max(start);
        rows.extend((start..end).map(|p| (ix.t[p], k as u32, p as u32)));
    }
    rows.sort_by_key(|&(t, k, p)| (t, k, p));
    let at = |&(_, k, p): &(i64, u32, u32)| (parts[k as usize], p as usize);
    json!({
        "store": "everyone",
        "set": null,
        "built": parts.iter().map(|ix| ix.built.as_str()).min().unwrap_or_default(),
        "since": if since == i64::MIN { None } else { Some(since) },
        "until": if until == i64::MAX { None } else { Some(until) },
        "stores": parts.iter().map(|ix| &ix.store).collect::<Vec<_>>(),
        "si": rows.iter().map(|r| r.1).collect::<Vec<_>>(),
        "ids": rows.iter().map(|r| { let (ix, p) = at(r); &ix.ids[p] }).collect::<Vec<_>>(),
        "t": rows.iter().map(|r| r.0).collect::<Vec<_>>(),
        "rating": rows.iter().map(|r| { let (ix, p) = at(r); ix.rating[p] }).collect::<Vec<_>>(),
        "flag": rows.iter().map(|r| { let (ix, p) = at(r); ix.flag[p] }).collect::<Vec<_>>(),
    })
}

#[derive(Deserialize)]
struct ImagesQuery {
    set: Option<String>,
}

/// The images of a store, or of one set in it, in time order. Columns, not
/// rows: 200,000 images is a few megabytes this way.
async fn api_images(State(s): S, AxPath((org, store)): AxPath<(String, String)>, Query(q): Query<ImagesQuery>) -> Response {
    let store = format!("{org}/{store}");
    if let Err(r) = check_store(&store) {
        return r;
    }
    let ix = {
        let slots = s.slots.lock().unwrap();
        slots.get(&store).and_then(|x| x.index.clone())
    };
    let Some(ix) = ix else {
        ensure(&s, &store);
        return err(StatusCode::SERVICE_UNAVAILABLE, "this store's index is still being built");
    };
    let ix = ix.read().unwrap();
    let pick: Vec<usize> = match q.set.as_deref().filter(|x| !x.is_empty()) {
        None => (0..ix.ids.len()).collect(),
        Some(set) => match ix.set_position(set) {
            Some(k) => ix.members[k].iter().map(|&p| p as usize).collect(),
            None => return err(StatusCode::NOT_FOUND, format!("no set `{set}` in store {store}")),
        },
    };
    Json(json!({
        "store": store,
        "set": q.set,
        "built": ix.built,
        "ids": pick.iter().map(|&p| &ix.ids[p]).collect::<Vec<_>>(),
        "t": pick.iter().map(|&p| ix.t[p]).collect::<Vec<_>>(),
        "rating": pick.iter().map(|&p| ix.rating[p]).collect::<Vec<_>>(),
        "flag": pick.iter().map(|&p| ix.flag[p]).collect::<Vec<_>>(),
    }))
    .into_response()
}

#[derive(Deserialize)]
struct SearchBody {
    /// Words, embedded by pand's text model.
    text: Option<String>,
    /// Or an image of this store whose own vector is the query.
    like: Option<String>,
    /// Search only inside this set of the store.
    set: Option<String>,
    k: Option<usize>,
}

/// The most hits one search lists.
const SEARCH_MAX: usize = 1000;
const SEARCH_DEFAULT: usize = 200;

/// Nothing that could end an IRI or a SPARQL term.
fn plain_iri_part(s: &str) -> bool {
    !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || "<>\"{}|^`\\".contains(c))
}

/// The pand search body for one store: `text` or `like`, held to one set
/// when asked. Exactly one of text and like.
fn search_request(store: &str, b: &SearchBody) -> Result<Value, String> {
    let k = b.k.unwrap_or(SEARCH_DEFAULT).clamp(1, SEARCH_MAX);
    let mut q = json!({ "store": store, "k": k });
    match (b.text.as_deref().map(str::trim).filter(|t| !t.is_empty()), b.like.as_deref().filter(|l| !l.is_empty())) {
        (Some(t), None) if t.chars().count() <= 500 => q["text"] = json!(t),
        (Some(_), None) => return Err("the words are too long; 500 characters at most".into()),
        (None, Some(l)) if valid_id(l) => q["like"] = json!(l),
        (None, Some(l)) => return Err(format!("`{l}` is not an id")),
        _ => return Err("give text or like, one of them".into()),
    }
    if let Some(set) = b.set.as_deref().filter(|x| !x.is_empty()) {
        if !plain_iri_part(set) {
            return Err(format!("`{set}` is not a set"));
        }
        q["where"] = json!(format!("?s <{PAN}relatedToId> <{}> .", iri(store, "ImageSet", set)));
    }
    Ok(q)
}

/// Pan's vector search over one store, or one set in it, nearest first. The
/// answer has the same columns as `images`, plus each hit's score, so the
/// page shows it like a set. Hits the listing does not hold (no date yet)
/// are counted, not shown.
async fn api_search(State(s): S, AxPath((org, store)): AxPath<(String, String)>, Json(b): Json<SearchBody>) -> Response {
    let store = format!("{org}/{store}");
    if let Err(r) = check_store(&store) {
        return r;
    }
    let ix = {
        let slots = s.slots.lock().unwrap();
        slots.get(&store).and_then(|x| x.index.clone())
    };
    let Some(ix) = ix else {
        ensure(&s, &store);
        return err(StatusCode::SERVICE_UNAVAILABLE, "this store's index is still being built");
    };
    if let Some(set) = b.set.as_deref().filter(|x| !x.is_empty()) {
        if ix.read().unwrap().set_position(set).is_none() {
            return err(StatusCode::NOT_FOUND, format!("no set `{set}` in store {store}"));
        }
    }
    let q = match search_request(&store, &b) {
        Ok(q) => q,
        Err(e) => return err(StatusCode::BAD_REQUEST, e),
    };
    let answer = match s.pand.post_json("/search", q).await {
        Ok(v) => v,
        Err(e) => return err(StatusCode::BAD_GATEWAY, e),
    };
    let hits: Vec<(String, f64)> = answer["hits"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|h| {
                    let id = h["id"].as_str()?;
                    let id = id.trim_start_matches('<').trim_end_matches('>');
                    let id = id.strip_prefix("pan/Image/").or_else(|| local(id, "Image"))?;
                    Some((id.to_string(), h["score"].as_f64().unwrap_or(0.0)))
                })
                .collect()
        })
        .unwrap_or_default();
    let ix = ix.read().unwrap();
    let mut pick = Vec::new();
    let mut scores = Vec::new();
    for (id, score) in &hits {
        if let Some(&p) = ix.pos.get(id) {
            pick.push(p as usize);
            scores.push(*score);
        }
    }
    Json(json!({
        "store": store,
        "set": b.set,
        "built": ix.built,
        "ids": pick.iter().map(|&p| &ix.ids[p]).collect::<Vec<_>>(),
        "t": pick.iter().map(|&p| ix.t[p]).collect::<Vec<_>>(),
        "rating": pick.iter().map(|&p| ix.rating[p]).collect::<Vec<_>>(),
        "flag": pick.iter().map(|&p| ix.flag[p]).collect::<Vec<_>>(),
        "scores": scores,
        "unlisted": hits.len() - pick.len(),
    }))
    .into_response()
}

/// Which sets of the store hold this image: the right panel's "Sets", and
/// how a set is opened on the image already under the cursor.
async fn api_sets_of(State(s): S, AxPath((org, store, id)): AxPath<(String, String, String)>) -> Response {
    let store = format!("{org}/{store}");
    if let Err(r) = check_store(&store).and_then(|_| check(&id)) {
        return r;
    }
    let ix = {
        let slots = s.slots.lock().unwrap();
        slots.get(&store).and_then(|x| x.index.clone())
    };
    let Some(ix) = ix else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "this store's index is still being built");
    };
    let ix = ix.read().unwrap();
    Json(json!({ "id": id, "sets": ix.sets_of(&id) })).into_response()
}

#[derive(Deserialize)]
struct MarkBody {
    ids: Vec<String>,
    rating: Option<u8>,
    flag: Option<i8>,
}

/// A key press. Answered as soon as it is on disk in the queue; pand gets
/// it a moment later.
async fn api_marks(State(s): S, AxPath((org, store)): AxPath<(String, String)>, Json(b): Json<MarkBody>) -> Response {
    let store = format!("{org}/{store}");
    if let Err(r) = check_store(&store) {
        return r;
    }
    if b.rating.is_some_and(|r| r > 5) {
        return err(StatusCode::BAD_REQUEST, "rating is 0 to 5");
    }
    if b.flag.is_some_and(|f| !(-1..=1).contains(&f)) {
        return err(StatusCode::BAD_REQUEST, "flag is -1 (reject), 0 (none) or 1 (pick)");
    }
    if b.rating.is_none() && b.flag.is_none() {
        return err(StatusCode::BAD_REQUEST, "nothing to mark: give rating or flag");
    }
    for id in &b.ids {
        if let Err(r) = check(id) {
            return r;
        }
    }
    let m = Mark { rating: b.rating, flag: b.flag };
    let mut slots = s.slots.lock().unwrap();
    let slot = slots.get_mut(&store);
    let ix = slot.as_ref().and_then(|x| x.index.clone());
    let mut during = slot.filter(|x| x.readers > 0).map(|x| &mut x.during);
    for id in &b.ids {
        if let Err(e) = s.queue.push(&store, id, m) {
            return err(StatusCode::INTERNAL_SERVER_ERROR, format!("could not write the save queue: {e}"));
        }
        if let Some(d) = during.as_deref_mut() {
            let merged = d.get(id).copied().unwrap_or_default().then(m);
            d.insert(id.clone(), merged);
        }
        if let Some(ix) = &ix {
            apply(&mut ix.write().unwrap(), id, m);
        }
    }
    drop(slots);
    Json(json!({ "ok": true, "queue": s.queue.status() })).into_response()
}

async fn api_rebuild(State(s): S, AxPath((org, store)): AxPath<(String, String)>) -> Response {
    let store = format!("{org}/{store}");
    if let Err(r) = check_store(&store) {
        return r;
    }
    if claim(&s, &store) {
        tokio::spawn(rebuild(Arc::clone(&s), store));
    }
    Json(json!({ "ok": true })).into_response()
}

/// Image bytes never change under an id (a rating rewrites the file's
/// metadata, not its pixels), so the browser may keep them as long as it
/// likes. That is what makes the second look at an image free.
async fn pass_bytes(s: &PanState, path: String) -> Response {
    match s.pand.bytes(&path).await {
        Ok((b, ct)) => (
            [(header::CONTENT_TYPE, ct), (header::CACHE_CONTROL, "private, max-age=31536000, immutable".into())],
            b,
        )
            .into_response(),
        Err((code, msg)) => err(StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_GATEWAY), msg),
    }
}

async fn api_thumb(State(s): S, AxPath(id): AxPath<String>, Query(q): Query<InStore>) -> Response {
    let st = match check(&id).and_then(|_| in_store(&q)) {
        Ok(st) => st,
        Err(r) => return r,
    };
    pass_bytes(&s, format!("/media/{id}/thumbnail{st}")).await
}

/// The full file, streamed. Images and videos alike: a video needs the
/// browser's Range requests answered (Safari will not play one otherwise),
/// and nothing here should hold megabytes in memory to pass them on.
async fn api_media(State(s): S, AxPath(id): AxPath<String>, Query(q): Query<InStore>, headers: HeaderMap) -> Response {
    let st = match check(&id).and_then(|_| in_store(&q)) {
        Ok(st) => st,
        Err(r) => return r,
    };
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    match s.pand.stream(&format!("/media/{id}{st}"), range).await {
        Ok(r) => {
            let status = StatusCode::from_u16(r.status().as_u16()).unwrap_or(StatusCode::OK);
            let mut out = Response::builder().status(status);
            for h in ["content-type", "content-length", "content-range", "accept-ranges"] {
                if let Some(v) = r.headers().get(h) {
                    out = out.header(h, v.as_bytes());
                }
            }
            out = out.header(header::CACHE_CONTROL, "private, max-age=31536000, immutable");
            out.body(Body::from_stream(r.bytes_stream())).unwrap_or_else(|e| err(StatusCode::BAD_GATEWAY, e.to_string()))
        }
        Err((code, msg)) => err(StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_GATEWAY), msg),
    }
}

async fn api_videos(State(s): S, AxPath((org, store)): AxPath<(String, String)>) -> Response {
    let store = format!("{org}/{store}");
    if let Err(r) = check_store(&store) {
        return r;
    }
    match videos::list(&s.pand, &store).await {
        Ok(mut v) => {
            // A mark not yet saved in Pan is the truth here, as for images:
            // otherwise a clip just starred would lose its stars on the next
            // refresh, until the queue caught up.
            let pending: HashMap<String, Mark> = s.queue.pending_for(&store).into_iter().collect();
            for clip in &mut v.videos {
                if let Some(m) = pending.get(&clip.id) {
                    if let Some(r) = m.rating {
                        clip.rating = r.min(5);
                    }
                    if let Some(f) = m.flag {
                        clip.flag = f.signum();
                    }
                }
            }
            Json(v).into_response()
        }
        Err(e) => err(StatusCode::BAD_GATEWAY, e),
    }
}

/// What SAM 3 found in one image, for the loupe's overlay.
async fn api_regions(State(s): S, AxPath((org, store, id)): AxPath<(String, String, String)>) -> Response {
    let store = format!("{org}/{store}");
    if let Err(r) = check_store(&store).and_then(|_| check(&id)) {
        return r;
    }
    match regions::of(&s.pand, &store, &id).await {
        Ok(r) => Json(r).into_response(),
        Err(e) => err(StatusCode::BAD_GATEWAY, e),
    }
}

/// The people the pose stage found in one image, for the loupe's overlay.
async fn api_poses(State(s): S, AxPath((org, store, id)): AxPath<(String, String, String)>) -> Response {
    let store = format!("{org}/{store}");
    if let Err(r) = check_store(&store).and_then(|_| check(&id)) {
        return r;
    }
    match poses::of(&s.pand, &store, &id).await {
        Ok(r) => Json(r).into_response(),
        Err(e) => err(StatusCode::BAD_GATEWAY, e),
    }
}

async fn api_facts(State(s): S, AxPath(id): AxPath<String>, Query(q): Query<InStore>) -> Response {
    let st = match check(&id).and_then(|_| in_store(&q)) {
        Ok(st) => st,
        Err(r) => return r,
    };
    match s.pand.get(&format!("/media/{id}/facts{st}")).await {
        Ok(v) => Json(v).into_response(),
        // An id pand does not know is a 404 here too, not a broken pand: the
        // find box tells the two apart.
        Err(e) if e.contains(": 404 ") => err(StatusCode::NOT_FOUND, e),
        Err(e) => err(StatusCode::BAD_GATEWAY, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(text: Option<&str>, like: Option<&str>, set: Option<&str>) -> SearchBody {
        SearchBody { text: text.map(String::from), like: like.map(String::from), set: set.map(String::from), k: None }
    }

    fn ix(store: &str, rows: &[(&str, i64, i8)]) -> Index {
        Index {
            store: store.into(),
            ids: rows.iter().map(|r| r.0.into()).collect(),
            t: rows.iter().map(|r| r.1).collect(),
            rating: rows.iter().map(|_| 0).collect(),
            flag: rows.iter().map(|r| r.2).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn everyone_merges_stores_in_time_and_keeps_each_image_store() {
        let a = ix("o/a", &[("a1", 10, 0), ("a2", 30, 1), ("a3", 50, 0)]);
        let b = ix("o/b", &[("b1", 20, 0), ("b2", 30, -1), ("b3", 40, 0)]);
        let all = merge_range(&[&a, &b], i64::MIN, i64::MAX);
        assert_eq!(all["ids"], json!(["a1", "b1", "a2", "b2", "b3", "a3"]));
        assert_eq!(all["si"], json!([0, 1, 0, 1, 1, 0]));
        assert_eq!(all["flag"], json!([0, 0, 1, -1, 0, 0]));
        assert_eq!(all["stores"], json!(["o/a", "o/b"]));
        assert_eq!(all["since"], Value::Null);
        let late = merge_range(&[&a, &b], 30, i64::MAX);
        assert_eq!(late["ids"], json!(["a2", "b2", "b3", "a3"]));
        assert_eq!(late["t"], json!([30, 30, 40, 50]));
        assert_eq!(late["since"], 30);
        assert_eq!(late["until"], Value::Null);
        let window = merge_range(&[&a, &b], 20, 40);
        assert_eq!(window["ids"], json!(["b1", "a2", "b2", "b3"]));
        assert_eq!(window["until"], 40);
        assert_eq!(merge_range(&[&a, &b], 45, 30)["ids"], json!([]));
        assert_eq!(merge_range(&[], 0, i64::MAX)["ids"], json!([]));
    }

    #[test]
    fn a_search_takes_words_or_an_image_and_stays_in_its_set() {
        let q = search_request("o/s", &body(Some(" a lighthouse "), None, None)).unwrap();
        assert_eq!(q["text"], "a lighthouse");
        assert_eq!(q["store"], "o/s");
        assert_eq!(q["k"], SEARCH_DEFAULT);
        assert!(q.get("where").is_none());
        let q = search_request("o/s", &body(None, Some("abc123"), Some("w-set"))).unwrap();
        assert_eq!(q["like"], "abc123");
        assert_eq!(q["where"], format!("?s <{PAN}relatedToId> <https://subtexture.org/o/s/pan/ImageSet/w-set> ."));
        assert!(search_request("o/s", &body(Some("x"), Some("abc"), None)).is_err());
        assert!(search_request("o/s", &body(Some("  "), None, None)).is_err());
        assert!(search_request("o/s", &body(None, Some("a b"), None)).is_err());
        assert!(search_request("o/s", &body(Some("x"), None, Some("a> . ?s ?p ?o"))).is_err());
    }

    #[test]
    fn names_the_store_for_pand_only_when_given_one() {
        let q = |s: Option<&str>| in_store(&InStore { store: s.map(String::from) });
        assert_eq!(q(None).ok().as_deref(), Some(""));
        assert_eq!(q(Some("")).ok().as_deref(), Some(""));
        assert_eq!(q(Some("org/name")).ok().as_deref(), Some("?store=org/name"));
        assert!(q(Some("org/name&x=1")).is_err());
        assert!(q(Some("nostore")).is_err());
    }

    #[test]
    fn names_stores_by_folder() {
        assert_eq!(store_name("/srv/repos/squad/alpha/.pan"), "alpha");
        assert_eq!(store_name("/somewhere/else/pan-store"), "pan-store");
        if let Ok(home) = std::env::var("HOME") {
            assert_eq!(store_name(&format!("{home}/.pan")), "~/.pan");
        }
    }
}
