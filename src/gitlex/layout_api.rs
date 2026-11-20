//! Serving the Whole Soul layout, and caching it against the commit it was
//! built from.
//!
//! Cache the expensive and derived, never the authoritative. The store is the
//! truth; this cache exists so a soul that has not changed does not pay to be
//! laid out twice.
//!
//! **Every cache entry carries the repo's identity and the HEAD it was built
//! from, and is thrown away when either changes.** A cached figure presented
//! as current is the defect that produced four separate bugs on 2026-08-27,
//! including an axis that showed an 18-day-old snapshot as "now". The
//! metadata says when it was built and whether it came from cache, so the
//! page can say so too.
//!
//! The cache is keyed on the repo's squad and username, not on a hash of the
//! path. A path is where a repo is sitting today; the name is which repo it
//! is. Key on the path and every `mv` silently orphans the cache. (It was
//! keyed on the genesis sha until gitlexd stopped sending one, 2026-11-20.)

use super::layout::{self, Layout};
use super::sparql::SparqlClient;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Bumped whenever the *shape or values* of a computed layout change, not
/// just its inputs.
///
/// The cache is keyed by HEAD, which correctly invalidates when the repo
/// moves — but a change to the layout code itself moves nothing, so every
/// already-cached soul would keep serving the old geometry with no way to
/// tell. Halving the node sizes was exactly that: a change no key could see.
/// A cache that cannot notice its own producer changed is the same defect as
/// a figure that was correct when computed and wrong when read.
const LAYOUT_VERSION: u32 = 9;

pub struct Cached {
    pub meta_json: String,
    pub data: Vec<u8>,
}

/// One folder per repo, named by its key with the slash made a dot.
fn dir_for(cache_root: &Path, key: &str) -> PathBuf {
    cache_root.join(key.replace('/', "."))
}

fn paths(cache_root: &Path, key: &str, head: &str) -> (PathBuf, PathBuf) {
    let d = dir_for(cache_root, key);
    (
        d.join(format!("layout-v{LAYOUT_VERSION}-{head}.json")),
        d.join(format!("layout-v{LAYOUT_VERSION}-{head}.bin")),
    )
}

pub fn load(cache_root: &Path, key: &str, head: &str) -> Option<Cached> {
    let (m, b) = paths(cache_root, key, head);
    let meta_json = std::fs::read_to_string(&m).ok()?;
    let data = std::fs::read(&b).ok()?;
    Some(Cached { meta_json, data })
}

pub fn store(cache_root: &Path, key: &str, head: &str, l: &Layout) -> Result<String, String> {
    let d = dir_for(cache_root, key);
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let meta_json = serde_json::to_string(&l.meta).map_err(|e| e.to_string())?;
    let (m, b) = paths(cache_root, key, head);
    std::fs::write(&m, &meta_json).map_err(|e| e.to_string())?;
    std::fs::write(&b, &l.data).map_err(|e| e.to_string())?;

    // A layout built from a HEAD that is no longer current is dead weight,
    // not history — the store it described has moved on. Sweep siblings.
    if let Ok(rd) = std::fs::read_dir(&d) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("layout-")
                && (!name.contains(head) || !name.starts_with(&format!("layout-v{LAYOUT_VERSION}-")))
            {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(meta_json)
}

/// Ask the daemon for everything one soul's layout needs, in parallel, then
/// compute it. Keyed and dated by the commit the store was built up to
/// (`synced_to`), which is the moment every query here describes.
pub async fn build_from_server(
    http: &reqwest::Client,
    soul_base: &str,
    key: &str,
    root: &str,
    store_head: &str,
    commits_behind: Option<usize>,
) -> Result<Layout, String> {
    let c = SparqlClient::for_soul(http.clone(), soul_base.to_string());
    let sh = store_head.to_string();
    let tree = c.query::<layout::PathRow>(&layout::q_filetree(&sh)).await?;
    if tree.is_empty() {
        return Err(format!(
            "the store has no file tree for commit {} — ask gitlexd to sync this soul",
            &sh[..sh.len().min(8)]
        ));
    }
    if !tree.iter().any(|r| {
        let l = r.path.to_ascii_lowercase();
        (l.ends_with(".md") || l.ends_with(".markdown")) && !r.path.starts_with(".lex/")
    }) {
        return Err(format!(
            "this repo has no markdown documents — its {} tracked files are all code, data or git-lex's own",
            tree.len()
        ));
    }

    // Which files every commit touched, up to the commit the store was built
    // from. git-lex-ui ran `git log --name-only` in the repo for this; this
    // section may not touch the repo, so it waits for gitlexd to serve it
    // (asked of w4r3z 2026-11-06 as G3). Until then the spiral cannot be
    // dated, and says so rather than guessing.
    let history = history_from_daemon(&c).await?;

    let (qo, qe, qlb, qa, qt, qd, ql) = (
        layout::q_ordinals(),
        layout::q_edges(),
        layout::q_link_born(),
        layout::q_alias(),
        layout::q_types(),
        layout::q_dates(),
        layout::q_labels(),
    );
    let (ords, edges, link_born, aliases, types, dates, labels) = tokio::join!(
        c.query::<layout::OrdinalRow>(&qo),
        c.query::<layout::EdgeRow>(&qe),
        c.query::<layout::LinkBornRow>(&qlb),
        c.query::<layout::AliasRow>(&qa),
        c.query::<layout::TypeRow>(&qt),
        c.query::<layout::DateRow>(&qd),
        c.query::<layout::LabelRow>(&ql),
    );
    // Without ordinals nothing can be dated, and every document would sit on
    // the rim looking new. That is a failure to report, not a picture.
    let ords = ords?;
    if ords.is_empty() {
        return Err("the store records no commits — ask gitlexd to sync this soul".to_string());
    }

    Ok(layout::build_base(
        key,
        store_head,
        root,
        tree,
        &history,
        ords,
        edges.unwrap_or_default(),
        link_born.unwrap_or_default(),
        aliases.unwrap_or_default(),
        // Missing types cost colour, not the picture: every file still draws,
        // coloured by folder.
        types.unwrap_or_default(),
        dates.unwrap_or_default(),
        labels.unwrap_or_default(),
        Some(sh),
        commits_behind,
    ))
}

/// Per-path history (which commits touched each file) from gitlexd. Not
/// served yet; see `build_from_server`.
async fn history_from_daemon(_c: &SparqlClient) -> Result<HashMap<String, layout::PathHistory>, String> {
    Err("this soul cannot be drawn here yet: the spiral dates every document by the commits \
         that touched it, and gitlexd does not serve that history yet (requested from w4r3z \
         on 2026-11-06). git-lex-ui still draws it until then."
        .to_string())
}
