//! BooksCraft web server: serves the browser version of the app and stores the books.
//!
//! Standard library only (no async runtime), one thread per connection, `Connection: close`.
//! It is meant to sit behind a reverse proxy that provides HTTPS and the public URL.
//!
//! Configuration (environment variables):
//! * `BOOKSCRAFT_ADDR`       listen address, default `0.0.0.0:8080`
//! * `BOOKSCRAFT_DATA`       data folder (books, backups, documents), default `/data`
//! * `BOOKSCRAFT_WEB_DIR`    folder with `index.html` and the compiled app, default `./web`
//! * `BOOKSCRAFT_BASE_PATH`  serve under a sub-path such as `/bookscraft`, default `/`
//! * `BOOKSCRAFT_PUBLIC_URL` the address people use, e.g. `https://books.example.com` (shown in logs)
//! * `BOOKSCRAFT_AUTH`       `basic` (default when users are set), `proxy` or `none`
//! * `BOOKSCRAFT_USERS`      for `basic`: `jordan:password,alex:password` (login = user id in the books)
//! * `BOOKSCRAFT_PROXY_HEADER` for `proxy`: header carrying the signed-in user, default `X-Forwarded-User`
//! * `BOOKSCRAFT_USER_MAP`   optional `platform-login=bookscraft-user` pairs, comma separated
//! * `BOOKSCRAFT_SEED`       first start: `demo` (sample company, default) or `blank`
//! * `BOOKSCRAFT_FRAME_ANCESTORS` who may embed the app in a frame, default `'self'`

use crate::engine::books::fnv64;
use crate::engine::{seed, storage, Books, Date};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 64 * 1024 * 1024;
const ALLOWED_DOC_EXT: [&str; 10] = ["pdf", "jpg", "jpeg", "png", "csv", "xlsx", "docx", "ofx", "qfx", "txt"];

#[derive(Clone, Debug, PartialEq)]
pub enum Auth {
    /// No sign-in: anyone who can reach the server can pick any user. For trying it out only.
    None,
    /// HTTP Basic sign-in with (login, password) pairs.
    Basic(Vec<(String, String)>),
    /// A trusted reverse proxy (the host platform) signs people in and passes the user in a header.
    Proxy(String),
}

impl Auth {
    pub fn mode(&self) -> &'static str {
        match self {
            Auth::None => "none",
            Auth::Basic(_) => "basic",
            Auth::Proxy(_) => "proxy",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub addr: String,
    pub data_dir: PathBuf,
    pub web_dir: PathBuf,
    pub base_path: String,
    pub public_url: String,
    pub auth: Auth,
    pub user_map: HashMap<String, String>,
    pub seed_demo: bool,
    pub frame_ancestors: String,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn normalize_base(p: &str) -> String {
    let t = p.trim().trim_matches('/');
    if t.is_empty() { String::new() } else { format!("/{t}") }
}

pub fn parse_pairs(s: &str, sep: char) -> Vec<(String, String)> {
    s.split(',').filter_map(|p| p.split_once(sep)).map(|(a, b)| (a.trim().to_string(), b.trim().to_string())).filter(|(a, b)| !a.is_empty() && !b.is_empty()).collect()
}

impl Config {
    pub fn from_env() -> Result<Config, String> {
        let users = env("BOOKSCRAFT_USERS").map(|s| parse_pairs(&s, ':')).unwrap_or_default();
        let auth = match env("BOOKSCRAFT_AUTH").as_deref().map(|s| s.to_lowercase()) {
            Some(m) if m == "none" => Auth::None,
            Some(m) if m == "proxy" => Auth::Proxy(env("BOOKSCRAFT_PROXY_HEADER").unwrap_or_else(|| "X-Forwarded-User".into())),
            Some(m) if m == "basic" || users.is_empty() => {
                if users.is_empty() {
                    return Err("BOOKSCRAFT_AUTH=basic needs BOOKSCRAFT_USERS, e.g. BOOKSCRAFT_USERS=\"jordan:a-long-password,alex:another-password\"".into());
                }
                Auth::Basic(users)
            }
            None if !users.is_empty() => Auth::Basic(users),
            None => {
                return Err("No sign-in is configured. Set BOOKSCRAFT_USERS (built-in sign-in), BOOKSCRAFT_AUTH=proxy (your platform signs people in), or BOOKSCRAFT_AUTH=none (demo only: no protection).".into());
            }
            Some(other) => return Err(format!("Unknown BOOKSCRAFT_AUTH '{other}'. Use basic, proxy or none.")),
        };
        if let Auth::Basic(u) = &auth {
            if let Some((l, _)) = u.iter().find(|(_, p)| p.len() < 8) {
                return Err(format!("The password for '{l}' is shorter than 8 characters."));
            }
        }
        Ok(Config {
            addr: env("BOOKSCRAFT_ADDR").unwrap_or_else(|| "0.0.0.0:8080".into()),
            data_dir: PathBuf::from(env("BOOKSCRAFT_DATA").unwrap_or_else(|| "/data".into())),
            web_dir: PathBuf::from(env("BOOKSCRAFT_WEB_DIR").unwrap_or_else(|| "web".into())),
            base_path: normalize_base(&env("BOOKSCRAFT_BASE_PATH").unwrap_or_default()),
            public_url: env("BOOKSCRAFT_PUBLIC_URL").unwrap_or_default(),
            auth,
            user_map: env("BOOKSCRAFT_USER_MAP").map(|s| parse_pairs(&s, '=').into_iter().collect()).unwrap_or_default(),
            seed_demo: env("BOOKSCRAFT_SEED").map(|s| s.to_lowercase() != "blank").unwrap_or(true),
            frame_ancestors: env("BOOKSCRAFT_FRAME_ANCESTORS").unwrap_or_else(|| "'self'".into()),
        })
    }
}

impl Config {
    /// Settings without the sign-in requirement (only used by `--healthcheck`).
    pub fn from_env_relaxed() -> Config {
        Config {
            addr: env("BOOKSCRAFT_ADDR").unwrap_or_else(|| "0.0.0.0:8080".into()),
            data_dir: PathBuf::from(env("BOOKSCRAFT_DATA").unwrap_or_else(|| "/data".into())),
            web_dir: PathBuf::from(env("BOOKSCRAFT_WEB_DIR").unwrap_or_else(|| "web".into())),
            base_path: normalize_base(&env("BOOKSCRAFT_BASE_PATH").unwrap_or_default()),
            public_url: String::new(),
            auth: Auth::None,
            user_map: HashMap::new(),
            seed_demo: true,
            frame_ancestors: "'self'".into(),
        }
    }
}

// ───────────────────────────── HTTP plumbing ─────────────────────────────

#[derive(Debug, Default)]
pub struct Request {
    pub method: String,
    /// Path with the base path removed, always starting with '/'.
    pub path: String,
    pub query: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    pub fn query_param(&self, name: &str) -> Option<String> {
        self.query.split('&').filter_map(|kv| kv.split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
    }
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub content_type: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn new(status: u16, content_type: &str, body: impl Into<Vec<u8>>) -> Response {
        Response { status, content_type: content_type.into(), headers: vec![], body: body.into() }
    }
    pub fn text(status: u16, msg: impl Into<String>) -> Response {
        Response::new(status, "text/plain; charset=utf-8", msg.into().into_bytes())
    }
    pub fn json(status: u16, v: &serde_json::Value) -> Response {
        Response::new(status, "application/json", serde_json::to_vec(v).unwrap_or_default())
    }
    pub fn with(mut self, k: &str, v: impl Into<String>) -> Response {
        self.headers.push((k.into(), v.into()));
        self
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        422 => "Unprocessable Entity",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        _ => "Status",
    }
}

/// Read one request. `base` is the configured base path ("" or "/sub").
pub fn read_request(stream: &mut impl Read, base: &str) -> Result<Request, Response> {
    let mut reader = BufReader::new(stream);
    let mut head = Vec::new();
    loop {
        let mut line = Vec::new();
        let n = reader.read_until(b'\n', &mut line).map_err(|_| Response::text(400, "Bad request"))?;
        if n == 0 {
            return Err(Response::text(400, "Bad request"));
        }
        head.extend_from_slice(&line);
        if head.len() > MAX_HEADER_BYTES {
            return Err(Response::text(431, "Headers too large"));
        }
        if line == b"\r\n" || line == b"\n" {
            break;
        }
    }
    let text = String::from_utf8_lossy(&head);
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or_default().to_uppercase();
    let target = parts.next().unwrap_or("/").to_string();
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
    let mut req = Request { method, headers, ..Default::default() };
    if req.header("Transfer-Encoding").is_some() {
        return Err(Response::text(411, "Send a Content-Length"));
    }
    let len: usize = req.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    if len > MAX_BODY_BYTES {
        return Err(Response::text(413, "Too large"));
    }
    req.body = vec![0; len];
    reader.read_exact(&mut req.body).map_err(|_| Response::text(400, "Incomplete body"))?;
    let (path, query) = target.split_once('?').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((target.clone(), String::new()));
    req.query = query;
    if base.is_empty() {
        req.path = path;
    } else if path == base {
        return Err(Response::text(308, "").with("Location", format!("{base}/")));
    } else if let Some(rest) = path.strip_prefix(base).filter(|r| r.starts_with('/')) {
        req.path = rest.to_string();
    } else {
        return Err(Response::text(404, "Not found"));
    }
    Ok(req)
}

pub fn write_response(stream: &mut impl Write, mut r: Response, head_only: bool, frame_ancestors: &str) -> std::io::Result<()> {
    r.headers.push(("X-Content-Type-Options".into(), "nosniff".into()));
    r.headers.push(("Referrer-Policy".into(), "no-referrer".into()));
    if !r.headers.iter().any(|(k, _)| k == "Content-Security-Policy") {
        r.headers.push(("Content-Security-Policy".into(), format!("frame-ancestors {frame_ancestors}")));
    }
    let mut out = format!("HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n", r.status, reason(r.status), r.content_type, r.body.len());
    for (k, v) in &r.headers {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str("\r\n");
    stream.write_all(out.as_bytes())?;
    if !head_only {
        stream.write_all(&r.body)?;
    }
    stream.flush()
}

// ───────────────────────────── sign-in ─────────────────────────────

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0;
    for c in s.trim().bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub enum Who {
    /// Sign-in is off; the browser chooses the user.
    Anyone,
    User(String),
}

/// Work out who is calling. `Err` carries the response to send (401 / 403).
pub fn authenticate(cfg: &Config, req: &Request) -> Result<Who, Response> {
    let login = match &cfg.auth {
        Auth::None => return Ok(Who::Anyone),
        Auth::Basic(users) => {
            let creds = req.header("Authorization").and_then(|h| h.strip_prefix("Basic ")).and_then(b64_decode).and_then(|b| String::from_utf8(b).ok());
            let ok = creds.as_deref().and_then(|c| c.split_once(':')).and_then(|(l, p)| users.iter().find(|(ul, up)| ul == l && constant_time_eq(up.as_bytes(), p.as_bytes())).map(|(ul, _)| ul.clone()));
            match ok {
                Some(l) => l,
                None => return Err(Response::text(401, "Sign in to BooksCraft.").with("WWW-Authenticate", "Basic realm=\"BooksCraft\", charset=\"UTF-8\"")),
            }
        }
        Auth::Proxy(h) => match req.header(h) {
            Some(v) if !v.is_empty() => v.to_string(),
            _ => return Err(Response::text(401, "Not signed in (no user from the platform).")),
        },
    };
    Ok(Who::User(cfg.user_map.get(&login).cloned().unwrap_or(login)))
}

// ───────────────────────────── application ─────────────────────────────

pub struct Server {
    pub cfg: Config,
    lock: Mutex<i64>, // guards the books file; holds the day of the last automatic backup
}

fn version_of(bytes: &[u8]) -> String {
    format!("{:016x}", fnv64(bytes))
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        "csv" | "txt" | "ofx" | "qfx" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

impl Server {
    pub fn new(cfg: Config) -> Result<Server, String> {
        fs::create_dir_all(&cfg.data_dir).map_err(|e| format!("Can't create data folder {}: {e}", cfg.data_dir.display()))?;
        let s = Server { cfg, lock: Mutex::new(0) };
        if !storage::books_path(&s.cfg.data_dir).exists() {
            let b = if s.cfg.seed_demo { seed::demo_company() } else { seed::blank_company(Date::today().y) };
            s.write_books(&b)?;
        } else {
            let bytes = fs::read(storage::books_path(&s.cfg.data_dir)).map_err(|e| e.to_string())?;
            let b: Books = serde_json::from_slice(&bytes).map_err(|e| format!("The saved books can't be read: {e}"))?;
            for p in b.integrity_report() {
                eprintln!("warning: {p}");
            }
        }
        Ok(s)
    }

    fn write_books(&self, b: &Books) -> Result<String, String> {
        let json = serde_json::to_vec(b).map_err(|e| e.to_string())?;
        let dir = &self.cfg.data_dir;
        let tmp = dir.join("books.json.tmp");
        fs::write(&tmp, &json).map_err(|e| e.to_string())?;
        fs::rename(&tmp, storage::books_path(dir)).map_err(|e| e.to_string())?;
        Ok(version_of(&json))
    }

    fn read_books_bytes(&self) -> Result<Vec<u8>, String> {
        fs::read(storage::books_path(&self.cfg.data_dir)).map_err(|e| e.to_string())
    }

    pub fn handle(&self, req: &Request) -> Response {
        let p = req.path.as_str();
        if p == "/api/health" {
            return Response::text(200, "ok");
        }
        let who = match authenticate(&self.cfg, req) {
            Ok(w) => w,
            Err(r) => return r,
        };
        let user = match &who {
            Who::User(u) => Some(u.clone()),
            Who::Anyone => None,
        };
        let get = req.method == "GET" || req.method == "HEAD";
        match (get, req.method.as_str(), p) {
            (true, _, "/" | "/index.html") => self.static_file("index.html"),
            (_, _, "/api/session") => self.session(user.as_deref()),
            (true, _, "/api/books") => match self.read_books_bytes() {
                Ok(b) => {
                    let v = version_of(&b);
                    Response::new(200, "application/json", b).with("X-Books-Version", v).with("Cache-Control", "no-store")
                }
                Err(e) => Response::text(500, e),
            },
            (_, "PUT", "/api/books") => self.put_books(req, user.as_deref()),
            (_, "POST", "/api/documents") => self.upload_document(req, user.as_deref()),
            (true, _, _) if p.starts_with("/api/documents/") => self.get_document(&p["/api/documents/".len()..]),
            (_, "POST", "/api/backup") => self.backup_now(user.as_deref()),
            (true, _, "/api/backups") => {
                let names: Vec<String> = storage::list_backups(&self.cfg.data_dir).iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).collect();
                Response::json(200, &serde_json::json!(names))
            }
            (true, _, "/api/state/saved-reports") => match fs::read(self.cfg.data_dir.join("saved-reports.json")) {
                Ok(b) => Response::new(200, "application/json", b),
                Err(_) => Response::new(200, "application/json", b"[]".to_vec()),
            },
            (_, "PUT", "/api/state/saved-reports") => {
                if req.body.len() > 1024 * 1024 || serde_json::from_slice::<serde_json::Value>(&req.body).is_err() {
                    return Response::text(400, "Expected a small JSON document.");
                }
                match fs::write(self.cfg.data_dir.join("saved-reports.json"), &req.body) {
                    Ok(()) => Response::text(204, ""),
                    Err(e) => Response::text(500, e.to_string()),
                }
            }
            (true, _, _) if !p.starts_with("/api/") => self.static_file(&p[1..]),
            (false, _, _) if !p.starts_with("/api/") => Response::text(405, "Method not allowed"),
            _ => Response::text(404, "Not found"),
        }
    }

    fn session(&self, user: Option<&str>) -> Response {
        let books: Option<Books> = self.read_books_bytes().ok().and_then(|b| serde_json::from_slice(&b).ok());
        if let (Some(u), Some(b)) = (user, &books) {
            if u == "system" || b.user(u).is_none() {
                return Response::text(403, format!("You're signed in as '{u}', but there's no BooksCraft user with that id. Ask an administrator to add you or map your login with BOOKSCRAFT_USER_MAP."));
            }
        }
        Response::json(200, &serde_json::json!({ "user": user, "auth": self.cfg.auth.mode(), "public_url": self.cfg.public_url }))
    }

    fn put_books(&self, req: &Request, user: Option<&str>) -> Response {
        let new: Books = match serde_json::from_slice(&req.body) {
            Ok(b) => b,
            Err(e) => return Response::text(400, format!("The books couldn't be read: {e}")),
        };
        let mut last_backup_day = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let cur = match self.read_books_bytes() {
            Ok(b) => b,
            Err(e) => return Response::text(500, e),
        };
        let cur_v = version_of(&cur);
        if req.header("X-Books-Version") != Some(cur_v.as_str()) {
            return Response::text(409, "Someone else saved changes first. Reload to get the latest books, then redo your last change.").with("X-Books-Version", cur_v);
        }
        let old: Books = match serde_json::from_slice(&cur) {
            Ok(b) => b,
            Err(e) => return Response::text(500, e.to_string()),
        };
        if let Err(e) = old.validate_update(&new, user) {
            return Response::text(422, e);
        }
        let today = Date::today().days();
        if *last_backup_day != today {
            if storage::backup(&old, &self.cfg.data_dir).is_ok() {
                *last_backup_day = today;
            }
        }
        match self.write_books(&new) {
            Ok(v) => Response::text(200, "saved").with("X-Books-Version", v),
            Err(e) => Response::text(500, e),
        }
    }

    fn may_manage(&self, user: Option<&str>, permission: &str) -> bool {
        let Some(u) = user else { return true };
        self.read_books_bytes().ok().and_then(|b| serde_json::from_slice::<Books>(&b).ok()).is_some_and(|b| b.can(u, permission))
    }

    fn upload_document(&self, req: &Request, user: Option<&str>) -> Response {
        if !self.may_manage(user, crate::engine::perm::DOCUMENTS_MANAGE) {
            return Response::text(403, "Your role can't upload documents.");
        }
        let ext = req.query_param("ext").unwrap_or_default().to_lowercase();
        if !ALLOWED_DOC_EXT.contains(&ext.as_str()) {
            return Response::text(400, "Allowed: PDF, JPG, PNG, CSV, XLSX, DOCX, OFX, QFX, TXT.");
        }
        match storage::store_document_bytes(&self.cfg.data_dir, &ext, &req.body) {
            Ok((name, size, fp)) => Response::json(201, &serde_json::json!({ "stored_as": name, "size": size, "fingerprint": fp })),
            Err(e) => Response::text(400, e),
        }
    }

    fn get_document(&self, name: &str) -> Response {
        if !storage::is_stored_document_name(name) {
            return Response::text(404, "Not found");
        }
        match fs::read(storage::document_path(&self.cfg.data_dir, name)) {
            Ok(b) => Response::new(200, content_type(name), b).with("Content-Security-Policy", "sandbox").with("Cache-Control", "private, no-store"),
            Err(_) => Response::text(404, "Not found"),
        }
    }

    fn backup_now(&self, user: Option<&str>) -> Response {
        if !self.may_manage(user, crate::engine::perm::SETTINGS_MANAGE) {
            return Response::text(403, "Your role can't make backups.");
        }
        let _g = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let b: Books = match self.read_books_bytes().ok().and_then(|b| serde_json::from_slice(&b).ok()) {
            Some(b) => b,
            None => return Response::text(500, "Can't read the books."),
        };
        match storage::backup(&b, &self.cfg.data_dir) {
            Ok(p) => Response::json(201, &serde_json::json!({ "file": p.file_name().map(|n| n.to_string_lossy().to_string()) })),
            Err(e) => Response::text(500, e),
        }
    }

    fn static_file(&self, rel: &str) -> Response {
        let safe = !rel.is_empty() && rel.split('/').all(|seg| !seg.is_empty() && seg != ".." && seg.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)));
        if !safe {
            return Response::text(404, "Not found");
        }
        let path = self.cfg.web_dir.join(rel);
        match fs::read(&path) {
            Ok(b) => {
                let cache = if rel == "index.html" { "no-cache" } else { "public, max-age=300" };
                Response::new(200, content_type(rel), b).with("Cache-Control", cache)
            }
            Err(_) if rel == "index.html" => Response::text(500, format!("The web app isn't built: {} is missing. Build the Docker image, or see DEPLOY.md.", path.display())),
            Err(_) => Response::text(404, "Not found"),
        }
    }

    fn serve_connection(&self, mut stream: TcpStream) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(120)));
        let (resp, head) = match read_request(&mut stream, &self.cfg.base_path) {
            Ok(req) => (self.handle(&req), req.method == "HEAD"),
            Err(r) => (r, false),
        };
        let _ = write_response(&mut stream, resp, head, &self.cfg.frame_ancestors);
    }
}

/// Start serving. Runs until the process is stopped.
pub fn run(cfg: Config) -> Result<(), String> {
    let listener = TcpListener::bind(&cfg.addr).map_err(|e| format!("Can't listen on {}: {e}", cfg.addr))?;
    let server = std::sync::Arc::new(Server::new(cfg)?);
    let c = &server.cfg;
    eprintln!("BooksCraft web server listening on http://{}{}/", c.addr, c.base_path);
    if !c.public_url.is_empty() {
        eprintln!("Public address: {}", c.public_url);
    }
    eprintln!("Data folder: {} · sign-in: {}", c.data_dir.display(), c.auth.mode());
    if c.auth == Auth::None {
        eprintln!("WARNING: sign-in is off (BOOKSCRAFT_AUTH=none). Anyone who can reach this address can read and change the books.");
    }
    for stream in listener.incoming().flatten() {
        let s = server.clone();
        std::thread::spawn(move || s.serve_connection(stream));
    }
    Ok(())
}

/// `--healthcheck`: ask the local server whether it's up (used by Docker).
pub fn healthcheck(cfg: &Config) -> bool {
    let port = cfg.addr.rsplit(':').next().unwrap_or("8080");
    let Ok(mut s) = TcpStream::connect(format!("127.0.0.1:{port}")) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let req = format!("GET {}/api/health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n", cfg.base_path);
    if s.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    out.starts_with("HTTP/1.1 200")
}

/// `--restore <file>`: replace the books with a backup (current books are backed up first).
pub fn restore(cfg: &Config, file: &Path) -> Result<(), String> {
    let b = storage::restore(file)?;
    if let Ok(Some(cur)) = storage::load(&cfg.data_dir) {
        storage::backup(&cur, &cfg.data_dir)?;
    }
    storage::save(&b, &cfg.data_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(dir: &Path, auth: Auth) -> Config {
        Config { addr: "127.0.0.1:0".into(), data_dir: dir.into(), web_dir: dir.join("web"), base_path: String::new(), public_url: String::new(), auth, user_map: HashMap::new(), seed_demo: true, frame_ancestors: "'self'".into() }
    }

    fn req(method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Request {
        Request { method: method.into(), path: path.into(), query: String::new(), headers: headers.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), body: body.to_vec() }
    }

    fn basic(user: &str, pass: &str) -> String {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let data = format!("{user}:{pass}").into_bytes();
        let mut out = String::new();
        for ch in data.chunks(3) {
            let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                if i <= ch.len() {
                    out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        format!("Basic {out}")
    }

    #[test]
    fn sign_in_save_and_conflicts() {
        let dir = std::env::temp_dir().join(format!("bookscraft-server-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let s = Server::new(cfg(&dir, Auth::Basic(vec![("sam".into(), "correct-horse".into()), ("riley".into(), "battery-staple".into())]))).unwrap();

        // Health is public; everything else needs sign-in.
        assert_eq!(s.handle(&req("GET", "/api/health", &[], b"")).status, 200);
        assert_eq!(s.handle(&req("GET", "/api/books", &[], b"")).status, 401);
        assert_eq!(s.handle(&req("GET", "/api/books", &[("Authorization", &basic("sam", "wrong"))], b"")).status, 401);

        let sam = basic("sam", "correct-horse");
        let r = s.handle(&req("GET", "/api/books", &[("Authorization", &sam)], b""));
        assert_eq!(r.status, 200);
        let v = r.headers.iter().find(|h| h.0 == "X-Books-Version").unwrap().1.clone();
        let sess = s.handle(&req("GET", "/api/session", &[("Authorization", &sam)], b""));
        assert!(String::from_utf8_lossy(&sess.body).contains("\"user\":\"sam\""));

        // Sam makes a change and saves it.
        let mut b: Books = serde_json::from_slice(&r.body).unwrap();
        b.mark_notifications_read();
        let cash = b.sys("cash_checking");
        let office = b.sys("office");
        b.create_draft("sam", crate::engine::NewEntry { date: Date::new(2026, 11, 30), description: "Web".into(), source: crate::engine::Source::Manual, lines: vec![crate::engine::Line::dr(office, 500, ""), crate::engine::Line::cr(cash, 500, "")], attachments: vec![] }).unwrap();
        let body = serde_json::to_vec(&b).unwrap();
        let ok = s.handle(&req("PUT", "/api/books", &[("Authorization", &sam), ("X-Books-Version", &v)], &body));
        assert_eq!(ok.status, 200, "{}", String::from_utf8_lossy(&ok.body));

        // Saving again on the old version is a conflict.
        assert_eq!(s.handle(&req("PUT", "/api/books", &[("Authorization", &sam), ("X-Books-Version", &v)], &body)).status, 409);

        // Riley can't save audit records that claim to be Sam's.
        let r2 = s.handle(&req("GET", "/api/books", &[("Authorization", &sam)], b""));
        let v2 = r2.headers.iter().find(|h| h.0 == "X-Books-Version").unwrap().1.clone();
        let mut b2: Books = serde_json::from_slice(&r2.body).unwrap();
        b2.create_draft("sam", crate::engine::NewEntry { date: Date::new(2026, 11, 30), description: "Forged".into(), source: crate::engine::Source::Manual, lines: vec![crate::engine::Line::dr(office, 100, ""), crate::engine::Line::cr(cash, 100, "")], attachments: vec![] }).unwrap();
        let riley = basic("riley", "battery-staple");
        assert_eq!(s.handle(&req("PUT", "/api/books", &[("Authorization", &riley), ("X-Books-Version", &v2)], &serde_json::to_vec(&b2).unwrap())).status, 422);

        // Static files can't escape the web folder; stored documents need exact names.
        assert_eq!(s.handle(&req("GET", "/../books.json", &[("Authorization", &sam)], b"")).status, 404);
        assert_eq!(s.handle(&req("GET", "/api/documents/..%2fbooks.json", &[("Authorization", &sam)], b"")).status, 404);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn base_path_and_parsing() {
        let raw = b"PUT /books/api/books?x=1 HTTP/1.1\r\nHost: a\r\nContent-Length: 2\r\n\r\n{}";
        let r = read_request(&mut &raw[..], "/books").unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str(), r.query.as_str(), r.body.as_slice()), ("PUT", "/api/books", "x=1", &b"{}"[..]));
        let redirect = read_request(&mut &b"GET /books HTTP/1.1\r\n\r\n"[..], "/books").unwrap_err();
        assert_eq!(redirect.status, 308);
        assert_eq!(read_request(&mut &b"GET /other HTTP/1.1\r\n\r\n"[..], "/books").unwrap_err().status, 404);
        assert_eq!(normalize_base("/bookscraft/"), "/bookscraft");
        assert_eq!(normalize_base("/"), "");
        assert_eq!(b64_decode("c2FtOnB3").unwrap(), b"sam:pw");
    }
}
