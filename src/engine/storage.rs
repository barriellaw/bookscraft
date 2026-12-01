//! Local persistence: the books file, timestamped backups, and a private document store.
//!
//! Desktop stand-in for the BooksCraft backend database and object storage. Files are
//! written atomically (temp file + rename) and checked for integrity when loaded.

use super::books::{fnv64, Books};
use super::date::{fmt_ts, now_ts};
use std::fs;
use std::path::{Path, PathBuf};

pub fn data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("BOOKSCRAFT_DATA") {
        return PathBuf::from(p);
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(a) = std::env::var("APPDATA") {
            return PathBuf::from(a).join("BooksCraft").join("finance");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(h) = std::env::var("HOME") {
            return PathBuf::from(h).join("Library/Application Support/BooksCraft/finance");
        }
    }
    if let Ok(x) = std::env::var("XDG_DATA_HOME") {
        return PathBuf::from(x).join("bookscraft/finance");
    }
    if let Ok(h) = std::env::var("HOME") {
        return PathBuf::from(h).join(".local/share/bookscraft/finance");
    }
    PathBuf::from("bookscraft-data")
}

pub fn books_path(dir: &Path) -> PathBuf {
    dir.join("books.json")
}

pub fn save(books: &Books, dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_vec(books).map_err(|e| e.to_string())?;
    let tmp = dir.join("books.json.tmp");
    fs::write(&tmp, &json).map_err(|e| e.to_string())?;
    fs::rename(&tmp, books_path(dir)).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn load(dir: &Path) -> Result<Option<Books>, String> {
    let p = books_path(dir);
    if !p.exists() {
        return Ok(None);
    }
    let bytes = fs::read(&p).map_err(|e| e.to_string())?;
    let books: Books = serde_json::from_slice(&bytes).map_err(|e| format!("Could not read {}: {e}", p.display()))?;
    Ok(Some(books))
}

pub fn backup(books: &Books, dir: &Path) -> Result<PathBuf, String> {
    let bdir = dir.join("backups");
    fs::create_dir_all(&bdir).map_err(|e| e.to_string())?;
    let stamp = fmt_ts(now_ts()).replace([' ', ':'], "-").replace("-UTC", "");
    let p = bdir.join(format!("books-{stamp}.json"));
    fs::write(&p, serde_json::to_vec_pretty(books).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(p)
}

pub fn list_backups(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir.join("backups"))
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "json")).collect())
        .unwrap_or_default();
    v.sort();
    v.reverse();
    v
}

pub fn restore(path: &Path) -> Result<Books, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let b: Books = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let problems = b.integrity_report();
    if !problems.is_empty() {
        return Err(format!("Backup failed integrity checks: {}", problems.join("; ")));
    }
    Ok(b)
}

/// Copy a file into the private document store, named by content fingerprint.
pub fn store_document(dir: &Path, src: &Path) -> Result<(String, u64, u64), String> {
    let bytes = fs::read(src).map_err(|e| format!("Couldn't read {}: {e}", src.display()))?;
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("bin").to_lowercase();
    store_document_bytes(dir, &ext, &bytes)
}

/// Store uploaded bytes in the private document store. Returns (stored name, size, fingerprint).
pub fn store_document_bytes(dir: &Path, ext: &str, bytes: &[u8]) -> Result<(String, u64, u64), String> {
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err("Files over 25 MB aren't accepted.".into());
    }
    let ext: String = ext.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect::<String>().to_lowercase();
    let ext = if ext.is_empty() { "bin".to_string() } else { ext };
    let fp = fnv64(bytes);
    let ddir = dir.join("documents");
    fs::create_dir_all(&ddir).map_err(|e| e.to_string())?;
    let name = format!("{fp:016x}.{ext}");
    let dest = ddir.join(&name);
    if !dest.exists() {
        fs::write(&dest, bytes).map_err(|e| e.to_string())?;
    }
    Ok((name, bytes.len() as u64, fp))
}

pub const MAX_DOCUMENT_BYTES: usize = 25 * 1024 * 1024;

/// True for names produced by the document store (hex fingerprint + short extension),
/// so a request can never reach outside the documents folder.
pub fn is_stored_document_name(name: &str) -> bool {
    let Some((stem, ext)) = name.split_once('.') else { return false };
    stem.len() == 16 && stem.chars().all(|c| c.is_ascii_hexdigit()) && !ext.is_empty() && ext.len() <= 8 && ext.chars().all(|c| c.is_ascii_alphanumeric())
}

pub fn document_path(dir: &Path, stored_as: &str) -> PathBuf {
    dir.join("documents").join(stored_as)
}

pub fn exports_dir(dir: &Path) -> PathBuf {
    let p = dir.join("exports");
    let _ = fs::create_dir_all(&p);
    p
}
