//! Running SPARQL against one soul held by `gitlexd`.
//!
//! Every query this tool makes goes through here, and the address is always
//! `/soul/<genesis>/sparql` on the one daemon — a soul is named by its first
//! commit, never by a port. That was a deliberate property back when the
//! front door supervised a server per repo and had to translate names into
//! ports; git-lex took the translation away by making the
//! daemon accept the name, so what used to be care is now just the shape.
//!
//! Two differences from the `git lex serve sparql` endpoint this replaced,
//! both worth knowing before writing a query here:
//!
//! - **The default graph is the union of every named graph.** A pattern with
//!   no `GRAPH` clause now sees everything, where the old endpoint returned
//!   nothing. `GRAPH ?g { ... }` behaves exactly as before, and every query in
//!   this tool names its graph, so nothing here depends on either reading.
//! - **`SERVICE` is refused.** No federation; nothing here asked for any.
//!
//! Results come back in the standard SPARQL JSON shape, which is a term
//! object per binding. Everything here flattens that to a plain string map so
//! the row structs stay simple — the one thing worth keeping from the term is
//! whether it was an IRI, and the callers that care recover that from the
//! value itself.

use serde::de::DeserializeOwned;

pub struct SparqlClient {
    lexd: super::daemon::Daemon,
    base: String,
}

impl SparqlClient {
    /// One soul on the daemon, at the address `Daemon::soul_base` gives.
    pub fn for_soul(lexd: super::daemon::Daemon, soul_base: String) -> Self {
        Self { lexd, base: soul_base }
    }

    /// Run a query and flatten the bindings into plain rows.
    pub async fn query<T: DeserializeOwned>(&self, q: &str) -> Result<Vec<T>, String> {
        let url = format!("{}/sparql", self.base);
        let r = self
            .lexd
            .send(|| {
                self.lexd
                    .http()
                    .post(&url)
                    .header("content-type", "application/sparql-query")
                    .header("accept", "application/sparql-results+json")
                    .body(q.to_string())
            })
            .await
            .map_err(|e| format!("query failed: {e}"))?;
        if !r.status().is_success() {
            let code = r.status();
            let body = r.text().await.unwrap_or_default();
            return Err(format!("query rejected ({code}): {}", body.trim()));
        }
        let v: serde_json::Value = r.json().await.map_err(|e| format!("bad results: {e}"))?;
        let rows = flatten(&v)?;
        serde_json::from_value(rows).map_err(|e| format!("unexpected result shape: {e}"))
    }

}


/// `{"results":{"bindings":[{"n":{"type":"literal","value":"ALPHA"}}]}}`
/// becomes `[{"n":"ALPHA"}]`.
///
/// An unbound variable is simply absent from its binding, which is why every
/// row struct treats its optional columns as `Option`.
/// Flatten a W3C SPARQL results envelope into plain `{var: string}` rows.
///
/// Returns `Err` when the body is not a results envelope at all, and that
/// distinction is the whole point of the function's signature.
///
/// An empty array for anything unrecognised would make a 404 page, an error
/// body, and a genuinely empty result set into **the same value**. A query
/// sent to the wrong path would then read as "the store does not have
/// this". A wrong path and a true negative are byte-identical downstream
/// unless something refuses to conflate them here.
///
/// An empty `bindings` array is still `Ok(vec![])`. "No rows matched" is a
/// real answer and must not be an error.
fn flatten(v: &serde_json::Value) -> Result<serde_json::Value, String> {
    let Some(bindings) = v
        .get("results")
        .and_then(|r| r.get("bindings"))
        .and_then(|b| b.as_array())
    else {
        let head = v.to_string();
        let head = if head.len() > 200 { format!("{}\u{2026}", &head[..200]) } else { head };
        return Err(format!(
            "not a SPARQL results envelope (no results.bindings) — got: {head}"
        ));
    };
    Ok(serde_json::Value::Array(
        bindings
            .iter()
            .map(|b| {
                let mut row = serde_json::Map::new();
                if let Some(obj) = b.as_object() {
                    for (k, term) in obj {
                        if let Some(val) = term.get("value").and_then(|x| x.as_str()) {
                            row.insert(k.clone(), serde_json::Value::String(val.to_string()));
                        }
                    }
                }
                serde_json::Value::Object(row)
            })
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flattens_standard_results() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"head":{"vars":["n","o"]},"results":{"bindings":[
                 {"n":{"type":"literal","value":"ALPHA"},
                  "o":{"type":"uri","value":"https://example/x"}},
                 {"n":{"type":"literal","value":"only n"}}
               ]}}"#,
        )
        .unwrap();
        let rows = flatten(&v).expect("a well-formed envelope must flatten");
        assert_eq!(rows[0]["n"], "ALPHA");
        assert_eq!(rows[0]["o"], "https://example/x");
        // An unbound variable is absent, not null — callers must treat it as
        // optional rather than expecting a placeholder.
        assert!(rows[1].get("o").is_none());
    }

    #[test]
    fn empty_results_are_an_empty_list_not_an_error() {
        let v: serde_json::Value =
            serde_json::from_str(r#"{"head":{"vars":["n"]},"results":{"bindings":[]}}"#).unwrap();
        assert_eq!(
            flatten(&v).expect("an empty result set is a real answer, not an error"),
            serde_json::Value::Array(vec![])
        );
    }

    /// The trap this signature exists to close.
    ///
    /// A query sent to `/query` instead of `/sparql` gets a 404, and an
    /// empty body read as rows would say "the store does not contain this".
    /// A wrong path and a true negative are the same value downstream unless
    /// something refuses to conflate them, and this is that something.
    ///
    /// Every case below returned `[]` before the change. Only the last one
    /// is allowed to now.
    #[test]
    fn a_body_that_is_not_a_results_envelope_is_an_error_not_an_empty_answer() {
        let not_envelopes = [
            r#"{"error":"not found"}"#,                       // an error body
            r#"{"head":{"vars":["n"]}}"#,                     // head, no results
            r#"{"results":{}}"#,                              // results, no bindings
            r#"{"results":{"bindings":{"n":"oops"}}}"#,       // bindings not a list
            r#"{}"#,                                          // empty object
            r#"[]"#,                                          // a bare array
        ];
        for body in not_envelopes {
            let v: serde_json::Value = serde_json::from_str(body).unwrap();
            assert!(
                flatten(&v).is_err(),
                "{body} must not read as an empty result set"
            );
        }

        // ...and the one shape that genuinely means "nothing matched".
        let real_empty: serde_json::Value =
            serde_json::from_str(r#"{"results":{"bindings":[]}}"#).unwrap();
        assert!(flatten(&real_empty).is_ok());
    }
}
