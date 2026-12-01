//! BooksCraft — Accounting & Finance desktop interface.
//! The UI only reads `Books` through shared references and changes it through engine methods.

pub mod nav;
mod pages_core;
mod pages_ops;
mod pages_more;
pub mod widgets;
pub mod remote;

use egui::{Align, Align2, Color32, CornerRadius, Layout, RichText, Sense, Stroke, Ui, Vec2};
use crate::books::AcctError;
use crate::date::Date;
use crate::model::*;
use crate::money::{parse_amount, Minor};
use crate::reports::{Cell, DashboardData, Report};
use crate::{storage, Books};
use nav::*;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use widgets::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Preset {
    Today,
    ThisWeek,
    ThisMonth,
    LastMonth,
    ThisQuarter,
    LastQuarter,
    YearToDate,
    LastYear,
    Custom,
}

impl Preset {
    pub const ALL: [Preset; 9] = [
        Preset::Today, Preset::ThisWeek, Preset::ThisMonth, Preset::LastMonth, Preset::ThisQuarter, Preset::LastQuarter, Preset::YearToDate,
        Preset::LastYear, Preset::Custom,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Preset::Today => "Today",
            Preset::ThisWeek => "This Week",
            Preset::ThisMonth => "This Month",
            Preset::LastMonth => "Last Month",
            Preset::ThisQuarter => "This Quarter",
            Preset::LastQuarter => "Last Quarter",
            Preset::YearToDate => "Year to Date",
            Preset::LastYear => "Last Year",
            Preset::Custom => "Custom Range",
        }
    }
    pub fn range(self, today: Date, custom: (Date, Date)) -> (Date, Date) {
        match self {
            Preset::Today => (today, today),
            Preset::ThisWeek => (today.week_start(), today),
            Preset::ThisMonth => (today.month_start(), today),
            Preset::LastMonth => {
                let s = today.month_start().add_months(-1);
                (s, s.month_end())
            }
            Preset::ThisQuarter => (today.quarter_start(), today),
            Preset::LastQuarter => {
                let s = today.quarter_start().add_months(-3);
                (s, s.add_months(3).add_days(-1))
            }
            Preset::YearToDate => (today.year_start(), today),
            Preset::LastYear => (Date::new(today.y - 1, 1, 1), Date::new(today.y - 1, 12, 31)),
            Preset::Custom => custom,
        }
    }
}

/// Actions that need a confirmation dialog.
#[derive(Clone, Debug)]
pub enum Pending {
    ReverseJe(Id, Date),
    VoidJe(Id),
    RejectJe(Id),
    SetPeriod(Id, PeriodStatus),
    YearEnd(i32),
    CancelInvoice(Id),
    WriteOff(Id),
    CancelBill(Id),
    RejectExpense(Id),
    ArchiveAccount(Id, bool),
    DisposeAsset(Id, Date, Minor, Id),
    Restore(PathBuf),
    FreshBooks,
    ChangeRole(String, Role),
    SaveSettings(Box<Settings>),
    ReplayEvent(String),
}

pub struct Confirm {
    pub title: String,
    pub body: String,
    pub reason_label: Option<String>,
    pub reason: String,
    pub danger: bool,
    pub action: Pending,
}

pub struct Toast {
    pub text: String,
    pub ok: bool,
    pub until: f64,
}

pub struct Shot {
    pub path: PathBuf,
    pub requested: bool,
    pub done: Arc<Mutex<Option<Result<(), String>>>>,
}

#[derive(Clone, Default)]
pub struct DateRange {
    pub from: String,
    pub to: String,
}

impl DateRange {
    pub fn new(a: Date, b: Date) -> Self {
        DateRange { from: a.to_string(), to: b.to_string() }
    }
    pub fn get(&self) -> Option<(Date, Date)> {
        let a = Date::parse(&self.from)?;
        let b = Date::parse(&self.to)?;
        if a <= b { Some((a, b)) } else { None }
    }
}

pub struct RepState {
    pub range: DateRange,
    pub basis: Basis,
    pub compare: bool,
    pub account: Option<Id>,
    pub budget: Id,
    pub customer: Id,
    pub vendor: Id,
    pub filter: String,
    pub cache: Option<(u64, Report)>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SavedReport {
    pub name: String,
    pub rep: String,
    pub from: String,
    pub to: String,
    pub cash_basis: bool,
    pub compare: bool,
    pub account: Option<Id>,
    pub filter: String,
}

pub struct App {
    pub books: Books,
    pub data_dir: PathBuf,
    pub persist: bool,
    pub saved_rev: u64,
    pub save_error: Option<String>,
    pub user: String,
    pub page: Page,
    pub back: Vec<Page>,
    pub today: Date,
    pub collapsed: Vec<bool>,
    pub nav_filter: String,
    pub search: String,
    pub toasts: Vec<Toast>,
    pub confirm: Option<Confirm>,
    pub je_window: Option<Id>,
    pub acct_window: Option<(Id, DateRange)>,
    pub dash_preset: Preset,
    pub dash_custom: DateRange,
    pub dash_cache: Option<(u64, Date, Date, DashboardData)>,
    pub rep: RepState,
    pub f: pages_core::Forms,
    pub shot: Option<Shot>,
    pub frame: u64,
    pub saved_reports: Vec<SavedReport>,
    pub load_problems: Vec<String>,
    /// Set in the browser version: the connection to the BooksCraft server.
    pub remote: Option<remote::Remote>,
}

impl App {
    pub fn new(books: Books, data_dir: PathBuf, persist: bool, today: Date, shot: Option<PathBuf>, load_problems: Vec<String>) -> Self {
        let fy = books.fiscal_year_start(today);
        let saved_reports = std::fs::read(data_dir.join("saved-reports.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let saved_rev = books.revision();
        App {
            books,
            data_dir,
            persist,
            saved_rev,
            save_error: None,
            user: "jordan".into(),
            page: Page::Dashboard,
            back: vec![],
            today,
            collapsed: (0..NAV.len()).map(|i| i > 1).collect(),
            nav_filter: String::new(),
            search: String::new(),
            toasts: vec![],
            confirm: None,
            je_window: None,
            acct_window: None,
            dash_preset: Preset::YearToDate,
            dash_custom: DateRange::new(fy, today),
            dash_cache: None,
            rep: RepState {
                range: DateRange::new(fy, today),
                basis: Basis::Accrual,
                compare: false,
                account: None,
                budget: 1,
                customer: 1,
                vendor: 1,
                filter: String::new(),
                cache: None,
            },
            f: pages_core::Forms::default(),
            shot: shot.map(|p| Shot { path: p, requested: false, done: Arc::new(Mutex::new(None)) }),
            frame: 0,
            saved_reports,
            load_problems,
            remote: None,
        }
    }

    // ───────────── helpers used by every page ─────────────

    pub fn toast(&mut self, ctx: &egui::Context, text: impl Into<String>, ok: bool) {
        let now = ctx.input(|i| i.time);
        self.toasts.push(Toast { text: text.into(), ok, until: now + if ok { 3.5 } else { 7.0 } });
    }

    /// Run an engine operation as the signed-in user and report the outcome.
    pub fn run<T>(&mut self, ctx: &egui::Context, ok_msg: &str, f: impl FnOnce(&mut Books, &str) -> Result<T, AcctError>) -> Option<T> {
        let user = self.user.clone();
        match f(&mut self.books, &user) {
            Ok(v) => {
                if !ok_msg.is_empty() {
                    self.toast(ctx, ok_msg.to_string(), true);
                }
                Some(v)
            }
            Err(e) => {
                self.toast(ctx, e.to_string(), false);
                None
            }
        }
    }

    /// Open a page by its menu label (used by `--page` in screenshot mode).
    pub fn open_by_label(&mut self, label: &str) {
        for (si, s) in NAV.iter().enumerate() {
            for (l, p) in s.items {
                if l.eq_ignore_ascii_case(label) {
                    self.page = *p;
                    if let Some(c) = self.collapsed.get_mut(si) {
                        *c = false;
                    }
                    return;
                }
            }
        }
    }

    pub fn can(&self, p: &str) -> bool {
        self.books.can(&self.user, p)
    }

    pub fn go(&mut self, p: Page) {
        if p != self.page {
            self.back.push(self.page);
            if self.back.len() > 50 {
                self.back.remove(0);
            }
            self.page = p;
            self.rep.cache = None;
            if let Some(s) = section_of(p) {
                self.collapsed[s] = false;
            }
        }
    }

    pub fn ask(&mut self, title: &str, body: &str, reason: Option<&str>, danger: bool, action: Pending) {
        self.confirm = Some(Confirm { title: title.into(), body: body.into(), reason_label: reason.map(|s| s.to_string()), reason: String::new(), danger, action });
    }

    fn save_if_needed(&mut self) {
        if self.remote.is_some() || !self.persist || self.books.revision() == self.saved_rev {
            return;
        }
        match storage::save(&self.books, &self.data_dir) {
            Ok(()) => {
                self.saved_rev = self.books.revision();
                self.save_error = None;
            }
            Err(e) => self.save_error = Some(e),
        }
    }

    // ───────────── frame ─────────────

    pub fn frame_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.frame += 1;
        self.screenshot_tick(&ctx);
        self.handle_dropped_files(&ctx);

        egui::Panel::top("topbar").exact_size(52.0).frame(egui::Frame::NONE.fill(INK).inner_margin(egui::Margin::symmetric(14, 8))).show(ui, |ui| self.top_bar(ui));
        egui::Panel::left("nav").exact_size(258.0).resizable(false).frame(egui::Frame::NONE.fill(INK_2).inner_margin(egui::Margin::symmetric(8, 10))).show(ui, |ui| self.sidebar(ui));
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(PAPER).inner_margin(egui::Margin::symmetric(22, 16))).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt(("page", format!("{:?}", self.page))).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(ui.available_width());
                self.sync_banner(ui);
                self.page_ui(ui);
            });
        });

        self.je_window_ui(&ctx);
        self.account_window_ui(&ctx);
        self.forms_windows(&ctx);
        self.confirm_ui(&ctx);
        self.toasts_ui(&ctx);
        self.save_if_needed();
        self.sync_remote(&ctx);
    }

    fn screenshot_tick(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        if self.frame >= 120 && !shot.requested {
            shot.requested = true;
            let path = shot.path.clone();
            let done = shot.done.clone();
            ctx.request_screenshot(move |img| {
                let res = (|| -> Result<(), String> {
                    let [w, h] = img.size;
                    let mut buf = Vec::with_capacity(w * h * 4);
                    for p in &img.pixels {
                        buf.extend_from_slice(&p.to_array());
                    }
                    if let Some(dir) = path.parent() {
                        if !dir.as_os_str().is_empty() {
                            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                        }
                    }
                    image::save_buffer(&path, &buf, w as u32, h as u32, image::ColorType::Rgba8).map_err(|e| e.to_string())
                })();
                *done.lock().unwrap() = Some(res);
            });
        }
        let finished = shot.done.lock().unwrap().take();
        if let Some(res) = finished {
            match res {
                Ok(()) => eprintln!("Saved screenshot to {}", shot.path.display()),
                Err(e) => eprintln!("Screenshot failed: {e}"),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.frame > 900 {
            eprintln!("Screenshot timed out");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        #[cfg(all(target_arch = "wasm32", feature = "web"))]
        {
            let files: Vec<(String, Option<web_sys::File>)> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| (f.path().display().to_string(), f.web_file().cloned())).collect());
            if let Some(r) = &self.remote {
                for (name, file) in files {
                    let Some(file) = file else { continue };
                    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
                    let purpose = if matches!(self.page, Page::BankFeeds) && ["csv", "ofx", "qfx"].contains(&ext.as_str()) { remote::Pick::Statement } else { remote::Pick::Document };
                    remote::read_dropped(r.inbox.clone(), ctx.clone(), purpose, name, file);
                }
            }
            return;
        }
        #[allow(unreachable_code)]
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        for p in dropped {
            if p.as_os_str().is_empty() {
                continue;
            }
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            if matches!(self.page, Page::BankFeeds) && ["csv", "ofx", "qfx"].contains(&ext.as_str()) {
                self.f.import_path = p.display().to_string();
            } else {
                self.f.upload_path = p.display().to_string();
                self.f.upload_open = true;
            }
        }
    }

    // ───────────── chrome ─────────────

    fn top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(30.0, 30.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(r, CornerRadius::same(8), PLUM);
            // a small open-book mark
            let c = r.center();
            let st = Stroke::new(1.8, Color32::WHITE);
            for side in [-1.0f32, 1.0] {
                let spine_top = c + Vec2::new(0.0, -5.0);
                let spine_bot = c + Vec2::new(0.0, 8.0);
                let outer_top = c + Vec2::new(10.0 * side, -8.0);
                let outer_bot = c + Vec2::new(10.0 * side, 5.0);
                p.line_segment([spine_top, outer_top], st);
                p.line_segment([outer_top, outer_bot], st);
                p.line_segment([outer_bot, spine_bot], st);
            }
            p.line_segment([c + Vec2::new(0.0, -5.0), c + Vec2::new(0.0, 8.0)], st);
            ui.add_space(4.0);
            ui.label(RichText::new("BooksCraft").color(Color32::WHITE).size(17.0).strong());
            ui.label(RichText::new("/").color(Color32::from_gray(90)));
            ui.label(RichText::new("Accounting & Finance").color(Color32::from_rgb(0xd9, 0xc2, 0xe8)).size(13.0));
            ui.label(RichText::new("/").color(Color32::from_gray(90)));
            ui.label(RichText::new(page_title(self.page)).color(Color32::WHITE).size(13.0));

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // signed-in user (stand-in for the host platform's sign-in)
                let me = self.books.user(&self.user).cloned();
                let label = me.as_ref().map(|u| format!("{} · {}", u.name, u.role.name())).unwrap_or_default();
                let locked = self.remote.as_ref().is_some_and(|r| r.signed_in.is_some());
                if locked {
                    ui.label(RichText::new(label.clone()).color(Color32::WHITE).size(12.5));
                } else {
                egui::ComboBox::from_id_salt("user").width(250.0).selected_text(RichText::new(label).size(12.5)).show_ui(ui, |ui| {
                    let users: Vec<User> = self.books.users().iter().filter(|u| u.id != "system").cloned().collect();
                    for u in users {
                        if ui.selectable_label(self.user == u.id, format!("{} — {}", u.name, u.role.name())).clicked() {
                            self.user = u.id.clone();
                        }
                    }
                });
                }
                ui.label(RichText::new("Signed in as").color(Color32::from_gray(150)).size(11.5));
                let unread = self.books.notifications().iter().filter(|n| !n.read).count();
                let alerts = self.books.alerts(self.today).len();
                let txt = if unread > 0 { format!("Alerts {alerts} · {unread} new") } else { format!("Alerts {alerts}") };
                if ui.add(egui::Button::new(RichText::new(txt).color(Color32::WHITE).size(12.5)).fill(Color32::from_rgb(0x3a, 0x2c, 0x48))).clicked() {
                    self.go(Page::Alerts);
                }
                if self.books_is_demo() {
                    ui.label(RichText::new("DEMO DATA").color(Color32::from_rgb(0xf2, 0xc9, 0x7d)).size(11.0).strong());
                }
                if let Some(e) = &self.save_error {
                    ui.label(RichText::new(format!("Not saved: {e}")).color(Color32::from_rgb(0xff, 0x9a, 0x8a)).size(11.0));
                } else if let Some(r) = &self.remote {
                    let t = if r.saving || self.books.revision() != self.saved_rev { "Saving…" } else { "Saved to server" };
                    ui.label(RichText::new(t).color(Color32::from_gray(150)).size(11.0));
                } else if !self.persist {
                    ui.label(RichText::new("Preview (not saved)").color(Color32::from_gray(150)).size(11.0));
                }
                let resp = ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search entries, invoices, vendors…").desired_width(230.0));
                if resp.has_focus() || !self.search.is_empty() {
                    self.search_popup(ui, resp.rect);
                }
            });
        });
    }

    pub fn books_is_demo(&self) -> bool {
        self.books.customers().iter().any(|c| c.email.ends_with(".example"))
    }

    fn search_popup(&mut self, ui: &mut Ui, anchor: egui::Rect) {
        let q = self.search.trim().to_lowercase();
        if q.len() < 2 {
            return;
        }
        enum Hit {
            Je(Id),
            Acct(Id),
            Page(Page),
        }
        let mut hits: Vec<(String, String, Hit)> = vec![];
        for e in self.books.entries().iter().rev() {
            if e.number.to_lowercase().contains(&q) || e.description.to_lowercase().contains(&q) {
                hits.push((e.number.clone(), e.description.clone(), Hit::Je(e.id)));
            }
            if hits.len() >= 6 {
                break;
            }
        }
        for a in self.books.accounts() {
            if a.name.to_lowercase().contains(&q) || a.number.contains(&q) {
                hits.push((format!("{} {}", a.number, a.name), "Account".into(), Hit::Acct(a.id)));
            }
        }
        for i in self.books.invoices() {
            let c = &self.books.customers()[i.customer as usize - 1];
            if i.number.to_lowercase().contains(&q) || c.name.to_lowercase().contains(&q) {
                hits.push((i.number.clone(), format!("Invoice · {}", c.name), Hit::Page(Page::Invoices(InvF::All))));
            }
        }
        for b in self.books.bills() {
            let v = &self.books.vendors()[b.vendor as usize - 1];
            if b.number.to_lowercase().contains(&q) || v.name.to_lowercase().contains(&q) || b.vendor_ref.to_lowercase().contains(&q) {
                hits.push((b.number.clone(), format!("Bill · {} {}", v.name, b.vendor_ref), Hit::Page(Page::Bills(BillF::All))));
            }
        }
        for s in NAV {
            for (label, p) in s.items {
                if label.to_lowercase().contains(&q) {
                    hits.push((label.to_string(), format!("Page · {}", s.title), Hit::Page(*p)));
                }
            }
        }
        hits.truncate(14);
        let mut chosen = None;
        egui::Area::new(egui::Id::unique("search_popup")).fixed_pos(anchor.left_bottom() + Vec2::new(0.0, 6.0)).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(380.0);
                if hits.is_empty() {
                    muted(ui, "No matches");
                }
                for (i, (a, b, _)) in hits.iter().enumerate() {
                    let r = ui.add(egui::Button::new(RichText::new(format!("{a}   ")).strong()).frame(false).right_text(RichText::new(b).color(MUTED).size(11.5)));
                    if r.clicked() {
                        chosen = Some(i);
                    }
                }
            });
        });
        if let Some(i) = chosen {
            match hits.swap_remove(i).2 {
                Hit::Je(id) => self.je_window = Some(id),
                Hit::Acct(id) => self.open_account(id),
                Hit::Page(p) => self.go(p),
            }
            self.search.clear();
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        ui.add(egui::TextEdit::singleline(&mut self.nav_filter).hint_text("Filter menu").desired_width(f32::INFINITY));
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("navscroll").auto_shrink([false, false]).show(ui, |ui| {
            let filter = self.nav_filter.trim().to_lowercase();
            for (si, s) in NAV.iter().enumerate() {
                let visible: Vec<&(&str, Page)> = s.items.iter().filter(|(l, _)| filter.is_empty() || l.to_lowercase().contains(&filter) || s.title.to_lowercase().contains(&filter)).collect();
                if visible.is_empty() {
                    continue;
                }
                let open = !self.collapsed[si] || !filter.is_empty();
                let head = ui.add(
                    egui::Button::new(RichText::new(format!("{}  {}", if open { "▾" } else { "▸" }, s.title.to_uppercase())).size(11.0).strong().color(Color32::from_gray(160)))
                        .frame(false)
                        .min_size(Vec2::new(ui.available_width(), 22.0)),
                );
                if head.clicked() {
                    self.collapsed[si] = !self.collapsed[si];
                }
                if open {
                    for (label, page) in visible {
                        let active = self.page == *page;
                        let planned = matches!(page, Page::Planned(_));
                        let color = if active { Color32::WHITE } else if planned { Color32::from_gray(120) } else { Color32::from_gray(205) };
                        let mut text = RichText::new(*label).size(13.0).color(color);
                        if planned {
                            text = text.italics();
                        }
                        let b = egui::Button::new(text).fill(if active { PLUM } else { Color32::TRANSPARENT }).corner_radius(CornerRadius::same(6)).min_size(Vec2::new(ui.available_width(), 24.0));
                        let resp = ui.add(b);
                        let resp = if planned { resp.on_hover_text("Planned for a later phase") } else { resp };
                        if resp.clicked() {
                            self.go(*page);
                        }
                    }
                    ui.add_space(6.0);
                }
            }
            ui.add_space(10.0);
            ui.label(RichText::new(format!("{} · Base currency {}", self.books.company().legal_name, self.books.settings().base_currency)).size(11.0).color(Color32::from_gray(120)));
        });
    }

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.toasts.retain(|t| t.until > now);
        if self.toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        egui::Area::new(egui::Id::unique("toasts")).anchor(Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -18.0)).order(egui::Order::Tooltip).show(ctx, |ui| {
            for t in &self.toasts {
                egui::Frame::NONE
                    .fill(if t.ok { TEAL } else { RED })
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.label(RichText::new(&t.text).color(Color32::WHITE));
                    });
                ui.add_space(6.0);
            }
        });
    }

    fn confirm_ui(&mut self, ctx: &egui::Context) {
        let Some(c) = &mut self.confirm else { return };
        let mut decision: Option<bool> = None;
        egui::Modal::new(egui::Id::unique("confirm")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(RichText::new(&c.title).size(17.0).strong());
            ui.add_space(4.0);
            ui.label(&c.body);
            if let Some(l) = &c.reason_label {
                ui.add_space(6.0);
                ui.label(RichText::new(l).strong());
                ui.add(egui::TextEdit::multiline(&mut c.reason).desired_rows(2).desired_width(f32::INFINITY));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let label = if c.danger { "Yes, continue" } else { "Confirm" };
                let r = if c.danger { danger_button(ui, label) } else { primary_button(ui, label) };
                if r.clicked() {
                    decision = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    decision = Some(false);
                }
            });
        });
        match decision {
            Some(true) => {
                let c = self.confirm.take().unwrap();
                self.execute(ctx, c.action, c.reason);
            }
            Some(false) => self.confirm = None,
            None => {}
        }
    }

    fn execute(&mut self, ctx: &egui::Context, action: Pending, reason: String) {
        let today = self.today;
        match action {
            Pending::ReverseJe(id, date) => {
                self.run(ctx, "Reversal posted. The original entry is unchanged and marked Reversed.", |b, u| b.reverse_entry(u, id, date, &reason));
            }
            Pending::VoidJe(id) => {
                self.run(ctx, "Entry voided.", |b, u| b.void_entry(u, id, &reason));
            }
            Pending::RejectJe(id) => {
                self.run(ctx, "Entry sent back to draft.", |b, u| b.reject_entry(u, id, &reason));
            }
            Pending::SetPeriod(id, st) => {
                self.run(ctx, "Period updated.", |b, u| b.set_period_status(u, id, st, &reason));
            }
            Pending::YearEnd(fy) => {
                self.run(ctx, "Year-end closing entry posted.", |b, u| b.year_end_close(u, fy));
            }
            Pending::CancelInvoice(id) => {
                self.run(ctx, "Invoice cancelled.", |b, u| b.cancel_invoice(u, id, today, &reason));
            }
            Pending::WriteOff(id) => {
                self.run(ctx, "Invoice written off.", |b, u| b.write_off_invoice(u, id, today, &reason));
            }
            Pending::CancelBill(id) => {
                self.run(ctx, "Bill cancelled.", |b, u| b.cancel_bill(u, id, today, &reason));
            }
            Pending::RejectExpense(id) => {
                self.run(ctx, "Expense rejected.", |b, u| b.reject_expense(u, id, &reason));
            }
            Pending::ArchiveAccount(id, active) => {
                self.run(ctx, if active { "Account restored." } else { "Account archived." }, |b, u| b.set_account_active(u, id, active));
            }
            Pending::DisposeAsset(id, date, proceeds, to) => {
                self.run(ctx, "Asset disposed.", |b, u| b.dispose_asset(u, id, date, proceeds, to));
            }
            Pending::Restore(path) => match storage::restore(&path) {
                Ok(b) => {
                    if self.persist {
                        let _ = storage::backup(&self.books, &self.data_dir);
                    }
                    self.books = b;
                    self.saved_rev = u64::MAX;
                    self.toast(ctx, "Backup restored (your previous books were backed up first).", true);
                }
                Err(e) => self.toast(ctx, e, false),
            },
            Pending::FreshBooks if self.remote.is_some() => {
                self.toast(ctx, "In the web version, start fresh books on the server (see DEPLOY.md).", false);
            }
            Pending::FreshBooks => {
                if self.persist {
                    let _ = storage::backup(&self.books, &self.data_dir);
                }
                self.books = crate::seed::blank_company(self.today.y);
                self.saved_rev = u64::MAX;
                self.dash_cache = None;
                self.toast(ctx, "Started fresh books with the default chart of accounts. The previous books were backed up.", true);
            }
            Pending::ChangeRole(user, role) => {
                self.run(ctx, "Role changed.", |b, u| b.set_user_role(u, &user, role));
            }
            Pending::SaveSettings(s) => {
                self.run(ctx, "Settings saved.", |b, u| b.update_settings(u, *s, &reason));
            }
            Pending::ReplayEvent(id) => {
                self.run(ctx, "Event replayed.", |b, u| b.replay_event(u, &id));
            }
        }
    }

    // ───────────── shared small widgets ─────────────

    pub fn date_edit(ui: &mut Ui, label: &str, s: &mut String) -> bool {
        ui.label(RichText::new(label).color(MUTED).size(12.0));
        let ok = Date::parse(s).is_some();
        let r = ui.add(egui::TextEdit::singleline(s).desired_width(92.0).text_color(if ok { TEXT } else { RED }));
        r.on_hover_text("YYYY-MM-DD").changed()
    }

    pub fn amount_edit(ui: &mut Ui, s: &mut String, width: f32) -> Option<Minor> {
        let v = parse_amount(s, 2).ok();
        let color = if v.is_some() || s.is_empty() { TEXT } else { RED };
        ui.add(egui::TextEdit::singleline(s).desired_width(width).hint_text("0.00").text_color(color));
        v
    }

    pub fn account_combo(&self, ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, sel: &mut Option<Id>, filter: impl Fn(&Account) -> bool) {
        let text = sel.map(|a| self.books.account_label(a)).unwrap_or_else(|| "Choose account…".into());
        egui::ComboBox::from_id_salt(id).width(240.0).selected_text(text).height(380.0).show_ui(ui, |ui| {
            for a in self.books.accounts().iter().filter(|a| a.active && !a.is_header && filter(a)) {
                if ui.selectable_label(*sel == Some(a.id), format!("{} {}", a.number, a.name)).clicked() {
                    *sel = Some(a.id);
                }
            }
        });
    }

    pub fn open_account(&mut self, id: Id) {
        let (a, b) = self.rep.range.get().unwrap_or((self.books.fiscal_year_start(self.today), self.today));
        self.acct_window = Some((id, DateRange::new(a, b)));
    }

    pub fn page_header(&mut self, ui: &mut Ui, title: &str, subtitle: &str) {
        ui.horizontal(|ui| {
            if !self.back.is_empty() && ui.small_button("← Back").clicked() {
                if let Some(p) = self.back.pop() {
                    self.page = p;
                    self.rep.cache = None;
                }
            }
            ui.label(RichText::new(title).size(24.0).strong().color(TEXT));
        });
        if !subtitle.is_empty() {
            muted(ui, subtitle);
        }
        ui.add_space(8.0);
    }

    pub fn page_ui(&mut self, ui: &mut Ui) {
        if !self.load_problems.is_empty() {
            card(ui, |ui| {
                ui.label(RichText::new("Integrity problems found when loading the books").color(RED).strong());
                for p in &self.load_problems {
                    ui.label(p);
                }
            });
        }
        match self.page {
            Page::Dashboard => self.page_dashboard(ui),
            Page::Health => self.page_health(ui),
            Page::CashPosition => self.page_cash_position(ui),
            Page::Alerts => self.page_alerts(ui),
            Page::Activity => self.page_audit(ui, true),
            Page::Audit => self.page_audit(ui, false),
            Page::Recent => self.page_recent(ui),
            Page::Report(r) => self.page_report(ui, r),
            Page::AccountKey(k) => {
                if let Some(id) = self.books.try_sys(k) {
                    if self.rep.account != Some(id) {
                        self.rep.account = Some(id);
                        self.rep.cache = None;
                    }
                }
                self.page_report(ui, Rep::AccountTxns)
            }
            Page::Journal(f) => self.page_journal(ui, f),
            Page::Accounts => self.page_accounts(ui),
            Page::Periods => self.page_periods(ui),
            Page::Opening => self.page_opening(ui),
            Page::Recurring => self.page_recurring(ui),
            Page::YearEnd => self.page_year_end(ui),
            Page::FinAccounts(f) => self.page_fin_accounts(ui, f),
            Page::BankTxns => self.page_bank_txns(ui),
            Page::BankFeeds => self.page_bank_feeds(ui),
            Page::Reconcile => self.page_reconcile(ui),
            Page::Transfers => self.page_transfers(ui),
            Page::Deposits => self.page_deposits(ui),
            Page::Events(f) => self.page_events(ui, f),
            Page::Deferred => self.page_deferred(ui),
            Page::Invoices(f) => self.page_invoices(ui, f),
            Page::Customers => self.page_customers(ui),
            Page::CustPayments => self.page_cust_payments(ui),
            Page::CreditNotes => self.page_credit_notes(ui),
            Page::Collections => self.page_collections(ui),
            Page::Vendors => self.page_vendors(ui),
            Page::Bills(f) => self.page_bills(ui, f),
            Page::VendorPayments => self.page_vendor_payments(ui),
            Page::VendorCredits => self.page_vendor_credits(ui),
            Page::Schedule => self.page_schedule(ui),
            Page::Expenses(f) => self.page_expenses(ui, f),
            Page::Categories => self.page_categories(ui),
            Page::Approvals => self.page_approvals(ui),
            Page::Assets(f) => self.page_assets(ui, f),
            Page::Liabilities => self.page_liabilities(ui),
            Page::TaxOverview => self.page_tax_overview(ui),
            Page::TaxRates => self.page_tax_rates(ui),
            Page::TaxPayments => self.page_tax_payments(ui),
            Page::TaxExport => self.page_tax_export(ui),
            Page::Budgets => self.page_budgets(ui),
            Page::Forecasts => self.page_forecasts(ui),
            Page::CustomReports => self.page_custom_reports(ui),
            Page::Documents(f) => self.page_documents(ui, f),
            Page::Settings(s) => self.page_settings(ui, s),
            Page::Planned(p) => self.page_planned(ui, p),
        }
    }

    fn page_planned(&mut self, ui: &mut Ui, p: Planned) {
        let (title, phase, text) = p.info();
        self.page_header(ui, title, "");
        card(ui, |ui| {
            ui.horizontal(|ui| {
                pill(ui, "Planned");
                ui.label(RichText::new(phase).color(PLUM).strong());
            });
            ui.add_space(6.0);
            ui.label(text);
            ui.add_space(6.0);
            muted(ui, "Per the blueprint, this module is designed into the data model now and built in its phase, after the earlier phases' acceptance tests pass.");
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame_ui(ui);
    }
}
