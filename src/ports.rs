//! Where subtexture-ui listens and where each daemon is, from the stack's
//! shared config.
//!
//! Order, first wins: a command-line flag, then `[ports]` in
//! `~/.config/subtexture/config.toml` (or `$XDG_CONFIG_HOME/subtexture/`),
//! then the stack's standard ports below. A missing or unreadable file is
//! not an error: the standard ports apply and the reason is printed once.

use std::collections::HashMap;
use std::path::PathBuf;

/// The stack's standard ports: daemons in 7400, browser UIs in 8400.
pub const SUBTEXTURE_UI: u16 = 8400;
pub const SYRINX: u16 = 7400;
pub const GITLEX: u16 = 7401;
pub const RAVEL: u16 = 7402;
pub const PAN: u16 = 7403;
pub const PUNCTUM: u16 = 7404;
pub const HORAE: u16 = 7405;

/// The `[ports]` table, as read. Keys keep the spelling in the file.
#[derive(Debug, Default)]
pub struct Ports {
    table: HashMap<String, u16>,
    pub source: Option<PathBuf>,
    pub note: Option<String>,
}

impl Ports {
    pub fn load() -> Self {
        let Some(path) = config_path() else {
            return Ports { note: Some("no home folder; using standard ports".into()), ..Default::default() };
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let mut p = Self::parse(&text);
                if p.note.is_none() {
                    p.source = Some(path);
                } else {
                    p.note = p.note.map(|n| format!("{}: {n}; using standard ports", path.display()));
                }
                p
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ports::default(),
            Err(e) => Ports { note: Some(format!("{}: {e}; using standard ports", path.display())), ..Default::default() },
        }
    }

    pub fn parse(text: &str) -> Self {
        let value: toml::Value = match toml::from_str(text) {
            Ok(v) => v,
            Err(e) => return Ports { note: Some(format!("not valid TOML ({})", e.message())), ..Default::default() },
        };
        let mut table = HashMap::new();
        if let Some(ports) = value.get("ports").and_then(|v| v.as_table()) {
            for (k, v) in ports {
                if let Some(n) = v.as_integer().and_then(|n| u16::try_from(n).ok()) {
                    table.insert(k.clone(), n);
                }
            }
        }
        Ports { table, source: None, note: None }
    }

    /// The port for the first of `keys` the file sets, else `standard`.
    pub fn get(&self, keys: &[&str], standard: u16) -> u16 {
        keys.iter().find_map(|k| self.table.get(*k).copied()).unwrap_or(standard)
    }

    pub fn ui(&self) -> u16 {
        self.get(&["subtexture_ui", "subtexture-ui"], SUBTEXTURE_UI)
    }

    /// A daemon's address on this machine.
    pub fn url(&self, keys: &[&str], standard: u16) -> String {
        format!("http://127.0.0.1:{}", self.get(keys, standard))
    }
}

fn config_path() -> Option<PathBuf> {
    let base = match std::env::var_os("XDG_CONFIG_HOME") {
        Some(x) if !x.is_empty() => PathBuf::from(x),
        _ => PathBuf::from(std::env::var_os("HOME")?).join(".config"),
    };
    Some(base.join("subtexture").join("config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_ports_without_a_file() {
        let p = Ports::default();
        assert_eq!(p.ui(), 8400);
        assert_eq!(p.url(&["pan"], PAN), "http://127.0.0.1:7403");
    }

    #[test]
    fn file_ports_win_and_aliases_count() {
        let p = Ports::parse("auth_mode = \"permissive\"\n[ports]\npan = 7401\n\"git-lex\" = 7880\nsubtexture_ui = 8881\n");
        assert_eq!(p.get(&["pan"], PAN), 7401);
        assert_eq!(p.get(&["gitlex", "git-lex"], GITLEX), 7880);
        assert_eq!(p.ui(), 8881);
        assert_eq!(p.get(&["horae"], HORAE), 7405);
    }

    #[test]
    fn bad_file_falls_back() {
        let p = Ports::parse("[ports\npan = ");
        assert!(p.note.is_some());
        assert_eq!(p.get(&["pan"], PAN), 7403);
    }
}
