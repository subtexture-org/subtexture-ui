//! The hard rule, checked at build time: a section's code may reach its own
//! folder and `crate::shared`, nothing else in the crate. So the Pan section
//! cannot call into ravel's or git-lex's, and none of them can grow a
//! dependency on another daemon by accident (per goodlux).
//!
//! The web side has the same check: `web/scripts/check-sections.mjs`.

use std::fs;
use std::path::Path;

const SECTIONS: &[&str] = &["pan", "ravel", "gitlex", "horae", "iris", "punctum", "system", "who"];

fn main() {
    println!("cargo:rerun-if-changed=src");
    let mut bad = Vec::new();
    for sec in SECTIONS {
        visit(&Path::new("src").join(sec), sec, &mut bad);
    }
    if !bad.is_empty() {
        panic!(
            "a section reaches outside its own folder (only crate::shared is allowed):\n{}",
            bad.join("\n")
        );
    }
}

fn visit(dir: &Path, sec: &str, bad: &mut Vec<String>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            visit(&p, sec, bad);
            continue;
        }
        if p.extension().and_then(|x| x.to_str()) != Some("rs") {
            continue;
        }
        let text = fs::read_to_string(&p).unwrap_or_default();
        // A `mod tests` inside a section's mod.rs says `use super::*` to mean
        // the section itself, so the test block is left out of the check.
        let text = text.split("#[cfg(test)]").next().unwrap_or("");
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            let mut rest = code;
            while let Some(i) = rest.find("crate::") {
                let after = &rest[i + 7..];
                let name: String = after.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                if name != "shared" {
                    bad.push(format!("  {}:{}: crate::{name}", p.display(), n + 1));
                }
                rest = after;
            }
            // In a section's mod.rs, `super` is already the crate root.
            let at_root = p.file_name().and_then(|x| x.to_str()) == Some("mod.rs") && p.parent() == Some(&Path::new("src").join(sec));
            if code.contains("super::super") || (at_root && code.contains("super::")) {
                bad.push(format!("  {}:{}: super:: reaches the crate root", p.display(), n + 1));
            }
        }
    }
}
