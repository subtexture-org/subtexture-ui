//! Serving the Whole Soul layout, and caching it against the commit it was
//! built from.
//!
//! Cache the expensive and derived, never the authoritative. The store is the
//! truth; this cache exists so a soul that has not changed does not pay to be
//! laid out twice.
//!
//! **Every cache entry carries the repo's identity and the HEAD it was built
//! from, and is thrown away when either changes.** A cached figure presented
//! as current is the defect that once produced four separate bugs in a day,
//! including an axis that showed an 18-day-old snapshot as "now". The
//! metadata says when it was built and whether it came from cache, so the
//! page can say so too.
//!
//! The cache is keyed on the repo's squad and username, not on a hash of the
//! path. A path is where a repo is sitting today; the name is which repo it
//! is. Key on the path and every `mv` silently orphans the cache. (It was
//! keyed on the genesis sha until gitlexd stopped sending one.)

use super::layout::{self, Layout};
use super::daemon::Daemon;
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
const LAYOUT_VERSION: u32 = 10;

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
    lexd: &Daemon,
    soul_base: &str,
    key: &str,
    root: &str,
    store_head: &str,
    commits_behind: Option<usize>,
) -> Result<Layout, String> {
    let c = SparqlClient::for_soul(lexd.clone(), soul_base.to_string());
    let sh = store_head.to_string();

    // The commits; every file at the synced commit with when it was born and
    // how often it was touched; and the commit each link first appeared in.
    // All three from gitlexd, which reads the repo's history so this section
    // never has to.
    let (commits, files, born) = tokio::join!(
        history_get::<CommitRow>(lexd, soul_base, "commits", store_head),
        history_get::<FileRow>(lexd, soul_base, "paths", store_head),
        history_get::<BornRow>(lexd, soul_base, "link-birthdays", store_head),
    );
    let (commits, files, born) = (commits?, files?, born?);
    let link_born = born
        .into_iter()
        .map(|b| layout::LinkBornRow { from: b.from, predicate: b.predicate, target: b.target, born: b.born.to_string() })
        .collect();
    if commits.is_empty() {
        return Err("the store records no commits — ask gitlexd to sync this soul".to_string());
    }
    let (ords, dates, tree, history) = from_history(commits, files);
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

    let (qe, qa, qt, ql) = (
        layout::q_edges(),
        layout::q_alias(),
        layout::q_types(),
        layout::q_labels(),
    );
    let (edges, aliases, types, labels) = tokio::join!(
        c.query::<layout::EdgeRow>(&qe),
        c.query::<layout::AliasRow>(&qa),
        c.query::<layout::TypeRow>(&qt),
        c.query::<layout::LabelRow>(&ql),
    );

    Ok(layout::build_base(
        key,
        store_head,
        root,
        tree,
        &history,
        ords,
        edges.unwrap_or_default(),
        link_born,
        aliases.unwrap_or_default(),
        // Missing types cost colour, not the picture: every file still draws,
        // coloured by folder.
        types.unwrap_or_default(),
        dates,
        labels.unwrap_or_default(),
        Some(sh),
        commits_behind,
    ))
}

/// One commit as gitlexd's `/commits` gives it: the store's ordinal and the
/// author date, oldest first.
#[derive(serde::Deserialize)]
struct CommitRow {
    id: String,
    ord: i64,
    when: String,
}

/// One file at the synced commit as `/paths` gives it: the ordinal of the
/// commit it first appeared in at this path (renames not followed), and how
/// many commits touched it.
#[derive(serde::Deserialize)]
struct FileRow {
    path: String,
    born: i64,
    commits: u32,
}

/// One link as `/link-birthdays` gives it, in full IRIs, with the ordinal of
/// the commit it first appeared in.
#[derive(serde::Deserialize)]
struct BornRow {
    from: String,
    predicate: String,
    target: String,
    born: i64,
}

/// How long to wait for gitlexd to finish dating a soul's links the first
/// time it is asked (202), before telling the page to come back.
const BUILDING_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// GET one of gitlexd's history routes. The answer must describe the commit
/// the layout is being built for (`X-Git-Lex-Head`): a store that synced in
/// between would mix two moments in one picture and be cached under the
/// wrong one. A 202 means gitlexd is still building the answer: ask again
/// each second for a while.
async fn history_get<T: serde::de::DeserializeOwned>(
    lexd: &Daemon,
    soul_base: &str,
    route: &str,
    store_head: &str,
) -> Result<Vec<T>, String> {
    let started = std::time::Instant::now();
    let r = loop {
        let url = format!("{soul_base}/{route}");
        let r = lexd
            .send(|| lexd.http().get(&url))
            .await
            .map_err(|e| format!("gitlexd /{route} failed: {e}"))?;
        if r.status().as_u16() != 202 {
            break r;
        }
        if started.elapsed() >= BUILDING_WAIT {
            return Err("gitlexd is still dating this soul's links for the first time — reload in a minute".to_string());
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    };
    match r.status().as_u16() {
        200 => {}
        404 => return Err(format!("this gitlexd has no /{route} route yet — it needs a git-lex with the spiral routes")),
        409 => return Err("this soul has not been synced yet — ask gitlexd to sync it".to_string()),
        c => return Err(format!("gitlexd /{route} answered {c}: {}", r.text().await.unwrap_or_default().trim())),
    }
    if r.headers().get("x-git-lex-head").and_then(|v| v.to_str().ok()).is_some_and(|h| h != store_head) {
        return Err("the soul synced while its spiral was being drawn — reload to draw the new one".to_string());
    }
    r.json().await.map_err(|e| format!("gitlexd /{route} sent an unexpected shape: {e}"))
}

/// gitlexd's answers in the shapes the layout reads: commit ordinals, dates,
/// the file tree, and each file's history keyed by the sha it was born in.
#[allow(clippy::type_complexity)]
fn from_history(
    commits: Vec<CommitRow>,
    files: Vec<FileRow>,
) -> (Vec<layout::OrdinalRow>, Vec<layout::DateRow>, Vec<layout::PathRow>, HashMap<String, layout::PathHistory>) {
    let sha_of: HashMap<i64, &str> = commits.iter().map(|c| (c.ord, c.id.as_str())).collect();
    let mut history = HashMap::new();
    let mut tree = Vec::with_capacity(files.len());
    for f in files {
        if let Some(sha) = sha_of.get(&f.born) {
            history.insert(f.path.clone(), layout::PathHistory { first_sha: sha.to_string(), commits: f.commits });
        }
        tree.push(layout::PathRow { path: f.path });
    }
    let ords = commits.iter().map(|c| layout::OrdinalRow { id: c.id.clone(), ord: c.ord.to_string() }).collect();
    let dates = commits.into_iter().map(|c| layout::DateRow { ord: c.ord.to_string(), when: c.when }).collect();
    (ords, dates, tree, history)
}

#[cfg(test)]
mod history_tests {
    use super::*;

    #[test]
    fn a_file_is_dated_by_the_commit_its_born_ordinal_names() {
        let commits = vec![
            CommitRow { id: "aaa".into(), ord: 0, when: "2026-01-01T00:00:00-08:00".into() },
            CommitRow { id: "bbb".into(), ord: 1, when: "2026-01-02T00:00:00-08:00".into() },
        ];
        let files = vec![
            FileRow { path: "Soul/Note/a.md".into(), born: 0, commits: 2 },
            FileRow { path: "Soul/Note/b.md".into(), born: 1, commits: 1 },
            FileRow { path: "Soul/Note/c.md".into(), born: 7, commits: 1 },
        ];
        let (ords, dates, tree, h) = from_history(commits, files);
        assert_eq!(ords.len(), 2);
        assert_eq!(dates[1].when, "2026-01-02T00:00:00-08:00");
        assert_eq!(tree.len(), 3);
        assert_eq!(h["Soul/Note/a.md"], layout::PathHistory { first_sha: "aaa".into(), commits: 2 });
        assert_eq!(h["Soul/Note/b.md"].first_sha, "bbb");
        // A birth on a commit the list does not hold is left undated, not guessed.
        assert!(!h.contains_key("Soul/Note/c.md"));
    }

    /// A stand-in gitlexd: /link-birthdays answers 202 twice, then the rows,
    /// always naming head `abc`.
    async fn building_gitlexd() -> String {
        use axum::{Router, routing::get};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let asked = Arc::new(AtomicUsize::new(0));
        let app = Router::new().route(
            "/git-lex/o/s/link-birthdays",
            get(move || {
                let asked = asked.clone();
                async move {
                    let head = [("x-git-lex-head", "abc"), ("content-type", "application/json")];
                    if asked.fetch_add(1, Ordering::SeqCst) < 2 {
                        (axum::http::StatusCode::ACCEPTED, head, "{\"building\":true}")
                    } else {
                        (axum::http::StatusCode::OK, head, "[{\"from\":\"a\",\"predicate\":\"p\",\"target\":\"b\",\"born\":3}]")
                    }
                }
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/git-lex/o/s", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        url
    }

    #[tokio::test]
    async fn a_route_still_building_is_asked_again_until_it_answers() {
        let base = building_gitlexd().await;
        let lexd = Daemon::new("http://unused", std::sync::Arc::new(crate::shared::identity::ServiceToken::none()));
        let rows = history_get::<BornRow>(&lexd, &base, "link-birthdays", "abc").await.unwrap();
        assert_eq!((rows.len(), rows[0].born), (1, 3));
        // An answer about another commit is refused, not drawn.
        let other = history_get::<BornRow>(&lexd, &base, "link-birthdays", "def").await;
        assert!(other.err().unwrap().contains("synced while"));
    }
}
