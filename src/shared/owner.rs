//! The person this machine belongs to, as a token a daemon can check.
//!
//! goodlux asked (2026-11-16) that the server send his identity to the
//! daemons, so they can name him as the caller. git-lex mints it:
//! `git lex identity token --owner` prints his token, a signed JWT that lasts
//! 12 hours and is renewed past half its life. git-lex refuses to print it to
//! any process started from an agent's harness session (it reads CLAUDE_PID or
//! ANTIGRAVITY_CONVERSATION_ID from the environment). That is on purpose: a
//! server an agent starts is not the person. So this server carries his
//! identity only when he started it himself; started by an agent, it sends no
//! token and every daemon serves it exactly as before. Never clear those
//! variables to get past the check.
//!
//! The rules (w4r3z-lex, git-lex f386f44):
//! - exit 0 with something on stdout is a token; anything else is no token,
//!   and no token means no Authorization header at all;
//! - ask again every few minutes, never keep one for the server's lifetime;
//! - a daemon refuses a stale or malformed token on every route (401), so on
//!   a 401 drop the token, ask once more, and if that gives none, send none.

use std::time::{Duration, Instant};
use tokio::sync::Mutex;

/// How long an answer is kept, token or not. Far inside the token's 12 hours.
const KEEP: Duration = Duration::from_secs(300);
/// How long git-lex may take to answer before the server gives up asking.
const WAIT: Duration = Duration::from_secs(10);

pub struct OwnerToken {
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

impl OwnerToken {
    /// The one the server uses: asks git-lex.
    pub fn from_git_lex() -> Self {
        Self::with_command(["git", "lex", "identity", "token", "--owner"])
    }

    pub fn with_command<const N: usize>(cmd: [&str; N]) -> Self {
        OwnerToken { cmd: cmd.iter().map(|s| s.to_string()).collect(), state: Mutex::new(State::default()) }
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
            eprintln!("owner identity: sending none to the daemons ({why})");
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
                Some(w) => eprintln!("owner identity: sending none to the daemons ({w})"),
                None => eprintln!("owner identity: sending the owner's token to the daemons"),
            }
        }
        s.token = token;
        s.why_not = why;
        s.asked = Some(Instant::now());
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
        let o = OwnerToken::with_command(["/nonexistent/git-lex-for-test"]);
        assert_eq!(o.get().await, None);
        assert!(o.why_not().await.unwrap().starts_with("could not run"));
    }
}
