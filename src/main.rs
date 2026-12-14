//! subtexture-ui — one window onto subtexture.
//!
//! One section per daemon: Pan (`pand`), ravel (`raveld`), git-lex
//! (`gitlexd`), horae (`horaed`) and punctum (`punctumd`), and System, which reads every daemon's
//! `/health` and nothing else. Each section talks only to its own daemon, only over
//! HTTP, and never to another section; `build.rs` refuses a build that
//! breaks that (per goodlux). A section whose daemon is not running
//! is shown switched off, so someone with only Pan installed has a Pan app.
//!
//! This file is the shell: it mounts each section under `/api/<section>`,
//! says which daemons answer, and serves the page.

mod gitlex;
mod horae;
mod pan;
mod punctum;
mod ravel;
mod shared;
mod system;
mod who;

use axum::{
    Json, Router,
    extract::{Path as AxPath, State},
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use clap::Parser;
use serde_json::json;
use shared::err;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Parser, Debug)]
#[command(name = "subtexture-ui", about = "One window onto subtexture: Pan, ravel and git-lex", version)]
struct Args {
    /// Port for subtexture-ui itself. Provisional, until the daemon ports
    /// are lined up.
    #[arg(long, default_value = "8880")]
    port: u16,

    /// Where `pand` listens.
    #[arg(long, default_value = pan::DEFAULT_URL)]
    pand: String,

    /// Where `raveld` listens.
    #[arg(long, default_value = ravel::DEFAULT_URL)]
    raveld: String,

    /// Where `gitlexd` listens.
    #[arg(long, default_value = gitlex::DEFAULT_URL)]
    gitlexd: String,

    /// Where `horaed` listens.
    #[arg(long, default_value = horae::DEFAULT_URL)]
    horaed: String,

    /// Where `punctumd` listens.
    #[arg(long, default_value = punctum::DEFAULT_URL)]
    punctumd: String,

    /// Whose taste the punctum app records: the punctumd store every
    /// choice goes to, as org/store. May be left out when punctumd serves
    /// exactly one store.
    #[arg(long)]
    punctum_judge: Option<String>,

    /// Where syrinx listens. The sidebar's list of familiars and stores
    /// comes from it.
    #[arg(long, default_value = who::DEFAULT_URL)]
    syrinx: String,

    /// Where the sections keep their caches and Pan's save queue, one
    /// folder each. Defaults to ~/.subtexture-ui.
    #[arg(long)]
    data: Option<PathBuf>,

    /// Do not open a browser tab on startup.
    #[arg(long)]
    no_open: bool,

    /// Frontend build directory, read on every request so it can be edited
    /// live. Defaults to ./web/dist.
    #[arg(long)]
    web: Option<PathBuf>,
}

struct Shell {
    pan: Arc<pan::PanState>,
    ravel: Arc<ravel::RavelState>,
    gitlex: Arc<gitlex::GitlexState>,
    horae: Arc<horae::HoraeState>,
    punctum: Arc<punctum::PunctumState>,
    system: Arc<system::SystemState>,
    who: Arc<who::WhoState>,
    web_dir: PathBuf,
}

type S = State<Arc<Shell>>;

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let web_dir = args.web.clone().unwrap_or_else(default_web_dir);
    let data = args.data.clone().unwrap_or_else(|| {
        PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".subtexture-ui")
    });
    // This server's own token, acting for whoever granted it: sent to the
    // daemons when a grant is in force, whoever started the server
    // (shared/identity.rs).
    let identity = Arc::new(shared::identity::ServiceToken::from_git_lex());
    let shell = Arc::new(Shell {
        pan: pan::PanState::start(&args.pand, data.join("pan"), Arc::clone(&identity)),
        ravel: ravel::RavelState::start(&args.raveld),
        gitlex: gitlex::GitlexState::start(&args.gitlexd, data.join("gitlex")),
        horae: horae::HoraeState::start(&args.horaed),
        punctum: punctum::PunctumState::start(&args.punctumd, args.punctum_judge.clone(), Arc::clone(&identity)),
        system: system::SystemState::start(system::daemons(&args.pand, &args.raveld, &args.gitlexd, &args.horaed, &args.punctumd)),
        who: who::WhoState::start(&args.syrinx),
        web_dir: web_dir.clone(),
    });

    let app = Router::new()
        .route("/", get(index))
        .route("/api/sections", get(api_sections))
        .route("/{*asset}", get(static_asset))
        .with_state(Arc::clone(&shell))
        .nest("/api/pan", pan::router(Arc::clone(&shell.pan)))
        .nest("/api/ravel", ravel::router(Arc::clone(&shell.ravel)))
        .nest("/api/gitlex", gitlex::router(Arc::clone(&shell.gitlex)))
        .nest("/api/horae", horae::router(Arc::clone(&shell.horae)))
        .nest("/api/punctum", punctum::router(Arc::clone(&shell.punctum)))
        .nest("/api/system", system::router(Arc::clone(&shell.system)))
        .nest("/api/who", who::router(Arc::clone(&shell.who)));

    // Fixed port, and it fails loudly if taken. A front door that quietly
    // moves is a front door nobody can find.
    let addr = format!("127.0.0.1:{}", args.port);
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("subtexture-ui: could not bind {addr}: {e}");
            eprintln!("Something already holds port {}. Stop it, or pass --port.", args.port);
            std::process::exit(1);
        }
    };
    let url = format!("http://{addr}");
    println!("subtexture-ui listening on {url}");
    println!("Frontend served from {}", web_dir.display());
    println!("pand {}  ·  raveld {}  ·  gitlexd {}  ·  horaed {}  ·  punctumd {}", args.pand, args.raveld, args.gitlexd, args.horaed, args.punctumd);
    println!("Caches and Pan's save queue in {}", data.display());
    let waiting = shell.pan.waiting();
    if waiting > 0 {
        println!("{waiting} Pan mark(s) from an earlier run still to save; sending them now.");
    }
    if !args.no_open {
        let _ = open::that_detached(&url);
    }
    let serve = axum::serve(listener, app).with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
        println!();
    });
    if let Err(e) = serve.await {
        eprintln!("server error: {e}");
    }
    let left = shell.pan.waiting();
    if left > 0 {
        println!("{left} Pan mark(s) not saved yet; they are kept and go at the next start.");
    }
}

fn default_web_dir() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_default();
    for c in [cwd.join("web/dist"), cwd.join("dist")] {
        if c.is_dir() {
            return c;
        }
    }
    cwd.join("web/dist")
}

/// Which daemons answer. The page switches a section off when its daemon
/// does not, and says which address it tried.
async fn api_sections(State(s): S) -> Response {
    let (pan, ravel, gitlex, horae, punctum) =
        tokio::join!(s.pan.health(), s.ravel.health(), s.gitlex.health(), s.horae.health(), s.punctum.health());
    Json(json!({ "pan": pan, "ravel": ravel, "gitlex": gitlex, "horae": horae, "punctum": punctum })).into_response()
}

/// The page and its files keep the same names from build to build, so the
/// browser must ask each time whether it has the latest: otherwise a
/// reload after a rebuild can mix a new page with an old script, half an
/// app (per goodlux). Everything is local; asking is free.
const NO_CACHE: &str = "no-cache, must-revalidate";

async fn index(State(s): S) -> Response {
    match std::fs::read_to_string(s.web_dir.join("index.html")) {
        Ok(html) => ([(header::CACHE_CONTROL, NO_CACHE)], Html(html)).into_response(),
        Err(_) => Html(format!(
            "<pre style=\"font:14px ui-monospace,monospace;padding:2rem\">\
             subtexture-ui is running, but the frontend is not built.\n\n\
             Looked in: {}\n\n\
             Build it with:  cd web &amp;&amp; npm install &amp;&amp; npm run build\n\
             Or point elsewhere with:  subtexture-ui --web &lt;dir&gt;\n</pre>",
            s.web_dir.display()
        ))
        .into_response(),
    }
}

async fn static_asset(State(s): S, AxPath(asset): AxPath<String>) -> Response {
    let rel = PathBuf::from(asset.trim_start_matches('/'));
    let full = s.web_dir.join(&rel);
    let root = s.web_dir.canonicalize().unwrap_or_else(|_| s.web_dir.clone());
    let canon = match full.canonicalize() {
        Ok(c) => c,
        Err(_) => return err(StatusCode::NOT_FOUND, "not found"),
    };
    if !canon.starts_with(&root) {
        return err(StatusCode::FORBIDDEN, "outside the web root");
    }
    let ct = match canon.extension().and_then(|e| e.to_str()) {
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("html") => "text/html; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    };
    match std::fs::read(&canon) {
        Ok(bytes) => ([(header::CONTENT_TYPE, ct), (header::CACHE_CONTROL, NO_CACHE)], bytes).into_response(),
        Err(_) => err(StatusCode::NOT_FOUND, "not found"),
    }
}
