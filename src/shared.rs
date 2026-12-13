//! The little every section uses and none of them owns.
//!
//! A section may use this file and nothing else outside its own folder
//! (`build.rs` refuses the build otherwise). Look and plumbing only, never
//! data: nothing here knows what a store, a soul or a memory is.

pub mod identity;

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;

pub fn err(code: StatusCode, msg: impl Into<String>) -> Response {
    (code, msg.into()).into_response()
}

/// Whether a section's daemon answers, for the top bar. A section whose
/// daemon does not answer is shown switched off, with the address it tried.
#[derive(Serialize, Clone)]
pub struct Health {
    pub up: bool,
    pub url: String,
    pub version: Option<String>,
    pub error: Option<String>,
}
