//! Browser entry point. `index.html` calls `start("bookscraft_canvas")` after loading the module.
//!
//! The page first asks the server who is signed in and fetches the books, then shows the same
//! interface as the desktop app. Changes are saved back to the server as they happen.

use crate::ui::remote::{http, HttpResult, Remote};
use crate::ui::{widgets, App};
use crate::{Books, Date};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

#[derive(Default)]
struct Loaded {
    session: Option<HttpResult>,
    books: Option<HttpResult>,
    saved: Option<HttpResult>,
}

enum Stage {
    Start,
    Waiting(Arc<Mutex<Loaded>>),
    Ready(Box<App>),
    Failed(String),
}

struct Root {
    stage: Stage,
}

fn begin(ctx: &egui::Context) -> Arc<Mutex<Loaded>> {
    let state = Arc::new(Mutex::new(Loaded::default()));
    for (url, which) in [("api/session", 0), ("api/books", 1), ("api/state/saved-reports", 2)] {
        let st = state.clone();
        let c = ctx.clone();
        http("GET", url, vec![], None, move |r| {
            let mut s = st.lock().unwrap_or_else(|p| p.into_inner());
            match which {
                0 => s.session = Some(r),
                1 => s.books = Some(r),
                _ => s.saved = Some(r),
            }
            c.request_repaint();
        });
    }
    state
}

fn build(l: &Loaded) -> Option<Result<App, String>> {
    let (session, books) = (l.session.as_ref()?, l.books.as_ref()?);
    let saved = l.saved.as_ref()?;
    if session.status != 200 {
        return Some(Err(match session.status {
            0 => "Can't reach the BooksCraft server. Check your connection and reload.".into(),
            401 => "You're not signed in. Reload the page to sign in.".into(),
            _ => session.text(),
        }));
    }
    if books.status != 200 {
        return Some(Err(format!("The server couldn't send the books: {}", books.text())));
    }
    let s: serde_json::Value = serde_json::from_slice(&session.body).unwrap_or_default();
    let b: Books = match serde_json::from_slice(&books.body) {
        Ok(b) => b,
        Err(e) => return Some(Err(format!("The books from the server couldn't be read: {e}"))),
    };
    let signed_in = s["user"].as_str().map(|u| u.to_string());
    let auth = s["auth"].as_str().unwrap_or("none").to_string();
    let problems = b.integrity_report();
    let mut app = App::new(b, PathBuf::new(), false, Date::today(), None, problems);
    app.saved_reports = serde_json::from_slice(&saved.body).unwrap_or_default();
    if let Some(u) = &signed_in {
        app.user = u.clone();
    }
    app.remote = Some(Remote::new(books.version.clone().unwrap_or_default(), auth, signed_in));
    Some(Ok(app))
}

impl eframe::App for Root {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let next = match &mut self.stage {
            Stage::Start => Some(Stage::Waiting(begin(&ctx))),
            Stage::Waiting(st) => {
                let done = build(&st.lock().unwrap_or_else(|p| p.into_inner()));
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.centered_and_justified(|ui| ui.label(egui::RichText::new("Loading your books…").size(18.0)));
                });
                done.map(|r| match r {
                    Ok(app) => Stage::Ready(Box::new(app)),
                    Err(e) => Stage::Failed(e),
                })
            }
            Stage::Ready(app) => {
                eframe::App::ui(app.as_mut(), ui, frame);
                None
            }
            Stage::Failed(msg) => {
                let mut retry = false;
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(120.0);
                        ui.label(egui::RichText::new("BooksCraft couldn't open").size(22.0).strong());
                        ui.add_space(8.0);
                        ui.label(msg.as_str());
                        ui.add_space(12.0);
                        retry = ui.button("Try again").clicked();
                    });
                });
                retry.then_some(Stage::Start)
            }
        };
        if let Some(s) = next {
            self.stage = s;
            ctx.request_repaint();
        }
    }
}

fn show_error(msg: &str) {
    if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("loading")) {
        el.set_text_content(Some(msg));
    }
}

/// Start the app on the canvas with the given id.
#[wasm_bindgen]
pub fn start(canvas_id: &str) -> Result<(), JsValue> {
    let doc = web_sys::window().and_then(|w| w.document()).ok_or("no document")?;
    let canvas = doc.get_element_by_id(canvas_id).ok_or("canvas not found")?.dyn_into::<web_sys::HtmlCanvasElement>()?;
    wasm_bindgen_futures::spawn_local(async move {
        let runner = eframe::WebRunner::new();
        let result = runner
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|cc| {
                    widgets::apply_theme(&cc.egui_ctx);
                    cc.egui_ctx.set_theme(egui::ThemePreference::Light);
                    Ok(Box::new(Root { stage: Stage::Start }))
                }),
            )
            .await;
        match result {
            Ok(()) => {
                if let Some(el) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("loading")) {
                    el.remove();
                }
            }
            Err(e) => show_error(&format!("BooksCraft couldn't start in this browser: {e:?}")),
        }
    });
    Ok(())
}
