//! The browser build's link to the BooksCraft server: loading and saving the books,
//! documents, backups, file downloads and the file picker.
//!
//! Requests use paths relative to the page (`api/books`), so the app works under any
//! base path or public URL the server is given. On the desktop none of this is used.

use super::*;
use std::collections::VecDeque;

/// Result of one HTTP request.
#[derive(Clone, Debug)]
pub struct HttpResult {
    /// 0 when the request never reached the server.
    pub status: u16,
    pub body: Vec<u8>,
    pub version: Option<String>,
}

impl HttpResult {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// Messages delivered by finished requests, handled on the next frame.
pub enum Msg {
    Saved { rev: u64, version: String },
    SaveFailed { rev: u64, result: HttpResult },
    Reloaded(HttpResult),
    Uploaded { result: HttpResult, file_name: String, category: String, notes: String, txn: Option<Id> },
    Backups(Vec<String>),
    BackupMade(HttpResult),
    FilePicked { purpose: Pick, name: String, bytes: Vec<u8> },
    Info(String, bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Statement,
    Document,
}

pub type Inbox = Arc<Mutex<VecDeque<Msg>>>;

pub struct Remote {
    /// Version of the books on the server this copy is based on.
    pub version: String,
    /// "none", "basic" or "proxy".
    pub auth: String,
    /// Set when the server signs people in; the user switcher is then locked.
    pub signed_in: Option<String>,
    pub inbox: Inbox,
    pub saving: bool,
    pub retry_at: f64,
    /// A save the server refused (someone else saved first, or the change was rejected).
    pub blocked: Option<String>,
    pub backups: Option<Vec<String>>,
}

impl Remote {
    pub fn new(version: String, auth: String, signed_in: Option<String>) -> Remote {
        Remote { version, auth, signed_in, inbox: Arc::new(Mutex::new(VecDeque::new())), saving: false, retry_at: 0.0, blocked: None, backups: None }
    }
}

fn push(inbox: &Inbox, ctx: &egui::Context, m: Msg) {
    inbox.lock().unwrap_or_else(|p| p.into_inner()).push_back(m);
    ctx.request_repaint();
}

// ───────────────────────────── HTTP (browser) ─────────────────────────────

/// Send a request; `done` runs when it finishes. Paths are relative to the page.
#[cfg(all(target_arch = "wasm32", feature = "web"))]
pub fn http(method: &str, url: &str, headers: Vec<(String, String)>, body: Option<Vec<u8>>, done: impl FnOnce(HttpResult) + 'static) {
    let (method, url) = (method.to_string(), url.to_string());
    wasm_bindgen_futures::spawn_local(async move {
        let r = fetch(&method, &url, headers, body).await.unwrap_or(HttpResult { status: 0, body: b"Can't reach the BooksCraft server.".to_vec(), version: None });
        done(r);
    });
}

#[cfg(all(target_arch = "wasm32", feature = "web"))]
async fn fetch(method: &str, url: &str, headers: Vec<(String, String)>, body: Option<Vec<u8>>) -> Result<HttpResult, wasm_bindgen::JsValue> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    let opts = web_sys::RequestInit::new();
    opts.set_method(method);
    opts.set_credentials(web_sys::RequestCredentials::SameOrigin);
    if let Some(b) = &body {
        let arr = js_sys::Uint8Array::from(&b[..]);
        opts.set_body(&arr.into());
    }
    let req = web_sys::Request::new_with_str_and_init(url, &opts)?;
    for (k, v) in &headers {
        req.headers().set(k, v)?;
    }
    let window = web_sys::window().ok_or("no window")?;
    let resp: web_sys::Response = JsFuture::from(window.fetch_with_request(&req)).await?.dyn_into()?;
    let status = resp.status();
    let version = resp.headers().get("X-Books-Version").ok().flatten();
    let buf = JsFuture::from(resp.array_buffer()?).await?;
    let body = js_sys::Uint8Array::new(&buf).to_vec();
    Ok(HttpResult { status, body, version })
}

#[cfg(not(all(target_arch = "wasm32", feature = "web")))]
pub fn http(_method: &str, _url: &str, _headers: Vec<(String, String)>, _body: Option<Vec<u8>>, done: impl FnOnce(HttpResult) + 'static) {
    done(HttpResult { status: 0, body: b"Only available in the browser version.".to_vec(), version: None });
}

/// Hand a file to the browser as a download.
#[cfg(all(target_arch = "wasm32", feature = "web"))]
pub fn download(name: &str, bytes: &[u8], mime: &str) -> Result<(), String> {
    use wasm_bindgen::JsCast;
    let parts = js_sys::Array::new();
    parts.push(&js_sys::Uint8Array::from(bytes));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts).map_err(|_| "Couldn't prepare the file.")?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(|_| "Couldn't prepare the file.")?;
    let doc = web_sys::window().and_then(|w| w.document()).ok_or("no document")?;
    let a: web_sys::HtmlAnchorElement = doc.create_element("a").map_err(|_| "no anchor")?.dyn_into().map_err(|_| "no anchor")?;
    a.set_href(&url);
    a.set_download(name);
    a.click();
    let _ = web_sys::Url::revoke_object_url(&url);
    Ok(())
}

#[cfg(not(all(target_arch = "wasm32", feature = "web")))]
pub fn download(_name: &str, _bytes: &[u8], _mime: &str) -> Result<(), String> {
    Err("Only available in the browser version.".into())
}

/// Open the browser's file chooser; the chosen file arrives as `Msg::FilePicked`.
#[cfg(all(target_arch = "wasm32", feature = "web"))]
pub fn pick_file(inbox: Inbox, ctx: egui::Context, purpose: Pick, accept: &str) {
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    let Ok(input) = doc.create_element("input").and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().map_err(|e| e.into())) else { return };
    input.set_type("file");
    input.set_accept(accept);
    let inp = input.clone();
    let on_change = Closure::once(move || {
        let Some(file) = inp.files().and_then(|l| l.get(0)) else { return };
        let name = file.name();
        wasm_bindgen_futures::spawn_local(async move {
            match wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
                Ok(buf) => push(&inbox, &ctx, Msg::FilePicked { purpose, name, bytes: js_sys::Uint8Array::new(&buf).to_vec() }),
                Err(_) => push(&inbox, &ctx, Msg::Info("Couldn't read that file.".into(), false)),
            }
        });
    });
    input.set_onchange(Some(on_change.as_ref().unchecked_ref()));
    on_change.forget();
    input.click();
}

/// Read a file dropped on the page; it arrives as `Msg::FilePicked`.
#[cfg(all(target_arch = "wasm32", feature = "web"))]
pub fn read_dropped(inbox: Inbox, ctx: egui::Context, purpose: Pick, name: String, file: web_sys::File) {
    wasm_bindgen_futures::spawn_local(async move {
        match wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
            Ok(buf) => push(&inbox, &ctx, Msg::FilePicked { purpose, name, bytes: js_sys::Uint8Array::new(&buf).to_vec() }),
            Err(_) => push(&inbox, &ctx, Msg::Info("Couldn't read that file.".into(), false)),
        }
    });
}

#[cfg(not(all(target_arch = "wasm32", feature = "web")))]
pub fn pick_file(_inbox: Inbox, _ctx: egui::Context, _purpose: Pick, _accept: &str) {}

pub fn is_web() -> bool {
    cfg!(all(target_arch = "wasm32", feature = "web"))
}

// ───────────────────────────── App side ─────────────────────────────

impl App {
    /// Send the books to the server when they changed, and handle finished requests.
    pub(super) fn sync_remote(&mut self, ctx: &egui::Context) {
        let Some(r) = &mut self.remote else { return };
        let msgs: Vec<Msg> = r.inbox.lock().unwrap_or_else(|p| p.into_inner()).drain(..).collect();
        for m in msgs {
            self.handle_msg(ctx, m);
        }
        let now = ctx.input(|i| i.time);
        let Some(r) = &mut self.remote else { return };
        let rev = self.books.revision();
        if rev == self.saved_rev || r.saving || r.blocked.is_some() || now < r.retry_at {
            return;
        }
        let Ok(json) = serde_json::to_vec(&self.books) else { return };
        r.saving = true;
        let inbox = r.inbox.clone();
        let ctx2 = ctx.clone();
        let headers = vec![("Content-Type".to_string(), "application/json".to_string()), ("X-Books-Version".to_string(), r.version.clone())];
        http("PUT", "api/books", headers, Some(json), move |res| {
            let m = match (res.status, &res.version) {
                (200, Some(v)) => Msg::Saved { rev, version: v.clone() },
                _ => Msg::SaveFailed { rev, result: res },
            };
            push(&inbox, &ctx2, m);
        });
    }

    fn handle_msg(&mut self, ctx: &egui::Context, m: Msg) {
        match m {
            Msg::Saved { rev, version } => {
                if let Some(r) = &mut self.remote {
                    r.saving = false;
                    r.version = version;
                }
                self.saved_rev = rev;
                self.save_error = None;
            }
            Msg::SaveFailed { result, .. } => {
                let now = ctx.input(|i| i.time);
                let text = result.text();
                if let Some(r) = &mut self.remote {
                    r.saving = false;
                    match result.status {
                        409 | 422 => r.blocked = Some(text.clone()),
                        401 => r.blocked = Some("Your sign-in expired. Reload the page to sign in again.".into()),
                        _ => r.retry_at = now + 5.0,
                    }
                }
                self.save_error = Some(match result.status {
                    0 => "offline — retrying".into(),
                    409 => "someone else saved first".into(),
                    422 => "the server refused this change".into(),
                    s => format!("server error {s}"),
                });
            }
            Msg::Reloaded(res) => match (res.status, res.version.clone(), serde_json::from_slice::<Books>(&res.body)) {
                (200, Some(v), Ok(b)) => {
                    self.books = b;
                    self.saved_rev = self.books.revision();
                    self.dash_cache = None;
                    self.rep.cache = None;
                    self.save_error = None;
                    if let Some(r) = &mut self.remote {
                        r.version = v;
                        r.blocked = None;
                    }
                    self.toast(ctx, "Loaded the latest books from the server.", true);
                }
                _ => self.toast(ctx, format!("Couldn't reload: {}", res.text()), false),
            },
            Msg::Uploaded { result, file_name, category, notes, txn } => {
                if result.status != 201 {
                    self.toast(ctx, format!("Upload failed: {}", result.text()), false);
                    return;
                }
                let v: serde_json::Value = serde_json::from_slice(&result.body).unwrap_or_default();
                let stored = v["stored_as"].as_str().unwrap_or_default().to_string();
                let size = v["size"].as_u64().unwrap_or(0);
                let fp = v["fingerprint"].as_u64().unwrap_or(0);
                if self.run(ctx, "Document uploaded.", |b, u| b.register_document(u, &file_name, size, fp, &stored, &category, None, None, txn, &notes)).is_some() {
                    self.f.upload_open = false;
                    self.f.upload_path.clear();
                    self.f.upload_notes.clear();
                    self.f.upload_txn.clear();
                    self.f.upload_bytes = None;
                }
            }
            Msg::Backups(list) => {
                if let Some(r) = &mut self.remote {
                    r.backups = Some(list);
                }
            }
            Msg::BackupMade(res) => {
                if res.status == 201 {
                    self.toast(ctx, "Backup saved on the server.", true);
                    if let Some(r) = &mut self.remote {
                        r.backups = None;
                    }
                } else {
                    self.toast(ctx, format!("Backup failed: {}", res.text()), false);
                }
            }
            Msg::FilePicked { purpose, name, bytes } => match purpose {
                Pick::Statement => {
                    self.f.import_text = String::from_utf8_lossy(&bytes).to_string();
                    self.f.import_path.clear();
                    self.toast(ctx, format!("Loaded {name} — choose the account and click Import statement."), true);
                }
                Pick::Document => {
                    self.f.upload_path = name.clone();
                    self.f.upload_bytes = Some((name, Arc::new(bytes)));
                    self.f.upload_open = true;
                }
            },
            Msg::Info(t, ok) => self.toast(ctx, t, ok),
        }
    }

    pub(super) fn reload_from_server(&mut self, ctx: &egui::Context) {
        let Some(r) = &self.remote else { return };
        let inbox = r.inbox.clone();
        let ctx2 = ctx.clone();
        http("GET", "api/books", vec![], None, move |res| push(&inbox, &ctx2, Msg::Reloaded(res)));
    }

    /// Save an exported file: a download in the browser, a file in the exports folder on the desktop.
    pub(super) fn save_export_file(&mut self, ctx: &egui::Context, name: &str, bytes: Vec<u8>, mime: &str) {
        if self.remote.is_some() {
            match download(name, &bytes, mime) {
                Ok(()) => self.toast(ctx, format!("Downloaded {name}"), true),
                Err(e) => self.toast(ctx, e, false),
            }
            return;
        }
        if !self.persist {
            self.toast(ctx, "Preview mode: exports are not written to disk.", false);
            return;
        }
        let path = storage::exports_dir(&self.data_dir).join(name);
        match std::fs::write(&path, bytes) {
            Ok(()) => self.toast(ctx, format!("Exported to {}", path.display()), true),
            Err(e) => self.toast(ctx, format!("Export failed: {e}"), false),
        }
    }

    pub(super) fn upload_to_server(&mut self, name: String, bytes: Arc<Vec<u8>>, category: String, notes: String, txn: Option<Id>, ctx: &egui::Context) {
        let Some(r) = &self.remote else { return };
        let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
        let inbox = r.inbox.clone();
        let ctx2 = ctx.clone();
        let url = format!("api/documents?ext={}", ext.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>());
        http("POST", &url, vec![("Content-Type".into(), "application/octet-stream".into())], Some(bytes.to_vec()), move |result| {
            push(&inbox, &ctx2, Msg::Uploaded { result, file_name: name, category, notes, txn });
        });
    }

    pub(super) fn pick(&self, ctx: &egui::Context, purpose: Pick, accept: &str) {
        if let Some(r) = &self.remote {
            pick_file(r.inbox.clone(), ctx.clone(), purpose, accept);
        }
    }

    pub(super) fn request_backups(&mut self, ctx: &egui::Context) {
        let Some(r) = &mut self.remote else { return };
        if r.backups.is_some() {
            return;
        }
        r.backups = Some(vec![]);
        let inbox = r.inbox.clone();
        let ctx2 = ctx.clone();
        http("GET", "api/backups", vec![], None, move |res| {
            let list: Vec<String> = serde_json::from_slice(&res.body).unwrap_or_default();
            push(&inbox, &ctx2, Msg::Backups(list));
        });
    }

    pub(super) fn backup_on_server(&mut self, ctx: &egui::Context) {
        let Some(r) = &self.remote else { return };
        let inbox = r.inbox.clone();
        let ctx2 = ctx.clone();
        http("POST", "api/backup", vec![], None, move |res| push(&inbox, &ctx2, Msg::BackupMade(res)));
    }

    pub(super) fn save_saved_reports_remote(&self) {
        if self.remote.is_some() {
            let body = serde_json::to_vec(&self.saved_reports).unwrap_or_default();
            http("PUT", "api/state/saved-reports", vec![("Content-Type".into(), "application/json".into())], Some(body), |_| {});
        }
    }

    /// Banner shown when the server refused a save.
    pub(super) fn sync_banner(&mut self, ui: &mut Ui) {
        let Some(msg) = self.remote.as_ref().and_then(|r| r.blocked.clone()) else { return };
        let mut reload = false;
        egui::Frame::NONE.fill(AMBER_SOFT).stroke(Stroke::new(1.0, AMBER)).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Your latest change wasn't saved.").strong().color(TEXT));
                ui.label(RichText::new(&msg).color(TEXT));
                reload = ui.button("Load the latest books (discards the unsaved change)").clicked();
            });
        });
        ui.add_space(8.0);
        if reload {
            let ctx = ui.ctx().clone();
            self.reload_from_server(&ctx);
        }
    }
}
