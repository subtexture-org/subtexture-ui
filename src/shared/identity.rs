//! This server's own identity, as a token a daemon can check.
//!
//! subtexture-ui is a service in git-lex's terms (git-lex 5969c6b,
//! subtexture/docs/git-lex/2026_11_17_SERVICE_IDENTITY_AND_GRANTS.md): it has
//! its own key, and the person it acts for signs a grant naming it and what it
//! may do. `git lex identity token --service subtexture-ui` prints a token the
//! server signs with its own key, carrying that grant; a daemon checking it
//! learns who the request is for (the grantor) and which service is acting.
//!
//! This replaced the owner's own token (`--owner`), which git-lex
//! refuses to any process an agent started, so every restart after a build
//! dropped goodlux to "caller unknown". A service token is not refused that
//! way: it works whoever starts the server, because what vouches for it is
//! the grant, not the person at the keyboard. There is deliberately no
//! fallback to `--owner` (per w4r3z-lex).
//!
//! The person grants it once, from their own repo in a plain terminal:
//!     git lex identity grant subtexture-ui --scope "pan:read pan:write ravel:read git-lex:read syrinx:read"
//! and ends it with `git lex identity revoke subtexture-ui`.
//!
//! The rules:
//! - exit 0 with something on stdout is a token; anything else (no grant, a
//!   revoked one, git-lex missing) is no token, and no token means no
//!   Authorization header at all, so the daemons serve as they always have;
//! - ask again every few minutes, never keep one for the server's lifetime,
//!   or ending a grant would not take effect;
//! - a daemon refuses a stale or unlisted token on every route (401), so on a
//!   401 ask once more, and if the fresh one is refused too, send none.

use std::time::{Duration, Instant};
use tokio::sync::Mutex;

/// The name this server is granted under.
pub const SERVICE: &str = "subtexture-ui";

/// How long an answer is kept, token or not. Far inside the token's 12 hours.
const KEEP: Duration = Duration::from_secs(300);
/// How long git-lex may take to answer before the server gives up asking.
const WAIT: Duration = Duration::from_secs(10);

pub struct ServiceToken {
    cmd: Vec<String>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    token: Option<String>,
    asked: Option<Instant>,
    /// Why there is no token, as git-lex said it: written to the log when it
    /// changes, and shown on the page.
    why_not: Option<String>,
}

impl ServiceToken {
    /// The one the server uses: asks git-lex for subtexture-ui's token.
    pub fn from_git_lex() -> Self {
        Self::with_command(["git", "lex", "identity", "token", "--service", SERVICE])
    }

    /// One that never has a token, for tests.
    #[cfg(test)]
    pub fn none() -> Self {
        Self::with_command(["/nonexistent/no-token-for-tests"])
    }

    pub fn with_command<const N: usize>(cmd: [&str; N]) -> Self {
        ServiceToken { cmd: cmd.iter().map(|s| s.to_string()).collect(), state: Mutex::new(State::default()) }
    }

    /// The token to send, or None to send no header.
    pub async fn get(&self) -> Option<String> {
        let mut s = self.state.lock().await;
        if s.asked.is_none_or(|t| t.elapsed() >= KEEP) {
            self.ask(&mut s).await;
        }
        s.token.clone()
    }

    /// A daemon refused the token: ask git-lex again now.
    pub async fn refused(&self) -> Option<String> {
        let mut s = self.state.lock().await;
        self.ask(&mut s).await;
        s.token.clone()
    }

    /// A daemon refused a token fresh from git-lex as well: stop sending one
    /// for a while rather than have every call refused, and say why.
    pub async fn distrust(&self, why: String) {
        let mut s = self.state.lock().await;
        if s.why_not.as_deref() != Some(why.as_str()) {
            eprintln!("identity: sending none to the daemons ({why})");
        }
        s.token = None;
        s.why_not = Some(why);
        s.asked = Some(Instant::now());
    }

    /// Why there is no token, or None when there is one.
    pub async fn why_not(&self) -> Option<String> {
        self.state.lock().await.why_not.clone()
    }

    async fn ask(&self, s: &mut State) {
        let (token, why) = match run(&self.cmd).await {
            Ok(t) => (Some(t), None),
            Err(why) => (None, Some(why)),
        };
        if why != s.why_not {
            match &why {
                Some(w) => eprintln!("identity: sending none to the daemons ({w})"),
                None => eprintln!("identity: sending subtexture-ui's token to the daemons"),
            }
        }
        s.token = token;
        s.why_not = why;
        s.asked = Some(Instant::now());
    }
}

/// Send a request with this server's token when there is one, for a
/// section whose daemon checks tokens. A 401 means the token was not
/// accepted: it is asked for once more and the request sent again, with the
/// new token or with none. A fresh token refused too is a grant the daemon
/// does not accept; then no token is sent for a while and the request goes
/// as an unknown caller, which a daemon answers for public data. `daemon`
/// names it in the log.
pub async fn send(
    id: &ServiceToken,
    daemon: &str,
    build: impl Fn() -> reqwest::RequestBuilder,
) -> Result<reqwest::Response, reqwest::Error> {
    let token = id.get().await;
    let r = bearer(build(), token.as_deref()).send().await?;
    if r.status() != reqwest::StatusCode::UNAUTHORIZED || token.is_none() {
        return Ok(r);
    }
    let Some(again) = id.refused().await else {
        return build().send().await;
    };
    let r = bearer(build(), Some(&again)).send().await?;
    if r.status() != reqwest::StatusCode::UNAUTHORIZED {
        return Ok(r);
    }
    let why = r.headers().get(reqwest::header::WWW_AUTHENTICATE).and_then(|v| v.to_str().ok()).unwrap_or("401").to_string();
    id.distrust(format!("{daemon} refused this server's token: {why}")).await;
    build().send().await
}

fn bearer(req: reqwest::RequestBuilder, token: Option<&str>) -> reqwest::RequestBuilder {
    match token {
        Some(t) => req.bearer_auth(t),
        None => req,
    }
}

/// Run the command; Ok(token) only on exit 0 with a non-empty first line.
async fn run(cmd: &[String]) -> Result<String, String> {
    let (prog, args) = cmd.split_first().ok_or("no command")?;
    let out = tokio::time::timeout(
        WAIT,
        tokio::process::Command::new(prog).args(args).stdin(std::process::Stdio::null()).kill_on_drop(true).output(),
    )
    .await
    .map_err(|_| format!("{prog} did not answer within {} s", WAIT.as_secs()))?
    .map_err(|e| format!("could not run {prog}: {e}"))?;
    decide(out.status.success(), &out.stdout, &out.stderr)
}

fn decide(ok: bool, stdout: &[u8], stderr: &[u8]) -> Result<String, String> {
    let token = String::from_utf8_lossy(stdout).lines().next().unwrap_or("").trim().to_string();
    if ok && !token.is_empty() {
        return Ok(token);
    }
    let first = String::from_utf8_lossy(stderr).lines().next().unwrap_or("").trim().to_string();
    Err(if first.is_empty() { "no token and no reason given".into() } else { first })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clean_success_is_a_token() {
        assert_eq!(decide(true, b"eyJ.a.b\n", b""), Ok("eyJ.a.b".into()));
        assert!(decide(true, b"", b"").is_err());
        assert_eq!(
            decide(false, b"", b"fatal: this is the Claude Code session (started in /x).\nmore"),
            Err("fatal: this is the Claude Code session (started in /x).".into())
        );
        // Something on stdout is not a token unless the command succeeded.
        assert!(decide(false, b"eyJ.a.b\n", b"No owner is recorded").is_err());
    }

    #[tokio::test]
    async fn a_missing_program_means_no_token() {
        let o = ServiceToken::with_command(["/nonexistent/git-lex-for-test"]);
        assert_eq!(o.get().await, None);
        assert!(o.why_not().await.unwrap().starts_with("could not run"));
    }
}
