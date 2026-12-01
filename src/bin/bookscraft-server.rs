//! BooksCraft web server. See DEPLOY.md and the notes at the top of `src/server.rs`.
//!
//!   bookscraft-server                    serve (configured by BOOKSCRAFT_* environment variables)
//!   bookscraft-server --healthcheck      exit 0 if the local server answers (for Docker)
//!   bookscraft-server --restore <file>   replace the books with a backup, then exit

use bookscraft::server;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cfg = match server::Config::from_env() {
        Ok(c) => c,
        Err(e) if args.get(1).map(String::as_str) == Some("--healthcheck") => {
            // The health probe doesn't need sign-in settings; fall back to defaults.
            let _ = e;
            server::Config::from_env_relaxed()
        }
        Err(e) => {
            eprintln!("BooksCraft can't start: {e}");
            std::process::exit(2);
        }
    };
    match args.get(1).map(String::as_str) {
        Some("--healthcheck") => std::process::exit(if server::healthcheck(&cfg) { 0 } else { 1 }),
        Some("--restore") => {
            let Some(file) = args.get(2) else {
                eprintln!("usage: bookscraft-server --restore <backup.json>");
                std::process::exit(2);
            };
            match server::restore(&cfg, std::path::Path::new(file)) {
                Ok(()) => eprintln!("Restored {file}. The previous books were backed up first. Restart the server."),
                Err(e) => {
                    eprintln!("Restore failed: {e}");
                    std::process::exit(1);
                }
            }
        }
        Some(other) => {
            eprintln!("Unknown option {other}. Options: --healthcheck, --restore <file>");
            std::process::exit(2);
        }
        None => {
            if let Err(e) = server::run(cfg) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
}
