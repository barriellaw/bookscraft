//! BooksCraft — Accounting & Finance.
//!
//! * `engine` — the UI-free accounting core. Every change goes through a `Books` method that
//!   checks permissions, validates, posts atomically and writes the audit trail.
//! * `ui`     — the egui interface, shared by the desktop app (`main.rs`) and the browser build.
//! * `server` — the web server that stores the books and serves the browser build.
//! * `web`    — the browser entry point (wasm32 only).

pub mod engine;

pub use engine::*;

#[cfg(feature = "gui")]
pub mod ui;

#[cfg(not(target_arch = "wasm32"))]
pub mod server;

#[cfg(all(target_arch = "wasm32", feature = "web"))]
mod web;
