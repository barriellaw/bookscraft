//! BooksCraft — Accounting & Finance (desktop prototype).
//!
//! Usage:
//!   bookscraft                       open the books (demo company on first run)
//!   bookscraft --screenshot out.png  draw ~120 frames of the demo, save a PNG, exit

use bookscraft::ui;

use eframe::egui;
use bookscraft::{seed, storage, Date};
use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mut shot: Option<PathBuf> = None;
    let mut page: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--screenshot" {
            match args.get(i + 1) {
                Some(p) => shot = Some(PathBuf::from(p)),
                None => {
                    eprintln!("--screenshot needs a file name, e.g. --screenshot shot.png");
                    std::process::exit(2);
                }
            }
            i += 1;
        } else if args[i] == "--page" {
            page = args.get(i + 1).cloned();
            i += 1;
        }
        i += 1;
    }

    let dir = storage::data_dir();
    let (books, persist, today, problems) = if shot.is_some() {
        // Screenshot mode: in-memory demo books on a fixed date, nothing written to disk.
        (seed::demo_company(), false, Date::new(2026, 11, 30), vec![])
    } else {
        let _ = std::fs::create_dir_all(&dir);
        let mut problems = vec![];
        let books = match storage::load(&dir) {
            Ok(Some(b)) => b,
            Ok(None) => {
                let b = seed::demo_company();
                if let Err(e) = storage::save(&b, &dir) {
                    problems.push(format!("Couldn't save the new books: {e}"));
                }
                b
            }
            Err(e) => {
                problems.push(format!("Couldn't open the saved books ({e}). Showing demo data; nothing has been overwritten."));
                seed::demo_company()
            }
        };
        problems.extend(books.integrity_report());
        (books, problems.is_empty() || storage::load(&dir).is_ok(), Date::today(), problems)
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("BooksCraft — Accounting & Finance")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([1024.0, 640.0]);
    if shot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    #[cfg(target_os = "macos")]
    if shot.is_some() {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(false);
        }));
    }

    eframe::run_native(
        "BooksCraft — Accounting & Finance",
        options,
        Box::new(move |cc| {
            ui::widgets::apply_theme(&cc.egui_ctx);
            cc.egui_ctx.set_theme(egui::ThemePreference::Light);
            let mut app = ui::App::new(books, dir, persist, today, shot, problems);
            if let Some(p) = &page {
                app.open_by_label(p);
            }
            Ok(Box::new(app))
        }),
    )
}
