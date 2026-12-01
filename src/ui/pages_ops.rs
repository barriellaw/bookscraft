//! Banking, revenue events, receivables, payables, expenses and approvals.

use super::nav::*;
use super::widgets::*;
use super::*;
use crate::banking::{parse_csv_statement, parse_ofx_statement};
use crate::money::{fmt_amount, usd};
use crate::operations::{BillDraft, ExpenseDraft, InvoiceDraft};
use crate::revenue::make_event;
use std::collections::HashMap;

#[derive(Clone, Default)]
pub struct InvLineForm {
    pub desc: String,
    pub qty: String,
    pub price: String,
    pub account: Option<Id>,
    pub taxable: bool,
}

#[derive(Clone, Default)]
pub struct InvForm {
    pub customer: Option<Id>,
    pub date: String,
    pub terms: String,
    pub lines: Vec<InvLineForm>,
    pub discount: String,
    pub tax_rate: Option<Id>,
    pub memo: String,
}

#[derive(Clone, Default)]
pub struct PayForm {
    pub customer: Option<Id>,
    pub date: String,
    pub amount: String,
    pub deposit: Option<Id>,
    pub reference: String,
    pub alloc: HashMap<Id, String>,
}

#[derive(Clone, Default)]
pub struct VendorForm {
    pub name: String,
    pub email: String,
    pub taxid: String,
    pub is_1099: bool,
    pub terms: String,
    pub account: Option<Id>,
}

#[derive(Clone, Default)]
pub struct BillForm {
    pub vendor: Option<Id>,
    pub vendor_ref: String,
    pub date: String,
    pub terms: String,
    pub lines: Vec<(String, Option<Id>, String)>,
    pub recurring: bool,
}

#[derive(Clone, Default)]
pub struct ExpForm {
    pub date: String,
    pub vendor: String,
    pub category: Option<Id>,
    pub amount: String,
    pub tax: String,
    /// None = paid personally (reimbursable).
    pub paid_from: Option<Id>,
    pub department: String,
    pub project: String,
    pub description: String,
    pub miles: String,
    pub receipt: Option<Id>,
    pub duplicate_warning: Option<Id>,
}

#[derive(Clone, Default)]
pub struct FinForm {
    pub institution: String,
    pub name: String,
    pub kind: Option<FinKind>,
    pub masked: String,
    pub gl: Option<Id>,
}

pub const EVENT_TEMPLATES: [&str; 9] = [
    "Monthly subscription payment",
    "Annual subscription payment (deferred)",
    "Subscription refund",
    "Shop order completed",
    "Shop order refunded",
    "Chargeback",
    "Processor fee",
    "Payout to bank",
    "Subscription cancelled",
];

fn primary(ui: &mut Ui, enabled: bool, text: &str) -> bool {
    ui.add_enabled(enabled, egui::Button::new(RichText::new(text).color(Color32::WHITE).strong()).fill(PLUM)).clicked()
}

impl App {
    pub(super) fn fin_combo(&self, ui: &mut Ui, id: &str, sel: &mut Option<Id>, filter: impl Fn(&FinancialAccount) -> bool) {
        let text = sel.and_then(|f| self.books.fin_accounts().get(f as usize - 1)).map(|f| f.display_name.clone()).unwrap_or("Choose account…".into());
        egui::ComboBox::from_id_salt(id).width(210.0).selected_text(text).show_ui(ui, |ui| {
            for f in self.books.fin_accounts().iter().filter(|f| filter(f)) {
                ui.selectable_value(sel, Some(f.id), &f.display_name);
            }
        });
    }

    fn cash_combo(&self, ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, sel: &mut Option<Id>) {
        let fins: Vec<Id> = self.books.fin_accounts().iter().map(|f| f.gl_account).collect();
        self.account_combo(ui, id, sel, |a| fins.contains(&a.id) || a.system_key.as_deref() == Some("undeposited"));
    }

    fn date_or_today(&self, s: &str) -> Date {
        Date::parse(s).unwrap_or(self.today)
    }

    // ═══════════════ Banking ═══════════════

    pub(super) fn page_fin_accounts(&mut self, ui: &mut Ui, f: FinF) {
        let (title, sub) = match f {
            FinF::Bank => ("Bank Accounts", "Checking, savings and payment-processor accounts. Each one is linked to a general-ledger account."),
            FinF::Card => ("Credit Card Accounts", "Business cards are liabilities: charges increase what the company owes."),
            FinF::Cash => ("Cash Accounts", "Petty cash and other physical cash."),
        };
        self.page_header(ui, title, sub);
        if primary(ui, self.can(perm::BANKING_MANAGE), "Add account") {
            self.f.fin = Some(FinForm { kind: Some(match f { FinF::Bank => FinKind::Checking, FinF::Card => FinKind::CreditCard, FinF::Cash => FinKind::Cash }), ..Default::default() });
        }
        let rows: Vec<FinancialAccount> = self.books.fin_accounts().iter().filter(|a| match f { FinF::Bank => matches!(a.kind, FinKind::Checking | FinKind::Savings | FinKind::Processor | FinKind::Other), FinF::Card => a.kind == FinKind::CreditCard, FinF::Cash => a.kind == FinKind::Cash }).cloned().collect();
        let today = self.today;
        let mut go = None;
        let mut open = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, ("fin", format!("{f:?}")), &[("Account", 210.0, false), ("Institution", 150.0, false), ("Type", 150.0, false), ("Number", 70.0, false), ("Ledger account", 220.0, false), ("Book balance", 120.0, true), ("Unreviewed", 90.0, true), ("Last reconciled", 110.0, false), ("", 0.0, false)], rows.len(), 400.0, |i, c, ui| {
                let a = &rows[i];
                match c {
                    0 => {
                        ui.label(RichText::new(&a.display_name).strong());
                    }
                    1 => {
                        ui.label(&a.institution);
                    }
                    2 => {
                        ui.label(a.kind.name());
                    }
                    3 => {
                        ui.label(format!("••{}", a.masked_number));
                    }
                    4 => {
                        if ui.link(books.account_label(a.gl_account)).clicked() {
                            open = Some(a.gl_account);
                        }
                    }
                    5 => {
                        let v = books.book_balance(a.gl_account, today);
                        amount(ui, if a.kind == FinKind::CreditCard { -v } else { v });
                    }
                    6 => {
                        let n = books.bank_txns().iter().filter(|t| t.fin_account == a.id && t.status == BankTxnStatus::Unreviewed).count();
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(n.to_string()));
                    }
                    7 => {
                        ui.label(a.last_reconciled.map(|d| d.to_string()).unwrap_or("never".into()));
                    }
                    _ => {
                        if ui.small_button("Transactions").clicked() {
                            go = Some((Page::BankTxns, a.id));
                        }
                        if ui.small_button("Reconcile").clicked() {
                            go = Some((Page::Reconcile, a.id));
                        }
                    }
                }
            });
            if f == FinF::Card {
                muted(ui, "Card balances are shown as amounts owed.");
            }
        });
        if let Some(a) = open {
            self.open_account(a);
        }
        if let Some((p, id)) = go {
            self.f.import_fin = Some(id);
            self.f.recon_fin = Some(id);
            self.go(p);
        }
    }

    pub(super) fn page_bank_txns(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Bank Transactions", "Imported statement lines. Review each one: match it to an existing entry, categorize it, mark it as a transfer, or exclude it. Matching never posts a second time.");
        ui.horizontal(|ui| {
            ui.label("Account");
            let mut sel = self.f.import_fin;
            self.fin_combo(ui, "bt_fin", &mut sel, |_| true);
            if sel.is_some() && ui.small_button("All accounts").clicked() {
                sel = None;
            }
            self.f.import_fin = sel;
        });
        let fin = self.f.import_fin;
        let mut txns: Vec<BankTransaction> = self.books.bank_txns().iter().filter(|t| fin.is_none_or(|f| t.fin_account == f)).cloned().collect();
        txns.sort_by_key(|t| (t.status != BankTxnStatus::Unreviewed, std::cmp::Reverse(t.date)));
        let can = self.can(perm::BANKING_MANAGE);
        let mut act: Option<(u8, Id, Option<Id>)> = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, "btx", &[("Date", 90.0, false), ("Account", 140.0, false), ("Description", 280.0, false), ("Amount", 110.0, true), ("Status", 150.0, false), ("Suggested match", 180.0, false), ("Actions", 0.0, false)], txns.len(), 620.0, |i, c, ui| {
                let t = &txns[i];
                match c {
                    0 => {
                        ui.label(t.date.to_string());
                    }
                    1 => {
                        ui.label(books.fin_accounts().get(t.fin_account as usize - 1).map(|f| f.display_name.clone()).unwrap_or_default());
                    }
                    2 => {
                        ui.label(&t.description).on_hover_text(format!("FITID {} · batch {}", t.fitid, t.batch));
                        if t.possible_duplicate {
                            pill(ui, "Possible duplicate");
                        }
                    }
                    3 => amount(ui, t.amount),
                    4 => {
                        pill(ui, &t.status.name());
                        if let Some(j) = t.status.je() {
                            if ui.small_button(books.entry(j).map(|e| e.number.clone()).unwrap_or_default()).clicked() {
                                act = Some((9, t.id, Some(j)));
                            }
                        }
                    }
                    5 => {
                        if t.status == BankTxnStatus::Unreviewed {
                            for j in books.match_suggestions(t.id).into_iter().take(1) {
                                let e = books.entry(j).unwrap();
                                if ui.add_enabled(can, egui::Button::new(format!("Match {}", e.number)).small()).on_hover_text(&e.description).clicked() {
                                    act = Some((1, t.id, Some(j)));
                                }
                            }
                        }
                    }
                    _ => {
                        if t.status == BankTxnStatus::Unreviewed && can && ui.small_button("Categorize / transfer / exclude…").clicked() {
                            act = Some((2, t.id, None));
                        }
                    }
                }
            });
        });
        match act {
            Some((1, t, Some(j))) => {
                self.run(ui.ctx(), "Matched — no new entry was posted.", |b, u| b.match_bank_txn(u, t, j));
            }
            Some((2, t, _)) => {
                let amt = self.books.bank_txns().iter().find(|x| x.id == t).map(|x| x.amount.abs()).unwrap_or(0);
                self.f.cat_txn = Some((t, vec![(None, fmt_amount(amt, 2).replace(',', ""))], String::new()));
                self.f.cat_other = None;
            }
            Some((9, _, Some(j))) => self.je_window = Some(j),
            _ => {}
        }
    }

    fn cat_window(&mut self, ctx: &egui::Context) {
        let Some((id, mut splits, mut memo)) = self.f.cat_txn.take() else { return };
        let Some(t) = self.books.bank_txns().iter().find(|x| x.id == id).cloned() else { return };
        let mut open = true;
        let mut act = 0u8;
        let mut other = self.f.cat_other;
        egui::Window::new("Review bank transaction").open(&mut open).collapsible(false).default_width(620.0).show(ctx, |ui| {
            ui.label(RichText::new(format!("{} · {} · {}", t.date, t.description, usd(t.amount))).strong());
            muted(ui, if t.amount >= 0 { "Money in: the bank account is debited; choose where it came from." } else { "Money out: the bank account is credited; choose what it was for." });
            ui.add_space(4.0);
            section_title(ui, "Categorize (split across several accounts if needed)");
            let mut remove = None;
            for (i, (acct, amt)) in splits.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    self.account_combo(ui, ("cat", i), acct, |_| true);
                    App::amount_edit(ui, amt, 100.0);
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                if splits.len() > 1 {
                    splits.remove(i);
                }
            }
            let total: Minor = splits.iter().filter_map(|s| parse_amount(&s.1, 2).ok()).sum();
            ui.horizontal(|ui| {
                if ui.small_button("Add split").clicked() {
                    splits.push((None, String::new()));
                }
                let left = t.amount.abs() - total;
                if left == 0 {
                    pill(ui, "Balanced");
                } else {
                    ui.label(RichText::new(format!("{} left to assign", usd(left))).color(RED));
                }
            });
            ui.horizontal(|ui| {
                ui.label("Memo");
                ui.add(egui::TextEdit::singleline(&mut memo).desired_width(320.0));
            });
            if primary_button(ui, "Post categorized entry").clicked() {
                act = 1;
            }
            ui.separator();
            section_title(ui, "Or: transfer between your own accounts");
            ui.horizontal(|ui| {
                self.fin_combo(ui, "cat_other", &mut other, |f| f.id != t.fin_account);
                if ui.button("Record as transfer").clicked() {
                    act = 2;
                }
            });
            ui.separator();
            section_title(ui, "Or: exclude (personal, duplicate, not a business transaction)");
            ui.horizontal(|ui| {
                muted(ui, "Uses the memo above as the reason.");
                if danger_button(ui, "Exclude").clicked() {
                    act = 3;
                }
            });
        });
        self.f.cat_other = other;
        let mut keep = open;
        let ok = match act {
            1 => {
                let s: Vec<(Id, Minor)> = splits.iter().filter_map(|(a, v)| Some(((*a)?, parse_amount(v, 2).ok()?))).collect();
                self.run(ctx, "Categorized and posted.", |b, u| b.categorize_bank_txn(u, id, s, &memo)).is_some()
            }
            2 => match other {
                Some(o) => self.run(ctx, "Recorded as a transfer.", |b, u| b.bank_txn_as_transfer(u, id, o)).is_some(),
                None => {
                    self.toast(ctx, "Choose the other account.", false);
                    false
                }
            },
            3 => {
                if memo.trim().len() < 3 {
                    self.toast(ctx, "Write a short reason in the memo field first.", false);
                    false
                } else {
                    self.run(ctx, "Excluded.", |b, u| b.exclude_bank_txn(u, id, &memo)).is_some()
                }
            }
            _ => false,
        };
        if ok {
            keep = false;
        }
        if keep {
            self.f.cat_txn = Some((id, splits, memo));
        }
    }

    pub(super) fn page_bank_feeds(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Bank Feeds & Statement Import", "Import CSV or OFX/QFX statements. Lines already imported (same bank id or same date+amount+description) are skipped automatically.");
        let can = self.can(perm::BANKING_MANAGE);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Import into");
                let mut sel = self.f.import_fin;
                self.fin_combo(ui, "imp_fin", &mut sel, |_| true);
                self.f.import_fin = sel;
            });
            if self.remote.is_some() {
                ui.horizontal(|ui| {
                    ui.label("Statement file");
                    if ui.button("Choose file…").clicked() {
                        self.pick(ui.ctx(), super::remote::Pick::Statement, ".csv,.ofx,.qfx,.txt");
                    }
                    muted(ui, "or drop it on this page. Its contents appear below for checking.");
                });
            } else {
                ui.horizontal(|ui| {
                    ui.label("Statement file");
                    ui.add(egui::TextEdit::singleline(&mut self.f.import_path).hint_text("Drop a .csv / .ofx / .qfx file on the window, or type its full path").desired_width(520.0));
                });
            }
            ui.collapsing("…or paste statement text", |ui| {
                ui.add(egui::TextEdit::multiline(&mut self.f.import_text).desired_rows(5).desired_width(700.0).hint_text("Date,Description,Amount\n2026-11-03,Card payment,-120.00"));
            });
            muted(ui, "CSV needs columns Date, Description and Amount (or Debit/Credit). Negative amounts are money out.");
            if primary(ui, can && self.f.import_fin.is_some(), "Import statement") {
                let (text, name) = if !self.f.import_path.trim().is_empty() {
                    let p = PathBuf::from(self.f.import_path.trim());
                    match std::fs::read(&p) {
                        Ok(b) => (String::from_utf8_lossy(&b).to_string(), p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
                        Err(e) => {
                            self.toast(ui.ctx(), format!("Can't read the file: {e}"), false);
                            return;
                        }
                    }
                } else {
                    (self.f.import_text.clone(), "pasted.csv".to_string())
                };
                let is_ofx = text.contains("<STMTTRN>") || text.to_uppercase().contains("<OFX>");
                let (lines, errors) = if is_ofx { parse_ofx_statement(&text) } else { parse_csv_statement(&text) };
                let fin = self.f.import_fin.unwrap();
                if let Some(r) = self.run(ui.ctx(), "", |b, u| b.import_statement(u, fin, if is_ofx { "OFX" } else { "CSV" }, &name, lines, errors)) {
                    self.toast(ui.ctx(), format!("Imported {} line(s); skipped {} duplicate(s); {} problem(s).", r.imported, r.skipped_duplicates, r.errors.len()), r.errors.is_empty());
                    self.f.import_text.clear();
                    self.f.import_path.clear();
                }
            }
        });
        ui.add_space(8.0);
        let batches: Vec<ImportBatch> = self.books.import_batches().iter().rev().cloned().collect();
        let books = &self.books;
        card(ui, |ui| {
            section_title(ui, "Import history");
            list_table(ui, "batches", &[("When", 150.0, false), ("Account", 160.0, false), ("File", 220.0, false), ("Format", 70.0, false), ("By", 130.0, false), ("Imported", 80.0, true), ("Skipped dupes", 100.0, true), ("Problems", 0.0, false)], batches.len(), 300.0, |i, c, ui| {
                let b = &batches[i];
                match c {
                    0 => {
                        ui.label(crate::date::fmt_ts(b.ts));
                    }
                    1 => {
                        ui.label(books.fin_accounts().get(b.fin_account as usize - 1).map(|f| f.display_name.clone()).unwrap_or_default());
                    }
                    2 => {
                        ui.label(&b.file_name);
                    }
                    3 => {
                        ui.label(&b.format);
                    }
                    4 => {
                        ui.label(books.user_name(&b.user));
                    }
                    5 => {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(b.imported.to_string()));
                    }
                    6 => {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(b.skipped_duplicates.to_string()));
                    }
                    _ => {
                        ui.label(b.errors.join("; "));
                    }
                }
            });
        });
        ui.add_space(8.0);
        card(ui, |ui| {
            section_title(ui, "Live bank connections");
            muted(ui, "Direct bank-feed connections (through an aggregator) are a later phase. Today every account works through statement import; nothing is ever posted from a feed without review.");
        });
    }

    pub(super) fn page_reconcile(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Bank Reconciliation", "Tick the book entries that appear on the statement. The difference must be zero; otherwise an explained adjustment is required.");
        if self.f.recon_date.is_empty() {
            self.f.recon_date = self.today.add_months(-1).month_end().to_string();
        }
        let mut fin = self.f.recon_fin;
        ui.horizontal(|ui| {
            ui.label("Account");
            self.fin_combo(ui, "rec_fin", &mut fin, |f| f.kind != FinKind::Processor);
            App::date_edit(ui, "Statement ending", &mut self.f.recon_date);
            ui.label(RichText::new("Statement ending balance").color(MUTED).size(12.0));
            App::amount_edit(ui, &mut self.f.recon_balance, 110.0);
        });
        self.f.recon_fin = fin;
        let (Some(fin), Some(date)) = (fin, Date::parse(&self.f.recon_date)) else {
            muted(ui, "Choose an account and statement date.");
            self.past_recons(ui);
            return;
        };
        let fa = self.books.fin_accounts()[fin as usize - 1].clone();
        let lines = self.books.uncleared_book_lines(fin, date);
        let key = (fin, self.f.recon_date.clone());
        if self.f.recon_loaded.as_ref() != Some(&key) {
            let confirmed = self.books.bank_confirmed(fin);
            self.f.recon_cleared = lines.iter().filter(|l| confirmed.contains(&l.je)).map(|l| (l.je, l.line)).collect();
            self.f.recon_loaded = Some(key);
        }
        let sign = if fa.kind == FinKind::CreditCard { -1 } else { 1 };
        let opening = fa.last_reconciled_balance;
        let cleared: Minor = lines.iter().filter(|l| self.f.recon_cleared.contains(&(l.je, l.line))).map(|l| l.amount * sign).sum();
        let stmt = parse_amount(&self.f.recon_balance, 2).ok();
        let diff = stmt.map(|s| s - (opening + cleared));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let w = 200.0;
            stat_card(ui, w, "Opening (last reconciled)", opening, &fa.last_reconciled.map(|d| d.to_string()).unwrap_or("first reconciliation".into()), BLUE);
            stat_card(ui, w, "Cleared this statement", cleared, &format!("{} items ticked", self.f.recon_cleared.len()), TEAL);
            stat_card(ui, w, "Statement balance", stmt.unwrap_or(0), "from the bank statement", PLUM);
            stat_card(ui, w, "Difference", diff.unwrap_or(0), if diff == Some(0) { "balanced — ready to finish" } else { "must be zero or explained" }, if diff == Some(0) { TEAL } else { RED });
        });
        let mut toggle = None;
        let set = &self.f.recon_cleared;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                section_title(ui, "Uncleared book entries through the statement date");
                if ui.small_button("Tick all").clicked() {
                    toggle = Some(None);
                }
            });
            list_table(ui, "rec_lines", &[("Cleared", 70.0, false), ("Date", 90.0, false), ("Entry", 100.0, false), ("Description", 360.0, false), ("Deposit", 110.0, true), ("Payment", 0.0, true)], lines.len(), 380.0, |i, c, ui| {
                let l = &lines[i];
                match c {
                    0 => {
                        let mut on = set.contains(&(l.je, l.line));
                        if ui.checkbox(&mut on, "").changed() {
                            toggle = Some(Some((l.je, l.line)));
                        }
                    }
                    1 => {
                        ui.label(l.date.to_string());
                    }
                    2 => {
                        ui.label(&l.number);
                    }
                    3 => {
                        ui.label(&l.description);
                    }
                    4 => amount_opt(ui, (l.amount * sign).max(0)),
                    _ => amount_opt(ui, (-l.amount * sign).max(0)),
                }
            });
        });
        match toggle {
            Some(Some(k)) => {
                if !self.f.recon_cleared.remove(&k) {
                    self.f.recon_cleared.insert(k);
                }
            }
            Some(None) => {
                self.f.recon_cleared = lines.iter().map(|l| (l.je, l.line)).collect();
            }
            None => {}
        }
        ui.horizontal(|ui| {
            if diff.is_some_and(|d| d != 0) {
                ui.label("Adjustment reason");
                ui.add(egui::TextEdit::singleline(&mut self.f.recon_reason).desired_width(300.0).hint_text("e.g. bank fee not yet recorded"));
            }
            if primary(ui, self.can(perm::BANKING_RECONCILE) && stmt.is_some(), "Finish reconciliation") {
                let cl: Vec<(Id, usize)> = self.f.recon_cleared.iter().cloned().collect();
                let reason = if diff.is_some_and(|d| d != 0) { Some(self.f.recon_reason.clone()) } else { None };
                if self.run(ui.ctx(), "Reconciliation completed and saved.", |b, u| b.complete_reconciliation(u, fin, date, stmt.unwrap(), cl, reason)).is_some() {
                    self.f.recon_balance.clear();
                    self.f.recon_reason.clear();
                    self.f.recon_loaded = None;
                }
            }
        });
        self.past_recons(ui);
    }

    fn past_recons(&mut self, ui: &mut Ui) {
        let recs: Vec<Reconciliation> = self.books.reconciliations().iter().rev().cloned().collect();
        let books = &self.books;
        let mut open = None;
        ui.add_space(8.0);
        card(ui, |ui| {
            section_title(ui, "Reconciliation history");
            list_table(ui, "rech", &[("Account", 170.0, false), ("Statement date", 110.0, false), ("Opening", 110.0, true), ("Deposits", 110.0, true), ("Payments", 110.0, true), ("Statement", 110.0, true), ("Adjustment", 160.0, false), ("By", 0.0, false)], recs.len(), 260.0, |i, c, ui| {
                let r = &recs[i];
                match c {
                    0 => {
                        ui.label(books.fin_accounts().get(r.fin_account as usize - 1).map(|f| f.display_name.clone()).unwrap_or_default());
                    }
                    1 => {
                        ui.label(r.statement_date.to_string());
                    }
                    2 => amount(ui, r.opening_balance),
                    3 => amount(ui, r.cleared_deposits),
                    4 => amount(ui, r.cleared_payments),
                    5 => amount(ui, r.statement_balance),
                    6 => match r.adjustment_je {
                        Some(j) => {
                            if ui.link(format!("{} — {}", books.entry(j).map(|e| e.number.clone()).unwrap_or_default(), r.adjustment_reason)).clicked() {
                                open = Some(j);
                            }
                        }
                        None => {
                            ui.label(RichText::new("none").color(MUTED));
                        }
                    },
                    _ => {
                        ui.label(format!("{} · {}", books.user_name(&r.completed_by), crate::date::fmt_ts(r.completed_at)));
                    }
                }
            });
        });
        if open.is_some() {
            self.je_window = open;
        }
    }

    fn entries_by_source(&self, pred: impl Fn(&Source) -> bool) -> Vec<Id> {
        self.books.entries().iter().rev().filter(|e| e.status.in_ledger() && pred(&e.source)).map(|e| e.id).collect()
    }

    fn entry_list(&mut self, ui: &mut Ui, id: &str, ids: &[Id]) {
        let mut open = None;
        let books = &self.books;
        list_table(ui, id, &[("Entry", 100.0, false), ("Date", 90.0, false), ("Description", 420.0, false), ("Status", 100.0, false), ("Amount", 0.0, true)], ids.len(), 360.0, |i, c, ui| {
            let e = books.entry(ids[i]).unwrap();
            match c {
                0 => {
                    if ui.link(&e.number).clicked() {
                        open = Some(e.id);
                    }
                }
                1 => {
                    ui.label(e.txn_date.to_string());
                }
                2 => {
                    ui.label(&e.description);
                }
                3 => pill(ui, e.status.name()),
                _ => amount(ui, e.total_debits()),
            }
        });
        if open.is_some() {
            self.je_window = open;
        }
    }

    pub(super) fn page_transfers(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Transfers", "Moving money between your own accounts is not income or expense.");
        if self.f.transfer.is_none() {
            self.f.transfer = Some((None, None, self.today.to_string(), String::new(), String::new()));
        }
        let (mut from, mut to, mut date, mut amt, mut memo) = self.f.transfer.take().unwrap();
        let mut go = false;
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("From");
                self.fin_combo(ui, "tr_from", &mut from, |_| true);
                ui.label("To");
                self.fin_combo(ui, "tr_to", &mut to, |_| true);
                App::date_edit(ui, "Date", &mut date);
                ui.label("Amount");
                App::amount_edit(ui, &mut amt, 100.0);
                ui.label("Memo");
                ui.add(egui::TextEdit::singleline(&mut memo).desired_width(200.0));
                go = primary(ui, self.can(perm::BANKING_MANAGE), "Record transfer");
            });
        });
        if go {
            match (from, to, Date::parse(&date), parse_amount(&amt, 2)) {
                (Some(a), Some(b), Some(d), Ok(v)) => {
                    if self.run(ui.ctx(), "Transfer posted.", |bk, u| bk.transfer(u, a, b, d, v, &memo)).is_some() {
                        amt.clear();
                        memo.clear();
                    }
                }
                _ => self.toast(ui.ctx(), "Fill in both accounts, a valid date and an amount.", false),
            }
        }
        self.f.transfer = Some((from, to, date, amt, memo));
        ui.add_space(8.0);
        let ids = self.entries_by_source(|s| matches!(s, Source::Transfer));
        card(ui, |ui| {
            section_title(ui, "Transfer history");
            self.entry_list(ui, "trl", &ids);
        });
    }

    pub(super) fn page_deposits(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Deposits", "Customer payments received into Undeposited Funds wait here until they're deposited together, matching the bank's single deposit line.");
        let pays: Vec<CustomerPayment> = self.books.undeposited_payments().into_iter().cloned().collect();
        if self.f.dep_date.is_empty() {
            self.f.dep_date = self.today.to_string();
        }
        let mut toggle = None;
        let books = &self.books;
        let sel = &self.f.dep_sel;
        card(ui, |ui| {
            section_title(ui, "Undeposited funds");
            list_table(ui, "undep", &[("Include", 70.0, false), ("Date", 90.0, false), ("Customer", 220.0, false), ("Reference", 200.0, false), ("Amount", 0.0, true)], pays.len(), 300.0, |i, c, ui| {
                let p = &pays[i];
                match c {
                    0 => {
                        let mut on = sel.contains(&p.id);
                        if ui.checkbox(&mut on, "").changed() {
                            toggle = Some(p.id);
                        }
                    }
                    1 => {
                        ui.label(p.date.to_string());
                    }
                    2 => {
                        ui.label(books.customers().get(p.customer as usize - 1).map(|c| c.name.clone()).unwrap_or_default());
                    }
                    3 => {
                        ui.label(&p.reference);
                    }
                    _ => amount(ui, p.amount),
                }
            });
            if pays.is_empty() {
                muted(ui, "Nothing waiting to be deposited.");
            }
        });
        if let Some(t) = toggle {
            if !self.f.dep_sel.remove(&t) {
                self.f.dep_sel.insert(t);
            }
        }
        let total: Minor = pays.iter().filter(|p| self.f.dep_sel.contains(&p.id)).map(|p| p.amount).sum();
        let mut dfin = self.f.dep_fin;
        let mut go = false;
        ui.horizontal(|ui| {
            ui.label("Deposit to");
            self.fin_combo(ui, "dep_fin", &mut dfin, |f| matches!(f.kind, FinKind::Checking | FinKind::Savings));
            App::date_edit(ui, "Date", &mut self.f.dep_date);
            ui.label(RichText::new(format!("Total {}", usd(total))).strong());
            go = primary(ui, self.can(perm::BANKING_MANAGE) && total > 0 && dfin.is_some(), "Make deposit");
        });
        self.f.dep_fin = dfin;
        if go {
            let ids: Vec<Id> = self.f.dep_sel.iter().cloned().collect();
            let d = self.date_or_today(&self.f.dep_date);
            if self.run(ui.ctx(), "Deposit posted.", |b, u| b.make_deposit(u, &ids, dfin.unwrap(), d)).is_some() {
                self.f.dep_sel.clear();
            }
        }
        ui.add_space(8.0);
        let ids = self.entries_by_source(|s| matches!(s, Source::Deposit));
        card(ui, |ui| {
            section_title(ui, "Deposit history");
            self.entry_list(ui, "depl", &ids);
        });
    }

    // ═══════════════ Revenue events ═══════════════

    fn build_sim_event(&self, idx: usize, id: &str, amt: Minor) -> SourceEvent {
        let d = self.today;
        let cref = format!("cus_{}", &id[id.len().saturating_sub(4)..]);
        let (conn, kind) = match idx {
            0 => ("BooksCraft Subscriptions", EventKind::SubscriptionPaymentSucceeded { plan: Plan::Monthly, amount: amt, service_start: d, customer_ref: cref }),
            1 => ("BooksCraft Subscriptions", EventKind::SubscriptionPaymentSucceeded { plan: Plan::Annual, amount: amt, service_start: d, customer_ref: cref }),
            2 => ("BooksCraft Subscriptions", EventKind::SubscriptionRefunded { amount: amt, customer_ref: cref }),
            3 => {
                let tax = amt * 8 / 100;
                ("BooksCraft Shop", EventKind::ShopOrderCompleted { gross: amt, discount: 0, tax, shipping: 599, order_ref: format!("ord_{id}") })
            }
            4 => ("BooksCraft Shop", EventKind::ShopOrderRefunded { amount: amt, order_ref: format!("ord_{id}") }),
            5 => ("Stripe", EventKind::ChargebackCreated { amount: amt, fee: 1500, reference: format!("dp_{id}") }),
            6 => ("Stripe", EventKind::PaymentFeeRecorded { amount: amt, reference: format!("fee_{id}") }),
            7 => ("Stripe", EventKind::PayoutCompleted { amount: amt, payout_ref: format!("po_{id}") }),
            _ => ("BooksCraft Subscriptions", EventKind::SubscriptionCancelled { customer_ref: cref }),
        };
        make_event(conn, id, d, kind)
    }

    pub(super) fn page_events(&mut self, ui: &mut Ui, f: EvF) {
        let (title, sub) = match f {
            EvF::All => ("Sales Transactions", "Every subscription, shop and payment-processor event, recorded exactly once."),
            EvF::Subscription => ("Subscription Revenue", "Monthly plans are recognized at once; annual plans go to Deferred Revenue and are recognized monthly."),
            EvF::Shop => ("Product Sales", "Shop orders: gross revenue, discounts, shipping and sales tax are booked separately."),
            EvF::Refunds => ("Refunds", "Refunds reduce revenue (and unrecognized deferred revenue first)."),
            EvF::Chargebacks => ("Chargebacks", "Disputed payments and their fees."),
        };
        self.page_header(ui, title, sub);
        if self.f.ev_id.is_empty() {
            self.f.ev_id = format!("evt_{}", self.books.events().len() + 1001);
            self.f.ev_amount = "29.00".into();
        }
        let mut send: Option<u8> = None;
        card(ui, |ui| {
            section_title(ui, "Event simulator (stands in for the live connectors in this prototype)");
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("evk").width(280.0).selected_text(EVENT_TEMPLATES[self.f.ev_kind]).show_ui(ui, |ui| {
                    for (i, t) in EVENT_TEMPLATES.iter().enumerate() {
                        ui.selectable_value(&mut self.f.ev_kind, i, *t);
                    }
                });
                ui.label("Event id");
                ui.add(egui::TextEdit::singleline(&mut self.f.ev_id).desired_width(120.0));
                ui.label("Amount");
                App::amount_edit(ui, &mut self.f.ev_amount, 90.0);
                let can = self.can(perm::EVENTS_PROCESS);
                if primary(ui, can, "Send event") {
                    send = Some(0);
                }
                if ui.add_enabled(can, egui::Button::new("Send the same event again")).on_hover_text("Shows idempotency: a repeated delivery never posts twice").clicked() {
                    send = Some(1);
                }
                if ui.add_enabled(can, egui::Button::new("Send with a forged signature")).clicked() {
                    send = Some(2);
                }
            });
            muted(ui, "Signatures are checked per connector with demo secrets. Real connector secrets belong in a secret store, never in the app.");
        });
        if let Some(s) = send {
            let amt = parse_amount(&self.f.ev_amount, 2).unwrap_or(0);
            let mut ev = self.build_sim_event(self.f.ev_kind, &self.f.ev_id.clone(), amt);
            if s == 2 {
                ev.signature ^= 0xdead_beef;
            }
            if s == 1 {
                if let Some(last) = self.f.ev_last.clone() {
                    ev = last;
                }
            }
            if let Some(o) = self.run(ui.ctx(), "", |b, u| b.process_event(u, ev.clone())) {
                if o.duplicate {
                    self.toast(ui.ctx(), format!("Duplicate delivery of {} — nothing new was posted (returned the original {} entr{}).", ev.id, o.entries.len(), if o.entries.len() == 1 { "y" } else { "ies" }), true);
                } else {
                    self.toast(ui.ctx(), format!("{} processed: {} journal entr{} posted.", ev.id, o.entries.len(), if o.entries.len() == 1 { "y" } else { "ies" }), true);
                    self.f.ev_last = Some(ev);
                    self.f.ev_id = format!("evt_{}", self.books.events().len() + 1001);
                }
            }
        }
        ui.add_space(8.0);
        if f == EvF::All {
            let (a, b) = (self.books.fiscal_year_start(self.today), self.today);
            let summary = self.books.processor_summary(a, b);
            card(ui, |ui| {
                section_title(ui, "Processor clearing, fiscal year to date");
                let w = ((ui.available_width() - 10.0 * (summary.len() as f32 - 1.0)) / summary.len().max(1) as f32).clamp(120.0, 200.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    for (l, v) in &summary {
                        stat_card(ui, w, l, *v, "", PLUM).on_hover_text(l.as_str());
                    }
                });
            });
            ui.add_space(8.0);
        }
        let evs: Vec<EventRecord> = self
            .books
            .events()
            .iter()
            .rev()
            .filter(|r| match f {
                EvF::All => true,
                EvF::Subscription => matches!(r.event.kind, EventKind::SubscriptionPaymentSucceeded { .. } | EventKind::SubscriptionRenewed { .. } | EventKind::SubscriptionCancelled { .. }),
                EvF::Shop => matches!(r.event.kind, EventKind::ShopOrderCompleted { .. }),
                EvF::Refunds => matches!(r.event.kind, EventKind::SubscriptionRefunded { .. } | EventKind::ShopOrderRefunded { .. }),
                EvF::Chargebacks => matches!(r.event.kind, EventKind::ChargebackCreated { .. }),
            })
            .cloned()
            .collect();
        let mut open = None;
        let mut replay = None;
        let can = self.can(perm::EVENTS_PROCESS);
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, ("evl", format!("{f:?}")), &[("Received", 140.0, false), ("Event id", 110.0, false), ("Connector", 150.0, false), ("Type", 210.0, false), ("Status", 100.0, false), ("Tries", 50.0, true), ("Dupes", 50.0, true), ("Entries", 150.0, false), ("Details", 0.0, false)], evs.len(), 520.0, |i, c, ui| {
                let r = &evs[i];
                match c {
                    0 => {
                        ui.label(crate::date::fmt_ts(r.received_at));
                    }
                    1 => {
                        ui.label(RichText::new(&r.event.id).monospace());
                    }
                    2 => {
                        ui.label(&r.event.connector);
                    }
                    3 => {
                        ui.label(RichText::new(r.event.kind.type_name()).monospace().size(12.0));
                    }
                    4 => pill(ui, match r.status { EventStatus::Processed => "Processed", EventStatus::Failed => "Failed", EventStatus::DeadLetter => "Dead letter" }),
                    5 => {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(r.attempts.to_string()));
                    }
                    6 => {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(r.duplicate_deliveries.to_string()));
                    }
                    7 => {
                        for j in &r.journal_entries {
                            if ui.small_button(books.entry(*j).map(|e| e.number.clone()).unwrap_or_default()).clicked() {
                                open = Some(*j);
                            }
                        }
                    }
                    _ => {
                        if r.status != EventStatus::Processed {
                            ui.label(RichText::new(&r.error).color(RED));
                            if can && ui.small_button("Replay").clicked() {
                                replay = Some(r.event.id.clone());
                            }
                        } else {
                            ui.label(RichText::new(books.event_summary_text(r)).color(MUTED));
                        }
                    }
                }
            });
        });
        if open.is_some() {
            self.je_window = open;
        }
        if let Some(id) = replay {
            self.ask(&format!("Replay {id}?"), "Re-runs the stored event payload. If it succeeds, its entries are posted once.", None, false, Pending::ReplayEvent(id));
        }
    }

    pub(super) fn page_deferred(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Deferred Revenue", "Annual subscriptions are recognized evenly over the service months; any remainder cent goes to the last month.");
        if self.f.run_date.is_empty() {
            self.f.run_date = self.today.to_string();
        }
        let total = self.books.deferred_unrecognized();
        let gl = self.books.try_sys("deferred_rev").map(|a| self.books.natural_balance(a, None, Some(self.today))).unwrap_or(0);
        ui.horizontal(|ui| {
            stat_card(ui, 230.0, "Unrecognized (schedules)", total, "sum of future months", PLUM);
            stat_card(ui, 230.0, "Deferred Revenue (ledger)", gl, if gl == total { "ties to schedules" } else { "differs — run recognition" }, if gl == total { TEAL } else { AMBER });
        });
        ui.horizontal(|ui| {
            App::date_edit(ui, "Recognize through", &mut self.f.run_date);
            if primary(ui, self.can(perm::JOURNAL_POST), "Run revenue recognition") {
                let d = self.date_or_today(&self.f.run_date);
                if let Some(n) = self.run(ui.ctx(), "", |b, u| b.run_revenue_recognition(u, d)) {
                    self.toast(ui.ctx(), format!("{n} recognition entr{} posted.", if n == 1 { "y" } else { "ies" }), true);
                }
            }
        });
        let scheds: Vec<DeferredSchedule> = self.books.deferred().to_vec();
        let today = self.today;
        card(ui, |ui| {
            list_table(ui, "defs", &[("Source event", 140.0, false), ("Customer", 140.0, false), ("Service start", 110.0, false), ("Total", 110.0, true), ("Recognized", 110.0, true), ("Remaining", 110.0, true), ("Months done", 100.0, true), ("Next", 0.0, false)], scheds.len(), 520.0, |i, c, ui| {
                let s = &scheds[i];
                let rec: Minor = s.lines.iter().filter(|l| l.2.is_some()).map(|l| l.1).sum();
                match c {
                    0 => {
                        ui.label(RichText::new(&s.source_event).monospace());
                    }
                    1 => {
                        ui.label(&s.customer_ref);
                    }
                    2 => {
                        ui.label(s.start.to_string());
                    }
                    3 => amount(ui, s.total),
                    4 => amount(ui, rec),
                    5 => amount(ui, s.total - rec),
                    6 => {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(format!("{}/{}", s.lines.iter().filter(|l| l.2.is_some()).count(), s.lines.len())));
                    }
                    _ => {
                        if let Some(l) = s.lines.iter().find(|l| l.2.is_none()) {
                            ui.label(RichText::new(format!("{} {}{}", l.0, usd(l.1), if l.0 <= today { " · due" } else { "" })).color(if l.0 <= today { AMBER } else { MUTED }));
                        } else {
                            pill(ui, "Done");
                        }
                    }
                }
            });
        });
    }

    // ═══════════════ Receivables ═══════════════

    fn cust_name(&self, id: Id) -> String {
        self.books.customers().get(id as usize - 1).map(|c| c.name.clone()).unwrap_or_default()
    }
    fn vend_name(&self, id: Id) -> String {
        self.books.vendors().get(id as usize - 1).map(|c| c.name.clone()).unwrap_or_default()
    }

    pub(super) fn new_invoice_form(&mut self, customer: Option<Id>) {
        let rev = self.books.try_sys("rev_product");
        self.f.invoice = Some(InvForm { customer, date: self.today.to_string(), terms: self.books.settings().default_invoice_terms.to_string(), lines: vec![InvLineForm { qty: "1".into(), account: rev, taxable: true, ..Default::default() }], ..Default::default() });
    }

    pub(super) fn page_invoices(&mut self, ui: &mut Ui, f: InvF) {
        let title = match f { InvF::All => "Invoices", InvF::Draft => "Draft Invoices", InvF::Outstanding => "Outstanding Invoices", InvF::Overdue => "Overdue Invoices" };
        self.page_header(ui, title, "Finalizing an invoice posts Dr Accounts Receivable / Cr Revenue (and Sales Tax Payable). Drafts never touch the ledger.");
        ui.horizontal(|ui| {
            for (l, ff) in [("All", InvF::All), ("Drafts", InvF::Draft), ("Outstanding", InvF::Outstanding), ("Overdue", InvF::Overdue)] {
                if ui.selectable_label(f == ff, l).clicked() {
                    self.page = Page::Invoices(ff);
                }
            }
            ui.separator();
            if primary(ui, self.can(perm::INVOICES_MANAGE), "New invoice") {
                self.new_invoice_form(None);
            }
        });
        let today = self.today;
        let invs: Vec<(Invoice, InvoiceStatus, Minor)> = self
            .books
            .invoices()
            .iter()
            .rev()
            .map(|i| (i.clone(), self.books.invoice_status(i, today), self.books.invoice_balance(i)))
            .filter(|(_, s, _)| match f {
                InvF::All => true,
                InvF::Draft => matches!(s, InvoiceStatus::Draft | InvoiceStatus::PendingApproval),
                InvF::Outstanding => matches!(s, InvoiceStatus::Sent | InvoiceStatus::PartiallyPaid | InvoiceStatus::Overdue),
                InvF::Overdue => *s == InvoiceStatus::Overdue,
            })
            .collect();
        let total: Minor = invs.iter().map(|x| x.2).sum();
        let mut open = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, ("inv", format!("{f:?}")), &[("Invoice", 100.0, false), ("Customer", 210.0, false), ("Issued", 90.0, false), ("Due", 90.0, false), ("Status", 130.0, false), ("Total", 110.0, true), ("Balance due", 110.0, true), ("Memo", 0.0, false)], invs.len(), 560.0, |i, c, ui| {
                let (inv, st, bal) = &invs[i];
                match c {
                    0 => {
                        if ui.link(&inv.number).clicked() {
                            open = Some(inv.id);
                        }
                    }
                    1 => {
                        ui.label(books.customers().get(inv.customer as usize - 1).map(|c| c.name.clone()).unwrap_or_default());
                    }
                    2 => {
                        ui.label(inv.issue_date.to_string());
                    }
                    3 => {
                        ui.label(RichText::new(inv.due_date.to_string()).color(if *st == InvoiceStatus::Overdue { RED } else { TEXT }));
                    }
                    4 => pill(ui, st.name()),
                    5 => amount(ui, inv.total()),
                    6 => amount_opt(ui, *bal),
                    _ => {
                        ui.label(RichText::new(&inv.memo).color(MUTED));
                    }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} invoice(s) · balance due {}", invs.len(), usd(total))).strong());
            });
        });
        if open.is_some() {
            self.f.inv_detail = open;
        }
    }

    fn invoice_form_window(&mut self, ctx: &egui::Context) {
        let Some(mut f) = self.f.invoice.take() else { return };
        let mut open = true;
        let mut save: Option<bool> = None;
        egui::Window::new("New invoice").open(&mut open).collapsible(false).default_width(820.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Customer");
                let name = f.customer.map(|c| self.cust_name(c)).unwrap_or("Choose customer…".into());
                egui::ComboBox::from_id_salt("invc").width(220.0).selected_text(name).show_ui(ui, |ui| {
                    for c in self.books.customers().iter().filter(|c| c.active) {
                        if ui.selectable_value(&mut f.customer, Some(c.id), &c.name).clicked() {
                            f.terms = c.terms_days.to_string();
                        }
                    }
                });
                App::date_edit(ui, "Issue date", &mut f.date);
                ui.label("Terms (days)");
                ui.add(egui::TextEdit::singleline(&mut f.terms).desired_width(40.0));
            });
            let mut remove = None;
            egui::Grid::new("invl").num_columns(6).spacing([8.0, 4.0]).show(ui, |ui| {
                for h in ["Description", "Qty", "Unit price", "Revenue account", "Taxable", ""] {
                    ui.label(RichText::new(h).color(MUTED).strong());
                }
                ui.end_row();
                for (i, l) in f.lines.iter_mut().enumerate() {
                    ui.add(egui::TextEdit::singleline(&mut l.desc).desired_width(220.0));
                    ui.add(egui::TextEdit::singleline(&mut l.qty).desired_width(40.0));
                    App::amount_edit(ui, &mut l.price, 90.0);
                    self.account_combo(ui, ("invla", i), &mut l.account, |a| a.atype == AccountType::Revenue);
                    ui.checkbox(&mut l.taxable, "");
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
            if let Some(i) = remove {
                if f.lines.len() > 1 {
                    f.lines.remove(i);
                }
            }
            if ui.small_button("Add line").clicked() {
                let acct = f.lines.last().and_then(|l| l.account);
                f.lines.push(InvLineForm { qty: "1".into(), account: acct, taxable: true, ..Default::default() });
            }
            ui.horizontal(|ui| {
                ui.label("Discount");
                App::amount_edit(ui, &mut f.discount, 90.0);
                ui.label("Sales tax rate");
                let name = f.tax_rate.and_then(|r| self.books.tax_rates().iter().find(|x| x.id == r)).map(|r| format!("{} ({})", r.name, crate::money::fmt_ppm_pct(r.rate_ppm))).unwrap_or("No tax".into());
                egui::ComboBox::from_id_salt("invtax").width(220.0).selected_text(name).show_ui(ui, |ui| {
                    ui.selectable_value(&mut f.tax_rate, None, "No tax");
                    for r in self.books.tax_rates().iter().filter(|r| r.effective_to.is_none()) {
                        ui.selectable_value(&mut f.tax_rate, Some(r.id), format!("{} ({})", r.name, crate::money::fmt_ppm_pct(r.rate_ppm)));
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label("Memo");
                ui.add(egui::TextEdit::singleline(&mut f.memo).desired_width(400.0));
            });
            let sub: Minor = f.lines.iter().map(|l| l.qty.trim().parse::<i64>().unwrap_or(0) * parse_amount(&l.price, 2).unwrap_or(0)).sum();
            muted(ui, format!("Subtotal {} · tax is calculated on taxable lines after discount when saved", usd(sub)));
            ui.horizontal(|ui| {
                if ui.button("Save draft").clicked() {
                    save = Some(false);
                }
                if primary_button(ui, "Save & finalize").clicked() {
                    save = Some(true);
                }
            });
        });
        let mut keep = open;
        if let Some(fin) = save {
            let lines: Option<Vec<InvoiceLine>> = f.lines.iter().map(|l| Some(InvoiceLine { description: l.desc.clone(), qty: l.qty.trim().parse().ok()?, unit_price: parse_amount(&l.price, 2).ok()?, account: l.account?, taxable: l.taxable })).collect();
            match (f.customer, Date::parse(&f.date), lines) {
                (Some(c), Some(d), Some(lines)) => {
                    let draft = InvoiceDraft { customer: c, issue_date: d, terms_days: f.terms.trim().parse().unwrap_or(30), lines, discount: parse_amount(&f.discount, 2).unwrap_or(0), tax_rate: f.tax_rate, memo: f.memo.clone() };
                    if let Some(id) = self.run(ctx, "Invoice draft saved.", |b, u| b.create_invoice(u, draft)) {
                        keep = false;
                        if fin {
                            if let Some(st) = self.run(ctx, "", |b, u| b.finalize_invoice(u, id)) {
                                self.toast(ctx, format!("Invoice finalized — {}", st.name()), true);
                            }
                        }
                        self.f.inv_detail = Some(id);
                    }
                }
                _ => self.toast(ctx, "Choose a customer, a valid date, and give every line a quantity, price and account.", false),
            }
        }
        if keep {
            self.f.invoice = Some(f);
        }
    }

    fn invoice_detail_window(&mut self, ctx: &egui::Context) {
        let Some(id) = self.f.inv_detail else { return };
        let Some(inv) = self.books.invoices().iter().find(|i| i.id == id).cloned() else { return };
        let st = self.books.invoice_status(&inv, self.today);
        let bal = self.books.invoice_balance(&inv);
        let mut open = true;
        let mut act = "";
        egui::Window::new(format!("Invoice {}", inv.number)).id(egui::Id::unique("inv_detail")).open(&mut open).collapsible(false).default_width(680.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                pill(ui, st.name());
                ui.label(RichText::new(self.cust_name(inv.customer)).strong());
                muted(ui, format!("Issued {} · due {}", inv.issue_date, inv.due_date));
            });
            egui::Grid::new("invd").striped(true).num_columns(4).spacing([16.0, 4.0]).show(ui, |ui| {
                for h in ["Description", "Qty", "Unit price", "Amount"] {
                    ui.label(RichText::new(h).color(MUTED).strong());
                }
                ui.end_row();
                for l in &inv.lines {
                    ui.label(&l.description);
                    ui.label(l.qty.to_string());
                    amount(ui, l.unit_price);
                    amount(ui, l.qty * l.unit_price);
                    ui.end_row();
                }
                for (k, v) in [("Subtotal", inv.subtotal()), ("Discount", -inv.discount), ("Sales tax", inv.tax), ("Total", inv.total()), ("Paid", -self.books.invoice_paid(id)), ("Credited", -self.books.invoice_credited(id)), ("Written off", -inv.written_off), ("Balance due", bal)] {
                    if v != 0 || k == "Total" || k == "Balance due" {
                        ui.label("");
                        ui.label("");
                        ui.label(RichText::new(k).strong());
                        amount(ui, v);
                        ui.end_row();
                    }
                }
            });
            if !inv.memo.is_empty() {
                muted(ui, inv.memo.clone());
            }
            muted(ui, format!("Created by {}{}", self.books.user_name(&inv.created_by), inv.approved_by.as_ref().map(|a| format!(" · approved by {}", self.books.user_name(a))).unwrap_or_default()));
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                let can = self.can(perm::INVOICES_MANAGE);
                match st {
                    InvoiceStatus::Draft => {
                        if primary(ui, can, "Finalize & send") {
                            act = "finalize";
                        }
                        if ui.button("Cancel draft").clicked() {
                            act = "cancel";
                        }
                    }
                    InvoiceStatus::PendingApproval => {
                        if primary(ui, self.can(perm::JOURNAL_APPROVE), "Approve") {
                            act = "approve";
                        }
                    }
                    InvoiceStatus::Sent | InvoiceStatus::PartiallyPaid | InvoiceStatus::Overdue => {
                        if primary(ui, can, "Record payment") {
                            act = "pay";
                        }
                        if ui.add_enabled(can, egui::Button::new("Credit note")).clicked() {
                            act = "credit";
                        }
                        if ui.add_enabled(self.can(perm::JOURNAL_APPROVE), egui::Button::new("Write off as bad debt…")).clicked() {
                            act = "writeoff";
                        }
                        if bal == inv.total() && ui.add_enabled(can, egui::Button::new("Cancel (reverses)…")).clicked() {
                            act = "cancel";
                        }
                    }
                    _ => {}
                }
                if inv.je.is_some() && ui.button("Journal entry").clicked() {
                    act = "je";
                }
                if ui.button("Save PDF").clicked() {
                    act = "pdf";
                }
            });
        });
        if !open {
            self.f.inv_detail = None;
        }
        match act {
            "finalize" => {
                if let Some(s) = self.run(ctx, "", |b, u| b.finalize_invoice(u, id)) {
                    self.toast(ctx, format!("Invoice {} — {}", inv.number, s.name()), true);
                }
            }
            "approve" => {
                self.run(ctx, "Invoice approved and posted.", |b, u| b.approve_invoice(u, id));
            }
            "pay" => {
                let mut alloc = HashMap::new();
                alloc.insert(id, fmt_amount(bal, 2).replace(',', ""));
                self.f.payment = Some(PayForm { customer: Some(inv.customer), date: self.today.to_string(), amount: fmt_amount(bal, 2).replace(',', ""), deposit: self.books.try_sys("undeposited"), reference: String::new(), alloc });
            }
            "credit" => self.f.credit = Some((id, String::new(), String::new())),
            "writeoff" => self.ask(&format!("Write off {}?", inv.number), &format!("Posts Dr Bad Debt Expense / Cr Accounts Receivable for the remaining {}.", usd(bal)), Some("Reason (required)"), true, Pending::WriteOff(id)),
            "cancel" => self.ask(&format!("Cancel {}?", inv.number), "A finalized invoice is cancelled by posting a reversal; the original stays in the ledger.", Some("Reason (required)"), true, Pending::CancelInvoice(id)),
            "je" => self.je_window = inv.je,
            "pdf" => {
                let bytes = crate::export::invoice_pdf(&self.books, &inv);
                if self.persist || self.remote.is_some() {
                    let user = self.user.clone();
                    let _ = self.books.record_export(&user, &format!("Invoice {}", inv.number), "pdf");
                }
                self.save_export_file(ctx, &format!("{}.pdf", inv.number), bytes, "application/pdf");
            }
            _ => {}
        }
    }

    fn payment_window(&mut self, ctx: &egui::Context) {
        let Some(mut f) = self.f.payment.take() else { return };
        let mut open = true;
        let mut save = false;
        let today = self.today;
        egui::Window::new("Receive customer payment").open(&mut open).collapsible(false).default_width(640.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Customer");
                let name = f.customer.map(|c| self.cust_name(c)).unwrap_or("Choose customer…".into());
                egui::ComboBox::from_id_salt("payc").width(220.0).selected_text(name).show_ui(ui, |ui| {
                    for c in self.books.customers() {
                        ui.selectable_value(&mut f.customer, Some(c.id), &c.name);
                    }
                });
                App::date_edit(ui, "Date", &mut f.date);
            });
            ui.horizontal(|ui| {
                ui.label("Amount received");
                App::amount_edit(ui, &mut f.amount, 100.0);
                ui.label("Deposit to");
                self.cash_combo(ui, "payd", &mut f.deposit);
            });
            ui.horizontal(|ui| {
                ui.label("Reference");
                ui.add(egui::TextEdit::singleline(&mut f.reference).desired_width(200.0));
            });
            if let Some(c) = f.customer {
                section_title(ui, "Apply to open invoices");
                for inv in self.books.invoices().iter().filter(|i| i.customer == c && matches!(self.books.invoice_status(i, today), InvoiceStatus::Sent | InvoiceStatus::PartiallyPaid | InvoiceStatus::Overdue)) {
                    ui.horizontal(|ui| {
                        ui.add_sized([110.0, 18.0], egui::Label::new(&inv.number));
                        ui.add_sized([150.0, 18.0], egui::Label::new(format!("due {}", inv.due_date)));
                        ui.add_sized([140.0, 18.0], egui::Label::new(format!("open {}", usd(self.books.invoice_balance(inv)))));
                        let s = f.alloc.entry(inv.id).or_default();
                        App::amount_edit(ui, s, 100.0);
                    });
                }
                let applied: Minor = f.alloc.values().filter_map(|v| parse_amount(v, 2).ok()).sum();
                let amt = parse_amount(&f.amount, 2).unwrap_or(0);
                muted(ui, format!("Applied {} of {}{}", usd(applied), usd(amt), if amt > applied { format!(" — {} stays as an unapplied customer credit", usd(amt - applied)) } else { String::new() }));
            }
            if primary_button(ui, "Record payment").clicked() {
                save = true;
            }
        });
        let mut keep = open;
        if save {
            let alloc: Vec<(Id, Minor)> = f.alloc.iter().filter_map(|(k, v)| Some((*k, parse_amount(v, 2).ok()?))).filter(|x| x.1 > 0).collect();
            match (f.customer, Date::parse(&f.date), parse_amount(&f.amount, 2), f.deposit) {
                (Some(c), Some(d), Ok(a), Some(dep)) => {
                    let r = f.reference.clone();
                    if self.run(ctx, "Payment recorded.", |b, u| b.record_customer_payment(u, c, d, a, dep, &r, alloc)).is_some() {
                        keep = false;
                    }
                }
                _ => self.toast(ctx, "Fill in customer, date, amount and deposit account.", false),
            }
        }
        if keep {
            self.f.payment = Some(f);
        }
    }

    pub(super) fn page_customers(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Customers", "Balances come from posted invoices, payments and credits.");
        if primary(ui, self.can(perm::INVOICES_MANAGE), "New customer") {
            self.f.customer = Some((String::new(), String::new(), "30".into(), false));
        }
        let cs: Vec<Customer> = self.books.customers().to_vec();
        let mut act = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, "custs", &[("Customer", 230.0, false), ("Email", 230.0, false), ("Terms", 70.0, false), ("Tax", 90.0, false), ("Open invoices", 100.0, true), ("Balance", 120.0, true), ("", 0.0, false)], cs.len(), 560.0, |i, c, ui| {
                let cu = &cs[i];
                match c {
                    0 => {
                        ui.label(RichText::new(&cu.name).strong());
                    }
                    1 => {
                        ui.label(&cu.email);
                    }
                    2 => {
                        ui.label(format!("Net {}", cu.terms_days));
                    }
                    3 => {
                        ui.label(if cu.tax_exempt { "Exempt" } else { "Taxable" });
                    }
                    4 => {
                        let n = books.invoices().iter().filter(|x| x.customer == cu.id && books.invoice_balance(x) > 0 && x.je.is_some()).count();
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(n.to_string()));
                    }
                    5 => amount(ui, books.customer_balance(cu.id)),
                    _ => {
                        if ui.small_button("Invoice").clicked() {
                            act = Some((0, cu.id));
                        }
                        if ui.small_button("Statement").clicked() {
                            act = Some((1, cu.id));
                        }
                    }
                }
            });
        });
        match act {
            Some((0, c)) => self.new_invoice_form(Some(c)),
            Some((_, c)) => {
                self.rep.customer = c;
                self.go(Page::Report(Rep::CustomerStatement));
            }
            None => {}
        }
    }

    pub(super) fn page_cust_payments(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Customer Payments", "Payments are applied to invoices; anything not applied stays as a customer credit.");
        if primary(ui, self.can(perm::INVOICES_MANAGE), "Receive payment") {
            self.f.payment = Some(PayForm { date: self.today.to_string(), deposit: self.books.try_sys("undeposited"), ..Default::default() });
        }
        let ps: Vec<CustomerPayment> = self.books.customer_payments().iter().rev().cloned().collect();
        let mut open = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, "cpays", &[("Date", 90.0, false), ("Customer", 200.0, false), ("Reference", 170.0, false), ("Applied to", 220.0, false), ("Deposited to", 200.0, false), ("Amount", 110.0, true), ("", 0.0, false)], ps.len(), 560.0, |i, c, ui| {
                let p = &ps[i];
                match c {
                    0 => {
                        ui.label(p.date.to_string());
                    }
                    1 => {
                        ui.label(books.customers().get(p.customer as usize - 1).map(|c| c.name.clone()).unwrap_or_default());
                    }
                    2 => {
                        ui.label(&p.reference);
                    }
                    3 => {
                        ui.label(p.allocations.iter().map(|(inv, a)| format!("{} {}", books.invoices().iter().find(|x| x.id == *inv).map(|x| x.number.clone()).unwrap_or_default(), usd(*a))).collect::<Vec<_>>().join(", "));
                    }
                    4 => {
                        ui.label(format!("{}{}", books.account(p.deposit_account).map(|a| a.name.clone()).unwrap_or_default(), if p.deposited_je.is_some() { " → deposited" } else { "" }));
                    }
                    5 => amount(ui, p.amount),
                    _ => {
                        if ui.small_button("Entry").clicked() {
                            open = Some(p.je);
                        }
                    }
                }
            });
        });
        if open.is_some() {
            self.je_window = open;
        }
    }

    pub(super) fn page_credit_notes(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Credit Notes", "Credit notes reduce revenue and the customer's balance; they're issued from an invoice.");
        let cs: Vec<CreditNote> = self.books.credit_notes().iter().rev().cloned().collect();
        let mut open = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, "cns", &[("Number", 100.0, false), ("Date", 90.0, false), ("Customer", 200.0, false), ("Invoice", 100.0, false), ("Reason", 300.0, false), ("Amount", 110.0, true), ("", 0.0, false)], cs.len(), 560.0, |i, c, ui| {
                let n = &cs[i];
                match c {
                    0 => {
                        ui.label(&n.number);
                    }
                    1 => {
                        ui.label(n.date.to_string());
                    }
                    2 => {
                        ui.label(books.customers().get(n.customer as usize - 1).map(|c| c.name.clone()).unwrap_or_default());
                    }
                    3 => {
                        ui.label(n.invoice.and_then(|i| books.invoices().iter().find(|x| x.id == i)).map(|x| x.number.clone()).unwrap_or_default());
                    }
                    4 => {
                        ui.label(&n.reason);
                    }
                    5 => amount(ui, n.amount),
                    _ => {
                        if ui.small_button("Entry").clicked() {
                            open = Some(n.je);
                        }
                    }
                }
            });
            if cs.is_empty() {
                muted(ui, "No credit notes yet. Open an invoice and choose “Credit note”.");
            }
        });
        if open.is_some() {
            self.je_window = open;
        }
    }

    pub(super) fn page_collections(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Collections", "Overdue invoices, oldest first. Write-offs need an approver.");
        let today = self.today;
        let mut rows: Vec<(Invoice, Minor, i64)> = self.books.invoices().iter().filter(|i| self.books.invoice_status(i, today) == InvoiceStatus::Overdue).map(|i| (i.clone(), self.books.invoice_balance(i), today.days() - i.due_date.days())).collect();
        rows.sort_by_key(|r| -r.2);
        let r = self.books.report_ar_aging(today);
        let mut open = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, "coll", &[("Invoice", 100.0, false), ("Customer", 220.0, false), ("Email", 220.0, false), ("Due", 90.0, false), ("Days overdue", 100.0, true), ("Balance", 0.0, true)], rows.len(), 360.0, |i, c, ui| {
                let (inv, bal, days) = &rows[i];
                let cu = books.customers().get(inv.customer as usize - 1);
                match c {
                    0 => {
                        if ui.link(&inv.number).clicked() {
                            open = Some(inv.id);
                        }
                    }
                    1 => {
                        ui.label(cu.map(|c| c.name.clone()).unwrap_or_default());
                    }
                    2 => {
                        ui.label(cu.map(|c| c.email.clone()).unwrap_or_default());
                    }
                    3 => {
                        ui.label(inv.due_date.to_string());
                    }
                    4 => {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(days.to_string()).color(if *days > 60 { RED } else { AMBER })));
                    }
                    _ => amount(ui, *bal),
                }
            });
            if rows.is_empty() {
                muted(ui, "Nothing overdue.");
            }
        });
        if open.is_some() {
            self.f.inv_detail = open;
        }
        ui.add_space(8.0);
        card(ui, |ui| {
            section_title(ui, "Receivables aging");
            report_table(ui, &r, "coll_aging", 300.0);
        });
    }

    // ═══════════════ Payables ═══════════════

    pub(super) fn page_vendors(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Vendors", "Tax ids are stored masked. 1099 vendors are tracked toward the reporting threshold.");
        if primary(ui, self.can(perm::BILLS_MANAGE), "New vendor") {
            self.f.vendor = Some(VendorForm { terms: "30".into(), account: self.books.try_sys("other_opex"), ..Default::default() });
        }
        let vs: Vec<Vendor> = self.books.vendors().to_vec();
        let today = self.today;
        let mut act = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, "vends", &[("Vendor", 210.0, false), ("Email", 210.0, false), ("Tax id", 90.0, false), ("1099", 50.0, false), ("Terms", 70.0, false), ("Default account", 200.0, false), ("Paid this year", 110.0, true), ("Owed", 110.0, true), ("", 0.0, false)], vs.len(), 560.0, |i, c, ui| {
                let v = &vs[i];
                match c {
                    0 => {
                        ui.label(RichText::new(&v.name).strong());
                    }
                    1 => {
                        ui.label(&v.email);
                    }
                    2 => {
                        ui.label(&v.tax_id_masked);
                    }
                    3 => {
                        ui.label(if v.is_1099 { "Yes" } else { "" });
                    }
                    4 => {
                        ui.label(format!("Net {}", v.terms_days));
                    }
                    5 => {
                        ui.label(books.account_label(v.default_account));
                    }
                    6 => amount(ui, books.vendor_paid_in_year(v.id, today.y)),
                    7 => amount(ui, books.bills().iter().filter(|b| b.vendor == v.id && b.je.is_some() && b.status != BillStatus::Cancelled).map(|b| books.bill_balance(b)).sum()),
                    _ => {
                        if ui.small_button("Bill").clicked() {
                            act = Some((0, v.id));
                        }
                        if ui.small_button("Statement").clicked() {
                            act = Some((1, v.id));
                        }
                    }
                }
            });
        });
        match act {
            Some((0, v)) => self.new_bill_form(Some(v)),
            Some((_, v)) => {
                self.rep.vendor = v;
                self.go(Page::Report(Rep::VendorStatement));
            }
            None => {}
        }
    }

    fn new_bill_form(&mut self, vendor: Option<Id>) {
        let (terms, acct) = vendor.and_then(|v| self.books.vendors().get(v as usize - 1)).map(|v| (v.terms_days.to_string(), Some(v.default_account))).unwrap_or(("30".into(), None));
        self.f.bill = Some(BillForm { vendor, date: self.today.to_string(), terms, lines: vec![(String::new(), acct, String::new())], ..Default::default() });
    }

    pub(super) fn page_bills(&mut self, ui: &mut Ui, f: BillF) {
        let title = match f { BillF::All => "Bills", BillF::Outstanding => "Outstanding Bills", BillF::Overdue => "Overdue Bills", BillF::Recurring => "Recurring Bills & Expenses" };
        self.page_header(ui, title, "Approving a bill posts Dr Expense / Cr Accounts Payable. Paying it posts Dr Accounts Payable / Cr Bank.");
        ui.horizontal(|ui| {
            for (l, ff) in [("All", BillF::All), ("Outstanding", BillF::Outstanding), ("Overdue", BillF::Overdue), ("Recurring", BillF::Recurring)] {
                if ui.selectable_label(f == ff, l).clicked() {
                    self.page = Page::Bills(ff);
                }
            }
            ui.separator();
            if primary(ui, self.can(perm::BILLS_MANAGE), "New bill") {
                self.new_bill_form(None);
            }
        });
        let today = self.today;
        let bills: Vec<(Bill, BillStatus, Minor)> = self
            .books
            .bills()
            .iter()
            .rev()
            .map(|b| (b.clone(), self.books.bill_status(b, today), self.books.bill_balance(b)))
            .filter(|(b, s, _)| match f {
                BillF::All => true,
                BillF::Outstanding => matches!(s, BillStatus::Approved | BillStatus::PartiallyPaid | BillStatus::Overdue),
                BillF::Overdue => *s == BillStatus::Overdue,
                BillF::Recurring => b.recurring_monthly,
            })
            .collect();
        let total: Minor = bills.iter().filter(|b| b.0.je.is_some()).map(|b| b.2).sum();
        let mut open = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, ("bills", format!("{f:?}")), &[("Bill", 90.0, false), ("Vendor", 200.0, false), ("Vendor ref", 120.0, false), ("Date", 90.0, false), ("Due", 90.0, false), ("Status", 130.0, false), ("Total", 110.0, true), ("Balance", 110.0, true), ("Scheduled", 0.0, false)], bills.len(), 560.0, |i, c, ui| {
                let (b, st, bal) = &bills[i];
                match c {
                    0 => {
                        if ui.link(&b.number).clicked() {
                            open = Some(b.id);
                        }
                    }
                    1 => {
                        ui.label(books.vendors().get(b.vendor as usize - 1).map(|v| v.name.clone()).unwrap_or_default());
                    }
                    2 => {
                        ui.label(&b.vendor_ref);
                    }
                    3 => {
                        ui.label(b.bill_date.to_string());
                    }
                    4 => {
                        ui.label(RichText::new(b.due_date.to_string()).color(if *st == BillStatus::Overdue { RED } else { TEXT }));
                    }
                    5 => pill(ui, st.name()),
                    6 => amount(ui, b.total()),
                    7 => amount_opt(ui, if b.je.is_some() { *bal } else { 0 }),
                    _ => {
                        ui.label(b.scheduled_payment.map(|d| d.to_string()).unwrap_or_default());
                    }
                }
            });
            ui.separator();
            ui.label(RichText::new(format!("{} bill(s) · owed {}", bills.len(), usd(total))).strong());
        });
        if open.is_some() {
            self.f.bill_detail = open;
        }
    }

    fn bill_form_window(&mut self, ctx: &egui::Context) {
        let Some(mut f) = self.f.bill.take() else { return };
        let mut open = true;
        let mut save: Option<bool> = None;
        egui::Window::new("New bill").open(&mut open).collapsible(false).default_width(720.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Vendor");
                let name = f.vendor.map(|v| self.vend_name(v)).unwrap_or("Choose vendor…".into());
                egui::ComboBox::from_id_salt("billv").width(220.0).selected_text(name).show_ui(ui, |ui| {
                    for v in self.books.vendors().iter().filter(|v| v.active) {
                        if ui.selectable_value(&mut f.vendor, Some(v.id), &v.name).clicked() {
                            f.terms = v.terms_days.to_string();
                            for l in &mut f.lines {
                                if l.1.is_none() {
                                    l.1 = Some(v.default_account);
                                }
                            }
                        }
                    }
                });
                ui.label("Vendor invoice #");
                ui.add(egui::TextEdit::singleline(&mut f.vendor_ref).desired_width(120.0));
            });
            ui.horizontal(|ui| {
                App::date_edit(ui, "Bill date", &mut f.date);
                ui.label("Terms (days)");
                ui.add(egui::TextEdit::singleline(&mut f.terms).desired_width(40.0));
                ui.checkbox(&mut f.recurring, "Recurs monthly");
            });
            let mut remove = None;
            for (i, l) in f.lines.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut l.0).hint_text("Description").desired_width(220.0));
                    self.account_combo(ui, ("billa", i), &mut l.1, |a| matches!(a.atype, AccountType::Expense | AccountType::Asset));
                    App::amount_edit(ui, &mut l.2, 100.0);
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                if f.lines.len() > 1 {
                    f.lines.remove(i);
                }
            }
            if ui.small_button("Add line").clicked() {
                let a = f.lines.last().and_then(|l| l.1);
                f.lines.push((String::new(), a, String::new()));
            }
            let total: Minor = f.lines.iter().filter_map(|l| parse_amount(&l.2, 2).ok()).sum();
            ui.label(RichText::new(format!("Total {}", usd(total))).strong());
            ui.horizontal(|ui| {
                if ui.button("Save draft").clicked() {
                    save = Some(false);
                }
                if primary_button(ui, "Save & submit for approval").clicked() {
                    save = Some(true);
                }
            });
        });
        let mut keep = open;
        if let Some(submit) = save {
            let lines: Option<Vec<BillLine>> = f.lines.iter().map(|l| Some(BillLine { description: l.0.clone(), account: l.1?, amount: parse_amount(&l.2, 2).ok()? })).collect();
            match (f.vendor, Date::parse(&f.date), lines) {
                (Some(v), Some(d), Some(lines)) => {
                    let draft = BillDraft { vendor: v, vendor_ref: f.vendor_ref.clone(), bill_date: d, terms_days: f.terms.trim().parse().ok(), lines, recurring_monthly: f.recurring };
                    if let Some(id) = self.run(ctx, "Bill saved.", |b, u| b.create_bill(u, draft)) {
                        keep = false;
                        if submit {
                            self.run(ctx, "Bill submitted for approval.", |b, u| b.submit_bill(u, id));
                        }
                        self.f.bill_detail = Some(id);
                    }
                }
                _ => self.toast(ctx, "Choose a vendor, a valid date, and give every line an account and amount.", false),
            }
        }
        if keep {
            self.f.bill = Some(f);
        }
    }

    fn bill_detail_window(&mut self, ctx: &egui::Context) {
        let Some(id) = self.f.bill_detail else { return };
        let Some(bill) = self.books.bills().iter().find(|b| b.id == id).cloned() else { return };
        let st = self.books.bill_status(&bill, self.today);
        let bal = self.books.bill_balance(&bill);
        let mut open = true;
        let mut act = "";
        egui::Window::new(format!("Bill {}", bill.number)).id(egui::Id::unique("bill_detail")).open(&mut open).collapsible(false).default_width(620.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                pill(ui, st.name());
                ui.label(RichText::new(self.vend_name(bill.vendor)).strong());
                muted(ui, format!("Vendor ref {} · dated {} · due {}", bill.vendor_ref, bill.bill_date, bill.due_date));
            });
            egui::Grid::new("billd").striped(true).num_columns(3).spacing([16.0, 4.0]).show(ui, |ui| {
                for l in &bill.lines {
                    ui.label(&l.description);
                    ui.label(self.books.account_label(l.account));
                    amount(ui, l.amount);
                    ui.end_row();
                }
                ui.label("");
                ui.label(RichText::new("Total").strong());
                amount(ui, bill.total());
                ui.end_row();
                if bill.je.is_some() {
                    ui.label("");
                    ui.label(RichText::new("Balance owed").strong());
                    amount(ui, bal);
                    ui.end_row();
                }
            });
            muted(ui, format!("Entered by {}{}", self.books.user_name(&bill.created_by), bill.approved_by.as_ref().map(|a| format!(" · approved by {}", self.books.user_name(a))).unwrap_or_default()));
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                let can = self.can(perm::BILLS_MANAGE);
                match st {
                    BillStatus::Draft => {
                        if primary(ui, can, "Submit for approval") {
                            act = "submit";
                        }
                        if ui.button("Cancel").clicked() {
                            act = "cancel";
                        }
                    }
                    BillStatus::PendingApproval => {
                        if primary(ui, self.can(perm::BILLS_APPROVE), "Approve & post") {
                            act = "approve";
                        }
                        if ui.button("Cancel").clicked() {
                            act = "cancel";
                        }
                    }
                    BillStatus::Approved | BillStatus::PartiallyPaid | BillStatus::Overdue => {
                        if primary(ui, can, "Pay") {
                            act = "pay";
                        }
                        if ui.add_enabled(can, egui::Button::new("Schedule payment on due date")).clicked() {
                            act = "schedule";
                        }
                        if ui.add_enabled(can, egui::Button::new("Vendor credit")).clicked() {
                            act = "credit";
                        }
                        if bal == bill.total() && ui.add_enabled(can, egui::Button::new("Cancel (reverses)…")).clicked() {
                            act = "cancel";
                        }
                    }
                    _ => {}
                }
                if bill.je.is_some() && ui.button("Journal entry").clicked() {
                    act = "je";
                }
            });
        });
        if !open {
            self.f.bill_detail = None;
        }
        match act {
            "submit" => {
                self.run(ctx, "Submitted for approval.", |b, u| b.submit_bill(u, id));
            }
            "approve" => {
                self.run(ctx, "Approved and posted to Accounts Payable.", |b, u| b.approve_bill(u, id));
            }
            "pay" => self.f.bill_pay = Some((id, self.today.to_string(), fmt_amount(bal, 2).replace(',', ""), self.books.try_sys("cash_checking"))),
            "schedule" => {
                let d = bill.due_date;
                self.run(ctx, "Payment scheduled (it still needs to be paid on the day).", |b, u| b.schedule_bill_payment(u, id, Some(d)));
            }
            "credit" => self.f.vcredit = Some((id, String::new(), String::new())),
            "cancel" => self.ask(&format!("Cancel {}?", bill.number), "Unposted bills are simply cancelled; posted bills are reversed.", Some("Reason (required)"), true, Pending::CancelBill(id)),
            "je" => self.je_window = bill.je,
            _ => {}
        }
    }

    pub(super) fn page_vendor_payments(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Vendor Payments", "Each payment reduces Accounts Payable and the paying account.");
        let ps: Vec<VendorPayment> = self.books.vendor_payments().iter().rev().cloned().collect();
        let mut open = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, "vpays", &[("Date", 90.0, false), ("Vendor", 220.0, false), ("Bill", 100.0, false), ("Paid from", 240.0, false), ("Amount", 110.0, true), ("", 0.0, false)], ps.len(), 560.0, |i, c, ui| {
                let p = &ps[i];
                match c {
                    0 => {
                        ui.label(p.date.to_string());
                    }
                    1 => {
                        ui.label(books.vendors().get(p.vendor as usize - 1).map(|v| v.name.clone()).unwrap_or_default());
                    }
                    2 => {
                        ui.label(books.bills().iter().find(|b| b.id == p.bill).map(|b| b.number.clone()).unwrap_or_default());
                    }
                    3 => {
                        ui.label(books.account_label(p.from_account));
                    }
                    4 => amount(ui, p.amount),
                    _ => {
                        if ui.small_button("Entry").clicked() {
                            open = Some(p.je);
                        }
                    }
                }
            });
        });
        if open.is_some() {
            self.je_window = open;
        }
    }

    pub(super) fn page_vendor_credits(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Vendor Credits", "Credits from vendors reduce what you owe them. Issue one from an open bill.");
        let cs: Vec<VendorCredit> = self.books.vendor_credits().iter().rev().cloned().collect();
        let mut open = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, "vcr", &[("Date", 90.0, false), ("Vendor", 220.0, false), ("Bill", 100.0, false), ("Reason", 300.0, false), ("Amount", 110.0, true), ("", 0.0, false)], cs.len(), 560.0, |i, c, ui| {
                let v = &cs[i];
                match c {
                    0 => {
                        ui.label(v.date.to_string());
                    }
                    1 => {
                        ui.label(books.vendors().get(v.vendor as usize - 1).map(|x| x.name.clone()).unwrap_or_default());
                    }
                    2 => {
                        ui.label(v.bill.and_then(|b| books.bills().iter().find(|x| x.id == b)).map(|b| b.number.clone()).unwrap_or_default());
                    }
                    3 => {
                        ui.label(&v.reason);
                    }
                    4 => amount(ui, v.amount),
                    _ => {
                        if ui.small_button("Entry").clicked() {
                            open = Some(v.je);
                        }
                    }
                }
            });
            if cs.is_empty() {
                muted(ui, "No vendor credits yet.");
            }
        });
        if open.is_some() {
            self.je_window = open;
        }
    }

    pub(super) fn page_schedule(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Payment Schedule", "Approved bills by due date. Scheduling records the plan; paying is always a separate, deliberate step.");
        let today = self.today;
        let mut bills: Vec<(Bill, Minor)> = self.books.bills().iter().filter(|b| matches!(self.books.bill_status(b, today), BillStatus::Approved | BillStatus::PartiallyPaid | BillStatus::Overdue)).map(|b| (b.clone(), self.books.bill_balance(b))).collect();
        bills.sort_by_key(|b| b.0.scheduled_payment.unwrap_or(b.0.due_date));
        let cash = self.books.try_sys("cash_checking").map(|c| self.books.book_balance(c, today)).unwrap_or(0);
        let mut running = cash;
        let mut open = None;
        let books = &self.books;
        let runs: Vec<Minor> = bills
            .iter()
            .map(|b| {
                running -= b.1;
                running
            })
            .collect();
        ui.horizontal(|ui| {
            stat_card(ui, 220.0, "Operating checking today", cash, "book balance", TEAL);
            stat_card(ui, 220.0, "Scheduled & due bills", bills.iter().map(|b| b.1).sum(), &format!("{} bills", bills.len()), AMBER);
        });
        card(ui, |ui| {
            list_table(ui, "sched", &[("Pay on", 100.0, false), ("Bill", 90.0, false), ("Vendor", 220.0, false), ("Due", 90.0, false), ("Amount", 110.0, true), ("Checking after", 0.0, true)], bills.len(), 520.0, |i, c, ui| {
                let (b, bal) = &bills[i];
                match c {
                    0 => {
                        ui.label(b.scheduled_payment.map(|d| d.to_string()).unwrap_or_else(|| "not scheduled".into()));
                    }
                    1 => {
                        if ui.link(&b.number).clicked() {
                            open = Some(b.id);
                        }
                    }
                    2 => {
                        ui.label(books.vendors().get(b.vendor as usize - 1).map(|v| v.name.clone()).unwrap_or_default());
                    }
                    3 => {
                        ui.label(RichText::new(b.due_date.to_string()).color(if b.due_date < today { RED } else { TEXT }));
                    }
                    4 => amount(ui, *bal),
                    _ => amount(ui, runs[i]),
                }
            });
        });
        if open.is_some() {
            self.f.bill_detail = open;
        }
    }

    // ═══════════════ Expenses ═══════════════

    pub(super) fn page_expenses(&mut self, ui: &mut Ui, f: ExpF) {
        let title = match f { ExpF::All => "Expenses", ExpF::Claims => "Expense Claims & Reimbursements", ExpF::Travel => "Mileage & Travel" };
        self.page_header(ui, title, &format!("Expenses under {} paid with a company account post right away; larger ones and personal-card claims need approval.", usd(self.books.settings().expense_approval_threshold)));
        ui.horizontal(|ui| {
            for (l, ff) in [("All", ExpF::All), ("Claims", ExpF::Claims), ("Mileage & travel", ExpF::Travel)] {
                if ui.selectable_label(f == ff, l).clicked() {
                    self.page = Page::Expenses(ff);
                }
            }
            ui.separator();
            if primary(ui, !self.books.user(&self.user).is_some_and(|u| u.role == Role::Auditor), "New expense") {
                self.f.expense = Some(ExpForm { date: self.today.to_string(), paid_from: self.books.try_sys("cc_payable"), ..Default::default() });
            }
            if ui.button("Log mileage").clicked() {
                self.f.expense = Some(ExpForm { date: self.today.to_string(), category: self.books.try_sys("travel"), miles: "10".into(), vendor: "Mileage".into(), ..Default::default() });
            }
        });
        let travel = self.books.try_sys("travel");
        let xs: Vec<Expense> = self.books.expenses().iter().rev().filter(|e| match f { ExpF::All => true, ExpF::Claims => e.paid_from.is_none(), ExpF::Travel => Some(e.category) == travel || e.mileage_miles.is_some() }).cloned().collect();
        let mut act: Option<(u8, Id)> = None;
        let can_approve = self.can(perm::EXPENSES_APPROVE);
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, ("exp", format!("{f:?}")), &[("Date", 90.0, false), ("Vendor", 170.0, false), ("Category", 200.0, false), ("Paid with", 170.0, false), ("By", 120.0, false), ("Status", 140.0, false), ("Amount", 100.0, true), ("", 0.0, false)], xs.len(), 560.0, |i, c, ui| {
                let e = &xs[i];
                match c {
                    0 => {
                        ui.label(e.date.to_string());
                    }
                    1 => {
                        ui.label(&e.vendor_name).on_hover_text(&e.description);
                        if e.duplicate_of.is_some() {
                            pill(ui, "Possible duplicate");
                        }
                    }
                    2 => {
                        ui.label(books.account(e.category).map(|a| a.name.clone()).unwrap_or_default());
                        if let Some(m) = e.mileage_miles {
                            muted(ui, format!("{m} mi"));
                        }
                    }
                    3 => {
                        ui.label(e.paid_from.map(|p| books.account(p).map(|a| a.name.clone()).unwrap_or_default()).unwrap_or_else(|| "Personal (reimburse)".into()));
                    }
                    4 => {
                        ui.label(books.user_name(&e.created_by));
                    }
                    5 => {
                        pill(ui, e.status.name());
                        if !e.rejection_reason.is_empty() {
                            ui.label(RichText::new("ⓘ").color(RED)).on_hover_text(&e.rejection_reason);
                        }
                    }
                    6 => amount(ui, e.amount + e.tax),
                    _ => match e.status {
                        ExpenseStatus::PendingApproval if can_approve => {
                            if ui.small_button("Approve").clicked() {
                                act = Some((0, e.id));
                            }
                            if ui.small_button("Reject").clicked() {
                                act = Some((1, e.id));
                            }
                        }
                        ExpenseStatus::Approved if e.paid_from.is_none() && e.reimbursement_je.is_none() => {
                            if ui.small_button("Reimburse").clicked() {
                                act = Some((2, e.id));
                            }
                        }
                        _ => {
                            if let Some(j) = e.je {
                                if ui.small_button("Entry").clicked() {
                                    act = Some((3, j));
                                }
                            }
                        }
                    },
                }
            });
        });
        let today = self.today;
        match act {
            Some((0, id)) => {
                self.run(ui.ctx(), "Expense approved and posted.", |b, u| b.approve_expense(u, id));
            }
            Some((1, id)) => self.ask("Reject this expense?", "The submitter sees your reason.", Some("Reason (required)"), true, Pending::RejectExpense(id)),
            Some((2, id)) => {
                let from = self.books.sys("cash_checking");
                self.run(ui.ctx(), "Reimbursement paid from Operating Checking.", |b, u| b.reimburse_expense(u, id, today, from));
            }
            Some((3, j)) => self.je_window = Some(j),
            _ => {}
        }
    }

    fn expense_window(&mut self, ctx: &egui::Context) {
        let Some(mut f) = self.f.expense.take() else { return };
        let mut open = true;
        let mut save = false;
        let rate = self.books.settings().mileage_rate_ppm_cents;
        egui::Window::new(if f.miles.is_empty() { "New expense" } else { "Log mileage" }).open(&mut open).collapsible(false).default_width(560.0).show(ctx, |ui| {
            egui::Grid::new("expf").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Date");
                ui.add(egui::TextEdit::singleline(&mut f.date).desired_width(100.0));
                ui.end_row();
                ui.label("Vendor / merchant");
                ui.text_edit_singleline(&mut f.vendor);
                ui.end_row();
                ui.label("Category");
                self.account_combo(ui, "expcat", &mut f.category, |a| a.atype == AccountType::Expense);
                ui.end_row();
                if !f.miles.is_empty() {
                    ui.label("Miles driven");
                    ui.add(egui::TextEdit::singleline(&mut f.miles).desired_width(80.0));
                    ui.end_row();
                    let miles: i64 = f.miles.trim().parse().unwrap_or(0);
                    let amt = crate::money::mul_div(miles, rate, 1_000_000);
                    f.amount = fmt_amount(amt, 2).replace(',', "");
                    ui.label("Reimbursement");
                    ui.label(format!("{} at {} per mile", usd(amt), usd(crate::money::mul_div(1, rate, 1_000_000).max(0))));
                    ui.end_row();
                } else {
                    ui.label("Amount (before tax)");
                    App::amount_edit(ui, &mut f.amount, 100.0);
                    ui.end_row();
                    ui.label("Sales tax paid");
                    App::amount_edit(ui, &mut f.tax, 100.0);
                    ui.end_row();
                    ui.label("Paid with");
                    let fins: Vec<Id> = self.books.fin_accounts().iter().map(|x| x.gl_account).collect();
                    let text = f.paid_from.map(|p| self.books.account_label(p)).unwrap_or("Personal funds (reimburse me)".into());
                    egui::ComboBox::from_id_salt("exppf").width(260.0).selected_text(text).show_ui(ui, |ui| {
                        ui.selectable_value(&mut f.paid_from, None, "Personal funds (reimburse me)");
                        for a in self.books.accounts().iter().filter(|a| fins.contains(&a.id)) {
                            ui.selectable_value(&mut f.paid_from, Some(a.id), format!("{} {}", a.number, a.name));
                        }
                    });
                    ui.end_row();
                }
                ui.label("Department");
                ui.text_edit_singleline(&mut f.department);
                ui.end_row();
                ui.label("Project");
                ui.text_edit_singleline(&mut f.project);
                ui.end_row();
                ui.label("Description");
                ui.text_edit_singleline(&mut f.description);
                ui.end_row();
                ui.label("Receipt");
                let docs: Vec<(Id, String)> = self.books.documents().iter().filter(|d| d.category == "Receipt").map(|d| (d.id, d.file_name.clone())).collect();
                egui::ComboBox::from_id_salt("exprc").width(260.0).selected_text(f.receipt.and_then(|r| docs.iter().find(|d| d.0 == r)).map(|d| d.1.clone()).unwrap_or("None".into())).show_ui(ui, |ui| {
                    ui.selectable_value(&mut f.receipt, None, "None");
                    for (id, n) in &docs {
                        ui.selectable_value(&mut f.receipt, Some(*id), n);
                    }
                });
                ui.end_row();
            });
            if let Some(d) = f.duplicate_warning {
                ui.label(RichText::new(format!("This looks like expense #{d} (same vendor, amount and date). Submit again to confirm it's not a duplicate.")).color(AMBER));
            }
            if primary_button(ui, "Submit expense").clicked() {
                save = true;
            }
        });
        let mut keep = open;
        if save {
            match (Date::parse(&f.date), f.category, parse_amount(&f.amount, 2)) {
                (Some(d), Some(cat), Ok(a)) => {
                    let draft = ExpenseDraft {
                        date: d,
                        vendor_name: f.vendor.clone(),
                        category: cat,
                        amount: a,
                        tax: parse_amount(&f.tax, 2).unwrap_or(0),
                        paid_from: if f.miles.is_empty() { f.paid_from } else { None },
                        employee: None,
                        department: f.department.clone(),
                        project: f.project.clone(),
                        description: f.description.clone(),
                        receipt: f.receipt,
                        mileage_miles: f.miles.trim().parse().ok(),
                    };
                    let dup = self.books.find_duplicate_expense(&draft);
                    if dup.is_some() && f.duplicate_warning.is_none() {
                        f.duplicate_warning = dup;
                    } else {
                        let confirm = f.duplicate_warning.is_some();
                        if let Some(id) = self.run(ctx, "", |b, u| b.submit_expense(u, draft, confirm)) {
                            let st = self.books.expenses().iter().find(|e| e.id == id).map(|e| e.status.name()).unwrap_or("");
                            self.toast(ctx, format!("Expense saved — {st}."), true);
                            keep = false;
                        }
                    }
                }
                _ => self.toast(ctx, "Enter a date, category and amount.", false),
            }
        }
        if keep {
            self.f.expense = Some(f);
        }
    }

    pub(super) fn page_categories(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Expense Categories", "Categories are expense accounts in the chart of accounts. Totals are fiscal year to date.");
        let (a, b) = (self.books.fiscal_year_start(self.today), self.today);
        let s = self.books.sums(Some(a), Some(b), false, false);
        let accts: Vec<Account> = self.books.accounts().iter().filter(|x| x.atype == AccountType::Expense && !x.is_header).cloned().collect();
        let mut open = None;
        card(ui, |ui| {
            list_table(ui, "cats", &[("Number", 70.0, false), ("Category", 260.0, false), ("Reporting", 180.0, false), ("Tax treatment", 200.0, false), ("Year to date", 0.0, true)], accts.len(), 620.0, |i, c, ui| {
                let x = &accts[i];
                match c {
                    0 => {
                        ui.label(RichText::new(&x.number).monospace());
                    }
                    1 => {
                        if ui.link(&x.name).clicked() {
                            open = Some(x.id);
                        }
                    }
                    2 => {
                        ui.label(x.class.name());
                    }
                    3 => {
                        ui.label(RichText::new(&x.tax_treatment).color(MUTED));
                    }
                    _ => amount_opt(ui, *s.get(&x.id).unwrap_or(&0)),
                }
            });
        });
        if let Some(a) = open {
            self.open_account(a);
        }
        if ui.button("Add a category (new expense account)").clicked() {
            self.go(Page::Accounts);
        }
    }

    pub(super) fn page_approvals(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Approvals", "Everything waiting for a decision. With separation of duties on, nobody can approve their own submission.");
        let me = self.user.clone();
        let books = &self.books;
        let jes: Vec<JournalEntry> = books.entries().iter().filter(|e| matches!(e.status, JeStatus::PendingApproval | JeStatus::Approved)).cloned().collect();
        let invs: Vec<Invoice> = books.invoices().iter().filter(|i| i.status == InvoiceStatus::PendingApproval).cloned().collect();
        let bills: Vec<Bill> = books.bills().iter().filter(|b| b.status == BillStatus::PendingApproval).cloned().collect();
        let exps: Vec<Expense> = books.expenses().iter().filter(|e| e.status == ExpenseStatus::PendingApproval).cloned().collect();
        let mut act: Option<(u8, Id)> = None;
        let section = |ui: &mut Ui, title: &str, n: usize| {
            ui.horizontal(|ui| {
                section_title(ui, title);
                pill(ui, &format!("{n}"));
            });
        };
        card(ui, |ui| {
            section(ui, "Journal entries", jes.len());
            for e in &jes {
                ui.horizontal(|ui| {
                    if ui.link(&e.number).clicked() {
                        act = Some((9, e.id));
                    }
                    ui.label(format!("{} · {} · by {}", e.txn_date, e.description, books.user_name(&e.created_by)));
                    amount(ui, e.total_debits());
                    pill(ui, e.status.name());
                    let own = e.created_by == me;
                    if e.status == JeStatus::PendingApproval && ui.add_enabled(!own && books.can(&me, perm::JOURNAL_APPROVE), egui::Button::new("Approve").small()).on_disabled_hover_text(if own { "You created this entry" } else { "Needs journal approval permission" }).clicked() {
                        act = Some((0, e.id));
                    }
                    if e.status == JeStatus::Approved && ui.add_enabled(books.can(&me, perm::JOURNAL_POST), egui::Button::new("Post").small()).clicked() {
                        act = Some((1, e.id));
                    }
                });
            }
        });
        ui.add_space(6.0);
        card(ui, |ui| {
            section(ui, "Invoices over the approval threshold", invs.len());
            for i in &invs {
                ui.horizontal(|ui| {
                    if ui.link(&i.number).clicked() {
                        act = Some((8, i.id));
                    }
                    ui.label(format!("{} · by {}", books.customers().get(i.customer as usize - 1).map(|c| c.name.clone()).unwrap_or_default(), books.user_name(&i.created_by)));
                    amount(ui, i.total());
                    if ui.add_enabled(i.created_by != me && books.can(&me, perm::JOURNAL_APPROVE), egui::Button::new("Approve").small()).clicked() {
                        act = Some((2, i.id));
                    }
                });
            }
        });
        ui.add_space(6.0);
        card(ui, |ui| {
            section(ui, "Bills", bills.len());
            for b in &bills {
                ui.horizontal(|ui| {
                    if ui.link(&b.number).clicked() {
                        act = Some((7, b.id));
                    }
                    ui.label(format!("{} · {} · by {}", books.vendors().get(b.vendor as usize - 1).map(|v| v.name.clone()).unwrap_or_default(), b.vendor_ref, books.user_name(&b.created_by)));
                    amount(ui, b.total());
                    if ui.add_enabled(b.created_by != me && books.can(&me, perm::BILLS_APPROVE), egui::Button::new("Approve").small()).clicked() {
                        act = Some((3, b.id));
                    }
                });
            }
        });
        ui.add_space(6.0);
        card(ui, |ui| {
            section(ui, "Expenses", exps.len());
            for e in &exps {
                ui.horizontal(|ui| {
                    ui.label(format!("{} · {} · {} · by {}", e.date, e.vendor_name, books.account(e.category).map(|a| a.name.clone()).unwrap_or_default(), books.user_name(&e.created_by)));
                    amount(ui, e.amount + e.tax);
                    if ui.add_enabled(e.created_by != me && books.can(&me, perm::EXPENSES_APPROVE), egui::Button::new("Approve").small()).clicked() {
                        act = Some((4, e.id));
                    }
                    if ui.add_enabled(books.can(&me, perm::EXPENSES_APPROVE), egui::Button::new("Reject").small()).clicked() {
                        act = Some((5, e.id));
                    }
                });
            }
        });
        let ctx = ui.ctx().clone();
        match act {
            Some((0, id)) => {
                self.run(&ctx, "Approved.", |b, u| b.approve_entry(u, id));
            }
            Some((1, id)) => {
                self.run(&ctx, "Posted.", |b, u| b.post_entry(u, id));
            }
            Some((2, id)) => {
                self.run(&ctx, "Invoice approved and posted.", |b, u| b.approve_invoice(u, id));
            }
            Some((3, id)) => {
                self.run(&ctx, "Bill approved and posted.", |b, u| b.approve_bill(u, id));
            }
            Some((4, id)) => {
                self.run(&ctx, "Expense approved and posted.", |b, u| b.approve_expense(u, id));
            }
            Some((5, id)) => self.ask("Reject this expense?", "The submitter sees your reason.", Some("Reason (required)"), true, Pending::RejectExpense(id)),
            Some((7, id)) => self.f.bill_detail = Some(id),
            Some((8, id)) => self.f.inv_detail = Some(id),
            Some((9, id)) => self.je_window = Some(id),
            _ => {}
        }
    }

    // ═══════════════ small forms ═══════════════

    fn small_forms(&mut self, ctx: &egui::Context) {
        // credit note
        if let Some((inv, mut amt, mut reason)) = self.f.credit.take() {
            let mut open = true;
            let mut go = false;
            egui::Window::new("Issue credit note").open(&mut open).collapsible(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Amount");
                    App::amount_edit(ui, &mut amt, 100.0);
                });
                ui.horizontal(|ui| {
                    ui.label("Reason");
                    ui.add(egui::TextEdit::singleline(&mut reason).desired_width(300.0));
                });
                go = primary_button(ui, "Issue credit note").clicked();
            });
            let mut keep = open;
            if go {
                let today = self.today;
                match parse_amount(&amt, 2) {
                    Ok(a) => {
                        if self.run(ctx, "Credit note issued.", |b, u| b.issue_credit_note(u, inv, today, a, &reason)).is_some() {
                            keep = false;
                        }
                    }
                    Err(e) => self.toast(ctx, e, false),
                }
            }
            if keep {
                self.f.credit = Some((inv, amt, reason));
            }
        }
        // new customer
        if let Some((mut name, mut email, mut terms, mut exempt)) = self.f.customer.take() {
            let mut open = true;
            let mut go = false;
            egui::Window::new("New customer").open(&mut open).collapsible(false).show(ctx, |ui| {
                egui::Grid::new("nc").num_columns(2).show(ui, |ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut name);
                    ui.end_row();
                    ui.label("Billing email");
                    ui.text_edit_singleline(&mut email);
                    ui.end_row();
                    ui.label("Payment terms (days)");
                    ui.text_edit_singleline(&mut terms);
                    ui.end_row();
                    ui.label("Sales-tax exempt");
                    ui.checkbox(&mut exempt, "");
                    ui.end_row();
                });
                go = primary_button(ui, "Create customer").clicked();
            });
            let mut keep = open;
            if go && self.run(ctx, "Customer created.", |b, u| b.add_customer(u, &name, &email, terms.trim().parse().unwrap_or(30), exempt)).is_some() {
                keep = false;
            }
            if keep {
                self.f.customer = Some((name, email, terms, exempt));
            }
        }
        // new vendor
        if let Some(mut v) = self.f.vendor.take() {
            let mut open = true;
            let mut go = false;
            egui::Window::new("New vendor").open(&mut open).collapsible(false).show(ctx, |ui| {
                egui::Grid::new("nv").num_columns(2).show(ui, |ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut v.name);
                    ui.end_row();
                    ui.label("Email");
                    ui.text_edit_singleline(&mut v.email);
                    ui.end_row();
                    ui.label("Tax id (last 4 only)");
                    ui.text_edit_singleline(&mut v.taxid);
                    ui.end_row();
                    ui.label("Receives a 1099");
                    ui.checkbox(&mut v.is_1099, "");
                    ui.end_row();
                    ui.label("Terms (days)");
                    ui.text_edit_singleline(&mut v.terms);
                    ui.end_row();
                    ui.label("Default expense account");
                    self.account_combo(ui, "nva", &mut v.account, |a| a.atype == AccountType::Expense);
                    ui.end_row();
                });
                go = primary_button(ui, "Create vendor").clicked();
            });
            let mut keep = open;
            if go {
                match v.account {
                    Some(acct) => {
                        let vv = v.clone();
                        if self.run(ctx, "Vendor created.", |b, u| b.add_vendor(u, &vv.name, &vv.email, &vv.taxid, vv.is_1099, vv.terms.trim().parse().unwrap_or(30), acct)).is_some() {
                            keep = false;
                        }
                    }
                    None => self.toast(ctx, "Choose a default expense account.", false),
                }
            }
            if keep {
                self.f.vendor = Some(v);
            }
        }
        // pay bill
        if let Some((bill, mut date, mut amt, mut from)) = self.f.bill_pay.take() {
            let mut open = true;
            let mut go = false;
            egui::Window::new("Pay bill").open(&mut open).collapsible(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    App::date_edit(ui, "Payment date", &mut date);
                    ui.label("Amount");
                    App::amount_edit(ui, &mut amt, 100.0);
                });
                ui.horizontal(|ui| {
                    ui.label("Pay from");
                    self.cash_combo(ui, "bpf", &mut from);
                });
                go = primary_button(ui, "Record payment").clicked();
            });
            let mut keep = open;
            if go {
                match (Date::parse(&date), parse_amount(&amt, 2), from) {
                    (Some(d), Ok(a), Some(fr)) => {
                        if self.run(ctx, "Payment posted.", |b, u| b.pay_bill(u, bill, d, a, fr)).is_some() {
                            keep = false;
                        }
                    }
                    _ => self.toast(ctx, "Enter a date, amount and paying account.", false),
                }
            }
            if keep {
                self.f.bill_pay = Some((bill, date, amt, from));
            }
        }
        // vendor credit
        if let Some((bill, mut amt, mut reason)) = self.f.vcredit.take() {
            let mut open = true;
            let mut go = false;
            egui::Window::new("Vendor credit").open(&mut open).collapsible(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Amount");
                    App::amount_edit(ui, &mut amt, 100.0);
                });
                ui.horizontal(|ui| {
                    ui.label("Reason");
                    ui.add(egui::TextEdit::singleline(&mut reason).desired_width(300.0));
                });
                go = primary_button(ui, "Record credit").clicked();
            });
            let mut keep = open;
            if go {
                let today = self.today;
                match parse_amount(&amt, 2) {
                    Ok(a) => {
                        if self.run(ctx, "Vendor credit recorded.", |b, u| b.vendor_credit(u, bill, today, a, &reason)).is_some() {
                            keep = false;
                        }
                    }
                    Err(e) => self.toast(ctx, e, false),
                }
            }
            if keep {
                self.f.vcredit = Some((bill, amt, reason));
            }
        }
        // new financial account
        if let Some(mut f) = self.f.fin.take() {
            let mut open = true;
            let mut go = false;
            egui::Window::new("Add financial account").open(&mut open).collapsible(false).show(ctx, |ui| {
                egui::Grid::new("nf").num_columns(2).show(ui, |ui| {
                    ui.label("Institution");
                    ui.text_edit_singleline(&mut f.institution);
                    ui.end_row();
                    ui.label("Display name");
                    ui.text_edit_singleline(&mut f.name);
                    ui.end_row();
                    ui.label("Type");
                    egui::ComboBox::from_id_salt("nfk").selected_text(f.kind.map(|k| k.name()).unwrap_or("Choose…")).show_ui(ui, |ui| {
                        for k in [FinKind::Checking, FinKind::Savings, FinKind::CreditCard, FinKind::Processor, FinKind::Cash, FinKind::Other] {
                            ui.selectable_value(&mut f.kind, Some(k), k.name());
                        }
                    });
                    ui.end_row();
                    ui.label("Last 4 digits");
                    ui.text_edit_singleline(&mut f.masked);
                    ui.end_row();
                    ui.label("Ledger account");
                    let liab = f.kind == Some(FinKind::CreditCard);
                    self.account_combo(ui, "nfg", &mut f.gl, |a| if liab { a.atype == AccountType::Liability } else { a.atype == AccountType::Asset && a.class == Class::CurrentAsset });
                    ui.end_row();
                });
                muted(ui, "Only the last four digits are stored. Full account numbers and bank credentials never enter this app.");
                go = primary_button(ui, "Add account").clicked();
            });
            let mut keep = open;
            if go {
                match (f.kind, f.gl) {
                    (Some(k), Some(g)) => {
                        let ff = f.clone();
                        if self.run(ctx, "Account added.", |b, u| b.add_fin_account(u, &ff.institution, &ff.name, k, &ff.masked, g)).is_some() {
                            keep = false;
                        }
                    }
                    _ => self.toast(ctx, "Choose a type and a ledger account.", false),
                }
            }
            if keep {
                self.f.fin = Some(f);
            }
        }
    }

    pub(super) fn ops_windows(&mut self, ctx: &egui::Context) {
        self.invoice_form_window(ctx);
        self.invoice_detail_window(ctx);
        self.payment_window(ctx);
        self.bill_form_window(ctx);
        self.bill_detail_window(ctx);
        self.expense_window(ctx);
        self.cat_window(ctx);
        self.small_forms(ctx);
    }
}
