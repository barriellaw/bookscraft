//! Overview, reports and general-accounting pages, plus the journal entry & account windows.

use super::nav::*;
use super::widgets::*;
use super::*;
use crate::export;
use crate::money::{fmt_amount, to_display_f32, usd};
use crate::reports::{Drill, Report};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

#[derive(Clone, Default)]
pub struct FormLine {
    pub account: Option<Id>,
    pub debit: String,
    pub credit: String,
    pub memo: String,
}

#[derive(Clone, Default)]
pub struct JeForm {
    pub editing: Option<Id>,
    pub date: String,
    pub desc: String,
    pub opening: bool,
    pub recurring: bool,
    pub every: u32,
    pub lines: Vec<FormLine>,
}

#[derive(Clone)]
pub struct AcctForm {
    pub number: String,
    pub name: String,
    pub atype: AccountType,
    pub class: Class,
    pub subtype: String,
    pub desc: String,
}

#[derive(Default)]
pub struct Forms {
    pub je: Option<JeForm>,
    pub acct: Option<AcctForm>,
    pub acct_edit: Option<(Id, String, String, String)>,
    pub rev_date: String,
    pub attach_doc: Option<Id>,
    pub year_end_fy: i32,
    // AR / AP / expenses
    pub invoice: Option<super::pages_ops::InvForm>,
    pub inv_detail: Option<Id>,
    pub payment: Option<super::pages_ops::PayForm>,
    pub credit: Option<(Id, String, String)>,
    pub customer: Option<(String, String, String, bool)>,
    pub vendor: Option<super::pages_ops::VendorForm>,
    pub bill: Option<super::pages_ops::BillForm>,
    pub bill_detail: Option<Id>,
    pub bill_pay: Option<(Id, String, String, Option<Id>)>,
    pub vcredit: Option<(Id, String, String)>,
    pub expense: Option<super::pages_ops::ExpForm>,
    // banking
    pub fin: Option<super::pages_ops::FinForm>,
    pub transfer: Option<(Option<Id>, Option<Id>, String, String, String)>,
    pub import_fin: Option<Id>,
    pub import_text: String,
    pub import_path: String,
    pub cat_txn: Option<(Id, Vec<(Option<Id>, String)>, String)>,
    pub cat_other: Option<Id>,
    pub ev_last: Option<SourceEvent>,
    pub recon_fin: Option<Id>,
    pub recon_date: String,
    pub recon_balance: String,
    pub recon_cleared: HashSet<(Id, usize)>,
    pub recon_reason: String,
    pub recon_loaded: Option<(Id, String)>,
    pub dep_sel: HashSet<Id>,
    pub dep_fin: Option<Id>,
    pub dep_date: String,
    pub ev_kind: usize,
    pub ev_id: String,
    pub ev_amount: String,
    pub run_date: String,
    // assets / tax / planning / docs / settings
    pub asset: Option<super::pages_more::AssetForm>,
    pub dispose: Option<(Id, String, String, Option<Id>)>,
    pub rate: Option<(Option<Id>, String, String, String, String)>,
    pub jur: Option<(String, String)>,
    pub tax_pay: Option<(Option<Id>, String, String, Option<Id>)>,
    pub budget_new: Option<(String, String, String, usize, String)>,
    pub budget_cells: HashMap<(Id, usize), String>,
    pub scenario: Option<(String, String, String, String, String)>,
    pub scenario_sel: Id,
    pub asset_sel: Option<Id>,
    pub upload_path: String,
    pub upload_open: bool,
    /// A file chosen or dropped in the browser, waiting to be uploaded.
    pub upload_bytes: Option<(String, std::sync::Arc<Vec<u8>>)>,
    pub upload_category: String,
    pub upload_txn: String,
    pub upload_notes: String,
    pub settings: Option<Settings>,
    pub company: Option<CompanyProfile>,
    pub review: (String, String),
    pub review_resp: HashMap<Id, String>,
    pub audit_filter: String,
}

fn hash_of(v: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

impl App {
    // ═══════════════ Dashboard ═══════════════

    pub(super) fn dash_data(&mut self) -> DashboardData {
        let (from, to) = self.dash_preset.range(self.today, self.dash_custom.get().unwrap_or((self.today.year_start(), self.today)));
        let rev = self.books.revision();
        match &self.dash_cache {
            Some((r, f, t, d)) if *r == rev && *f == from && *t == to => d.clone(),
            _ => {
                let d = self.books.dashboard(from, to);
                self.dash_cache = Some((rev, from, to, d.clone()));
                d
            }
        }
    }

    pub(super) fn page_dashboard(&mut self, ui: &mut Ui) {
        let d = self.dash_data();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Financial Dashboard").size(24.0).strong());
            ui.add_space(12.0);
            muted(ui, format!("{} · {} to {} · from posted ledger entries", self.books.company().legal_name, d.from, d.to));
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for p in Preset::ALL {
                if ui.selectable_label(self.dash_preset == p, p.name()).clicked() {
                    self.dash_preset = p;
                }
            }
            if self.dash_preset == Preset::Custom {
                App::date_edit(ui, "From", &mut self.dash_custom.from);
                App::date_edit(ui, "To", &mut self.dash_custom.to);
            }
        });
        ui.add_space(8.0);

        let gap = 10.0;
        let w = ((ui.available_width() - gap * 4.0) / 5.0).max(150.0);
        let period = format!("{} → {}", d.from.short(), d.to.short());
        let cards: [(&str, Minor, String, Color32, Page); 10] = [
            ("Cash & cash equivalents", d.cash, format!("as of {}", d.to), TEAL, Page::CashPosition),
            ("Net revenue", d.pnl.net_revenue + d.pnl.other_income, period.clone(), PLUM, Page::Report(Rep::Revenue)),
            ("Total expenses", d.pnl.cogs + d.pnl.opex + d.pnl.other_expense, period.clone(), CORAL, Page::Report(Rep::Expense)),
            ("Net income", d.pnl.net_income, period.clone(), if d.pnl.net_income >= 0 { TEAL } else { RED }, Page::Report(Rep::Pnl)),
            ("Accounts receivable", d.ar, "open customer balances".into(), BLUE, Page::Invoices(InvF::Outstanding)),
            ("Accounts payable", d.ap, "approved, unpaid bills".into(), AMBER, Page::Bills(BillF::Outstanding)),
            ("Total assets", d.assets, format!("as of {}", d.to), BLUE, Page::Report(Rep::BalanceSheet)),
            ("Total liabilities", d.liabilities, format!("as of {}", d.to), AMBER, Page::Report(Rep::BalanceSheet)),
            ("Shareholder equity", d.equity, "incl. current-year earnings".into(), PLUM, Page::Report(Rep::Equity)),
            ("Current month P&L", d.month_pnl, d.to.month_label(), if d.month_pnl >= 0 { TEAL } else { RED }, Page::Report(Rep::Pnl)),
        ];
        let mut go = None;
        for chunk in cards.chunks(5) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (l, v, c, col, p) in chunk {
                    if stat_card(ui, w, l, *v, c, *col).on_hover_text("Open the detail").clicked() {
                        go = Some(*p);
                    }
                }
            });
            ui.add_space(gap - 6.0);
        }
        if let Some(p) = go {
            if let Page::Report(_) = p {
                self.rep.range = DateRange::new(d.from, d.to);
            }
            self.go(p);
        }

        let labels: Vec<String> = d.months.iter().map(|m| crate::date::MONTHS[(m.month.m - 1) as usize].to_string()).collect();
        let f = |v: Minor| to_display_f32(v, 2);
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| {
                section_title(ui, "Revenue vs. expenses");
                muted(ui, "Last 12 months, accrual basis");
                bar_chart(ui, &labels, &[("Revenue", PLUM, d.months.iter().map(|m| f(m.revenue)).collect()), ("Expenses", CORAL, d.months.iter().map(|m| f(m.expenses)).collect())], 170.0);
            });
            card(&mut cols[1], |ui| {
                section_title(ui, "Net income trend");
                muted(ui, "Monthly net income");
                line_chart(ui, &labels, &[("Net income", TEAL, d.months.iter().map(|m| f(m.net_income)).collect())], 170.0, None);
            });
        });
        ui.add_space(8.0);
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| {
                section_title(ui, "Cash flow");
                muted(ui, "Money into and out of cash & bank accounts (transfers between own accounts excluded)");
                bar_chart(ui, &labels, &[("Inflows", TEAL, d.months.iter().map(|m| f(m.cash_in)).collect()), ("Outflows", RED, d.months.iter().map(|m| -f(m.cash_out)).collect())], 170.0);
            });
            card(&mut cols[1], |ui| {
                section_title(ui, "Cash runway");
                let method = self.books.settings().burn_method.name();
                match d.runway_tenths {
                    Some(t) => {
                        ui.label(RichText::new(format!("{}.{} months", t / 10, t % 10)).size(26.0).strong().color(if t < 60 { RED } else { TEXT }));
                        muted(ui, format!("{} cash ÷ {} monthly burn · {method}", usd(d.cash), usd(d.monthly_burn)));
                    }
                    None => {
                        ui.label(RichText::new("Cash-flow positive").size(22.0).strong().color(TEAL));
                        muted(ui, format!("No net burn under: {method}"));
                    }
                }
                let mut proj = vec![];
                let mut c = d.cash;
                for _ in 0..12 {
                    proj.push(f(c));
                    c -= d.monthly_burn;
                }
                let pl: Vec<String> = (0..12).map(|i| d.to.month_start().add_months(i).month_label().chars().take(3).collect()).collect();
                line_chart(ui, &pl, &[("Projected cash (estimate, not in ledger)", PLUM, proj)], 110.0, Some(0));
            });
        });
        ui.add_space(8.0);
        ui.columns(3, |cols| {
            card(&mut cols[0], |ui| {
                section_title(ui, "Revenue breakdown");
                breakdown(ui, &d.revenue_breakdown);
            });
            card(&mut cols[1], |ui| {
                section_title(ui, "Expense breakdown");
                breakdown(ui, &d.expense_breakdown);
            });
            card(&mut cols[2], |ui| {
                section_title(ui, "Payables coming due");
                breakdown(ui, &d.ap_upcoming);
            });
        });
        ui.add_space(8.0);
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| {
                section_title(ui, "Receivables & payables over time");
                line_chart(ui, &labels, &[("Accounts receivable", BLUE, d.months.iter().map(|m| f(m.ar_end)).collect()), ("Accounts payable", AMBER, d.months.iter().map(|m| f(m.ap_end)).collect())], 150.0, None);
            });
            card(&mut cols[1], |ui| {
                section_title(ui, "Financial alerts");
                let alerts = self.books.alerts(self.today);
                for (sev, a) in alerts.iter().take(7) {
                    ui.horizontal(|ui| {
                        pill(ui, match sev { 2 => "Overdue / action", 1 => "Pending", _ => "Info" });
                        ui.label(RichText::new(a).size(12.5));
                    });
                }
                if alerts.is_empty() {
                    muted(ui, "All clear.");
                }
            });
        });
        ui.add_space(8.0);
        card(ui, |ui| {
            section_title(ui, "Recent transactions");
            self.recent_table(ui, 8);
        });
    }

    fn recent_table(&mut self, ui: &mut Ui, n: usize) {
        let ids: Vec<Id> = self.books.entries().iter().rev().filter(|e| e.status.in_ledger()).take(n).map(|e| e.id).collect();
        let mut open = None;
        let books = &self.books;
        list_table(ui, "recent", &[("Entry", 100.0, false), ("Date", 90.0, false), ("Description", 380.0, false), ("Source", 150.0, false), ("Status", 90.0, false), ("Amount", 0.0, true)], ids.len(), 400.0, |i, c, ui| {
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
                3 => {
                    ui.label(RichText::new(e.source.kind()).color(MUTED));
                }
                4 => pill(ui, e.status.name()),
                _ => amount(ui, e.total_debits()),
            }
        });
        if open.is_some() {
            self.je_window = open;
        }
    }

    pub(super) fn page_recent(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Recent Transactions", "The latest entries posted to the general ledger.");
        card(ui, |ui| self.recent_table(ui, 60));
    }

    pub(super) fn page_health(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Financial Health", "Ratios, integrity checks and open issues.");
        let (a, b) = (self.books.fiscal_year_start(self.today), self.today);
        let r = self.books.report_ratios(a, b);
        let problems = self.books.integrity_report();
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| {
                section_title(ui, "Key ratios (fiscal year to date)");
                report_table(ui, &r, "ratios", 320.0);
            });
            card(&mut cols[1], |ui| {
                section_title(ui, "Ledger integrity");
                if problems.is_empty() {
                    ui.horizontal(|ui| {
                        pill(ui, "PASS");
                        ui.label("Every posted entry balances, debits equal credits, and the audit hash chain is intact.");
                    });
                }
                for p in &problems {
                    ui.horizontal(|ui| {
                        pill(ui, "FAIL");
                        ui.label(p);
                    });
                }
                let bs = self.books.report_balance_sheet(b, None);
                checks(ui, &bs);
                let cf = self.books.report_cash_flow(a, b);
                checks(ui, &cf);
            });
        });
        ui.add_space(8.0);
        self.alerts_card(ui);
    }

    fn alerts_card(&mut self, ui: &mut Ui) {
        let alerts = self.books.alerts(self.today);
        let mut go = None;
        card(ui, |ui| {
            section_title(ui, "Financial alerts");
            for (sev, a) in &alerts {
                ui.horizontal(|ui| {
                    pill(ui, match sev { 2 => "Action needed", 1 => "Pending", _ => "Info" });
                    ui.label(a);
                    let target = if a.contains("invoice") { Some(Page::Invoices(InvF::Overdue)) } else if a.contains("bill") { Some(Page::Bills(BillF::Outstanding)) } else if a.contains("approval") { Some(Page::Approvals) } else if a.contains("bank transaction") { Some(Page::BankTxns) } else if a.contains("reconciled") { Some(Page::Reconcile) } else if a.contains("Suspense") { Some(Page::AccountKey("suspense")) } else if a.contains("Depreciation") { Some(Page::Assets(AssetF::Register)) } else if a.contains("Deferred") { Some(Page::Deferred) } else if a.contains("event") { Some(Page::Events(EvF::All)) } else if a.contains("open") { Some(Page::Periods) } else { None };
                    if let Some(t) = target {
                        if ui.small_button("Open").clicked() {
                            go = Some(t);
                        }
                    }
                });
            }
            if alerts.is_empty() {
                muted(ui, "No alerts.");
            }
        });
        if let Some(p) = go {
            self.go(p);
        }
    }

    pub(super) fn page_alerts(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Financial Alerts", "Computed from the books, plus notifications sent to your role.");
        self.alerts_card(ui);
        ui.add_space(8.0);
        let role = self.books.user(&self.user).map(|u| u.role);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                section_title(ui, "Notifications");
                if ui.small_button("Mark all read").clicked() {
                    self.books.mark_notifications_read();
                }
            });
            let list: Vec<Notification> = self.books.notifications().iter().rev().filter(|n| n.to_role.is_none() || n.to_role == role || role == Some(Role::SuperAdmin)).take(40).cloned().collect();
            for n in &list {
                ui.horizontal(|ui| {
                    if !n.read {
                        pill(ui, "New");
                    }
                    ui.label(RichText::new(crate::date::fmt_ts(n.ts)).color(MUTED).size(11.5));
                    ui.label(&n.text);
                });
            }
            if list.is_empty() {
                muted(ui, "No notifications for your role.");
            }
        });
    }

    pub(super) fn page_cash_position(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Cash Position", "Book balances of every cash, bank, card and processor account.");
        let rows: Vec<FinancialAccount> = self.books.fin_accounts().to_vec();
        let today = self.today;
        let mut total = 0;
        let mut open = None;
        card(ui, |ui| {
            let books = &self.books;
            list_table(ui, "cashpos", &[("Account", 220.0, false), ("Institution", 170.0, false), ("Type", 150.0, false), ("Number", 80.0, false), ("Last reconciled", 120.0, false), ("Book balance", 0.0, true)], rows.len(), 300.0, |i, c, ui| {
                let f = &rows[i];
                match c {
                    0 => {
                        if ui.link(&f.display_name).clicked() {
                            open = Some(f.gl_account);
                        }
                    }
                    1 => {
                        ui.label(&f.institution);
                    }
                    2 => {
                        ui.label(f.kind.name());
                    }
                    3 => {
                        ui.label(&f.masked_number);
                    }
                    4 => {
                        ui.label(f.last_reconciled.map(|d| d.to_string()).unwrap_or("never".into()));
                    }
                    _ => amount(ui, books.book_balance(f.gl_account, today)),
                }
            });
            for f in &rows {
                if f.kind != FinKind::CreditCard && f.kind != FinKind::Processor {
                    total += self.books.book_balance(f.gl_account, today);
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Cash and cash equivalents (bank + cash, excluding card & clearing)").strong());
                amount(ui, total);
            });
            let uf = self.books.try_sys("undeposited").map(|u| self.books.book_balance(u, today)).unwrap_or(0);
            if uf != 0 {
                muted(ui, format!("Includes {} in Undeposited Funds waiting to be deposited.", usd(uf)));
            }
        });
        if let Some(a) = open {
            self.open_account(a);
        }
        ui.add_space(8.0);
        let d = self.dash_data();
        card(ui, |ui| {
            section_title(ui, "Month-end cash (last 12 months)");
            let labels: Vec<String> = d.months.iter().map(|m| m.month.month_label()).collect();
            line_chart(ui, &labels, &[("Cash", TEAL, d.months.iter().map(|m| to_display_f32(m.cash_end, 2)).collect())], 180.0, None);
        });
    }

    pub(super) fn page_audit(&mut self, ui: &mut Ui, recent_only: bool) {
        if recent_only {
            self.page_header(ui, "Accounting Activity", "Who did what, most recent first. Full history lives in the audit log.");
        } else {
            self.page_header(ui, "Audit Log", "Append-only and hash-chained. Nobody — including administrators — can edit or delete these records.");
        }
        if !recent_only && !self.can(perm::AUDIT_READ) && !self.can(perm::SETTINGS_MANAGE) {
            card(ui, |ui| ui.label("Your role can't view the full audit log."));
            return;
        }
        ui.horizontal(|ui| {
            ui.label("Filter");
            ui.add(egui::TextEdit::singleline(&mut self.f.audit_filter).hint_text("action, user, record…").desired_width(260.0));
            match self.books.verify_audit_chain() {
                Ok(n) => {
                    pill(ui, "PASS");
                    muted(ui, format!("Hash chain verified across {n} events · retention {} years", self.books.settings().audit_retention_years));
                }
                Err(s) => {
                    pill(ui, "FAIL");
                    ui.label(RichText::new(format!("Chain broken at event {s}")).color(RED));
                }
            }
            if !recent_only && ui.button("Export CSV").clicked() {
                let r = self.audit_report();
                self.export_report(ui.ctx(), &r, "csv");
            }
        });
        let q = self.f.audit_filter.to_lowercase();
        let evs: Vec<AuditEvent> = self.books.audit_log().iter().rev().filter(|e| q.is_empty() || format!("{} {} {} {} {} {}", e.action, e.user, e.resource_type, e.resource_id, e.after, e.reason).to_lowercase().contains(&q)).take(if recent_only { 80 } else { 5000 }).cloned().collect();
        let mut open = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, "audit", &[("#", 50.0, false), ("When", 150.0, false), ("User", 130.0, false), ("Action", 150.0, false), ("Record", 170.0, false), ("Before", 160.0, false), ("After / detail", 260.0, false), ("Reason", 0.0, false)], evs.len(), 560.0, |i, c, ui| {
                let e = &evs[i];
                match c {
                    0 => {
                        ui.label(RichText::new(e.seq.to_string()).color(MUTED));
                    }
                    1 => {
                        ui.label(crate::date::fmt_ts(e.ts));
                    }
                    2 => {
                        ui.label(books.user_name(&e.user));
                    }
                    3 => {
                        ui.label(RichText::new(&e.action).monospace());
                    }
                    4 => {
                        let t = format!("{} {}", e.resource_type, e.resource_id);
                        if let Some(j) = e.related_txn {
                            if ui.link(t).clicked() {
                                open = Some(j);
                            }
                        } else {
                            ui.label(t);
                        }
                    }
                    5 => {
                        ui.label(RichText::new(&e.before).color(MUTED)).on_hover_text(&e.before);
                    }
                    6 => {
                        ui.label(&e.after).on_hover_text(&e.after);
                    }
                    _ => {
                        ui.label(&e.reason);
                    }
                }
            });
        });
        if open.is_some() {
            self.je_window = open;
        }
    }

    fn audit_report(&self) -> Report {
        let mut r = Report { title: "Audit Log".into(), subtitle: format!("{} events", self.books.audit_log().len()), columns: ["Seq", "Timestamp", "User", "Action", "Resource", "Resource id", "Before", "After", "Reason", "Related entry", "Hash"].iter().map(|s| s.to_string()).collect(), ..Default::default() };
        for e in self.books.audit_log() {
            r.rows.push(crate::reports::Row::new(vec![
                Cell::t(e.seq.to_string()),
                Cell::t(crate::date::fmt_ts(e.ts)),
                Cell::t(e.user.clone()),
                Cell::t(e.action.clone()),
                Cell::t(e.resource_type.clone()),
                Cell::t(e.resource_id.clone()),
                Cell::t(e.before.clone()),
                Cell::t(e.after.clone()),
                Cell::t(e.reason.clone()),
                Cell::t(e.related_txn.map(|j| j.to_string()).unwrap_or_default()),
                Cell::t(format!("{:016x}", e.hash)),
            ]));
        }
        r
    }

    // ═══════════════ Reports ═══════════════

    pub(super) fn build_report(&self, rep: Rep) -> Report {
        let b = &self.books;
        let (from, to) = self.rep.range.get().unwrap_or((b.fiscal_year_start(self.today), self.today));
        let len = to.days() - from.days() + 1;
        let prev = (from.add_days(-len), from.add_days(-1));
        let mut r = match rep {
            Rep::Pnl => b.report_pnl(from, to, self.rep.basis, self.rep.compare.then_some(prev)),
            Rep::BalanceSheet => b.report_balance_sheet(to, self.rep.compare.then(|| Date::new(to.y - 1, to.m, to.d.min(Date::days_in_month(to.y - 1, to.m))))),
            Rep::CashFlow => b.report_cash_flow(from, to),
            Rep::TrialBalance => b.report_trial_balance(to),
            Rep::GeneralLedger => b.report_general_ledger(self.rep.account, from, to),
            Rep::AccountTxns => b.report_general_ledger(Some(self.rep.account.unwrap_or_else(|| b.sys("cash_checking"))), from, to),
            Rep::JournalRegister => b.report_journal_register(from, to),
            Rep::ArAging => b.report_ar_aging(to),
            Rep::ApAging => b.report_ap_aging(to),
            Rep::Revenue => b.report_by_class(from, to, true),
            Rep::Expense => b.report_by_class(from, to, false),
            Rep::Processor => b.report_processor_reconciliation(from, to),
            Rep::FixedAssets => b.report_fixed_assets(to),
            Rep::Depreciation => b.report_depreciation_schedule(),
            Rep::TaxLiability => b.report_tax_liability(from, to),
            Rep::BudgetVsActual => b.report_budget_vs_actual(self.rep.budget, to),
            Rep::MonthlySummary => b.report_monthly_summary(to.y),
            Rep::AnnualSummary => {
                let fy = b.fiscal_year_start(to);
                let mut r = b.report_pnl(fy, fy.add_months(12).add_days(-1), Basis::Accrual, Some((fy.add_months(-12), fy.add_days(-1))));
                r.title = "Annual Financial Summary".into();
                r
            }
            Rep::Equity => b.report_equity(from, to),
            Rep::Ratios => b.report_ratios(from, to),
            Rep::Form1099 => b.report_1099(to.y),
            Rep::CustomerStatement => b.report_customer_statement(self.rep.customer, to),
            Rep::VendorStatement => b.report_vendor_statement(self.rep.vendor, to),
        };
        let q = self.rep.filter.trim().to_lowercase();
        if !q.is_empty() {
            r.rows.retain(|row| row.kind != crate::reports::RowKind::Normal || row.cells.iter().any(|c| c.display().to_lowercase().contains(&q)));
            r.subtitle.push_str(&format!(" · filtered by \"{q}\""));
        }
        r
    }

    fn report_key(&self, rep: Rep) -> u64 {
        hash_of((format!("{rep:?}"), &self.rep.range.from, &self.rep.range.to, self.rep.basis == Basis::Cash, self.rep.compare, self.rep.account, self.rep.budget, self.rep.customer, self.rep.vendor, &self.rep.filter, self.books.revision()))
    }

    pub(super) fn page_report(&mut self, ui: &mut Ui, rep: Rep) {
        if !self.can(perm::REPORTS_READ) && !self.can(perm::LEDGER_READ) {
            self.page_header(ui, rep.title(), "");
            card(ui, |ui| ui.label("Your role doesn't include financial reports."));
            return;
        }
        let title = if let Page::AccountKey(_) = self.page { page_title(self.page) } else { rep.title().to_string() };
        self.page_header(ui, &title, "Generated from posted general-ledger entries. Click any account or entry to drill down.");
        let as_of_only = matches!(rep, Rep::BalanceSheet | Rep::TrialBalance | Rep::ArAging | Rep::ApAging | Rep::FixedAssets | Rep::BudgetVsActual | Rep::CustomerStatement | Rep::VendorStatement | Rep::MonthlySummary | Rep::AnnualSummary | Rep::Form1099);
        let mut changed = false;
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if !as_of_only {
                    changed |= App::date_edit(ui, "From", &mut self.rep.range.from);
                }
                changed |= App::date_edit(ui, if as_of_only { "As of" } else { "To" }, &mut self.rep.range.to);
                let fy = self.books.fiscal_year_start(self.today);
                for (l, a, b) in [
                    ("This month", self.today.month_start(), self.today),
                    ("Last month", self.today.month_start().add_months(-1), self.today.month_start().add_days(-1)),
                    ("This quarter", self.today.quarter_start(), self.today),
                    ("Year to date", fy, self.today),
                    ("Last year", fy.add_months(-12), fy.add_days(-1)),
                ] {
                    if ui.small_button(l).clicked() {
                        self.rep.range = DateRange::new(a, b);
                        changed = true;
                    }
                }
                ui.separator();
                if rep == Rep::Pnl {
                    changed |= ui.selectable_value(&mut self.rep.basis, Basis::Accrual, "Accrual").changed();
                    changed |= ui.selectable_value(&mut self.rep.basis, Basis::Cash, "Cash basis").changed();
                }
                if matches!(rep, Rep::Pnl | Rep::BalanceSheet) {
                    changed |= ui.checkbox(&mut self.rep.compare, if rep == Rep::Pnl { "Compare with previous period" } else { "Compare with a year earlier" }).changed();
                }
            });
            ui.horizontal_wrapped(|ui| {
                if matches!(rep, Rep::GeneralLedger | Rep::AccountTxns) {
                    let mut sel = self.rep.account;
                    ui.label(RichText::new("Account").color(MUTED).size(12.0));
                    self.account_combo(ui, "rep_acct", &mut sel, |_| true);
                    if rep == Rep::GeneralLedger && sel.is_some() && ui.small_button("All accounts").clicked() {
                        sel = None;
                    }
                    if sel != self.rep.account {
                        self.rep.account = sel;
                        changed = true;
                    }
                }
                if rep == Rep::BudgetVsActual {
                    ui.label(RichText::new("Budget").color(MUTED).size(12.0));
                    let name = self.books.budgets().get(self.rep.budget as usize - 1).map(|b| b.name.clone()).unwrap_or("None".into());
                    egui::ComboBox::from_id_salt("bud").selected_text(name).show_ui(ui, |ui| {
                        for b in self.books.budgets() {
                            changed |= ui.selectable_value(&mut self.rep.budget, b.id, &b.name).changed();
                        }
                    });
                }
                if rep == Rep::CustomerStatement {
                    let name = self.books.customers().get(self.rep.customer as usize - 1).map(|c| c.name.clone()).unwrap_or_default();
                    egui::ComboBox::from_id_salt("cust").selected_text(name).show_ui(ui, |ui| {
                        for c in self.books.customers() {
                            changed |= ui.selectable_value(&mut self.rep.customer, c.id, &c.name).changed();
                        }
                    });
                }
                if rep == Rep::VendorStatement {
                    let name = self.books.vendors().get(self.rep.vendor as usize - 1).map(|c| c.name.clone()).unwrap_or_default();
                    egui::ComboBox::from_id_salt("vend").selected_text(name).show_ui(ui, |ui| {
                        for v in self.books.vendors() {
                            changed |= ui.selectable_value(&mut self.rep.vendor, v.id, &v.name).changed();
                        }
                    });
                }
                ui.label(RichText::new("Filter rows").color(MUTED).size(12.0));
                changed |= ui.add(egui::TextEdit::singleline(&mut self.rep.filter).hint_text("text, account, entry…").desired_width(170.0)).changed();
                ui.separator();
                let can_export = self.can(perm::REPORTS_EXPORT);
                for (label, fmt) in [("CSV", "csv"), ("Excel", "xls"), ("PDF", "pdf")] {
                    if ui.add_enabled(can_export, egui::Button::new(format!("Export {label}"))).on_disabled_hover_text("Your role can't export reports").clicked() {
                        let r = self.build_report(rep);
                        self.export_report(ui.ctx(), &r, fmt);
                    }
                }
                if ui.small_button("Save configuration").clicked() {
                    let name = format!("{} {}–{}", rep.title(), self.rep.range.from, self.rep.range.to);
                    self.saved_reports.push(SavedReport { name, rep: format!("{rep:?}"), from: self.rep.range.from.clone(), to: self.rep.range.to.clone(), cash_basis: self.rep.basis == Basis::Cash, compare: self.rep.compare, account: self.rep.account, filter: self.rep.filter.clone() });
                    self.persist_saved_reports();
                    self.toast(ui.ctx(), "Saved under Custom & Saved Reports.", true);
                }
            });
        });
        let _ = changed;
        let key = self.report_key(rep);
        if self.rep.cache.as_ref().map(|c| c.0) != Some(key) {
            let r = self.build_report(rep);
            self.rep.cache = Some((key, r));
        }
        let r = self.rep.cache.as_ref().unwrap().1.clone();
        ui.add_space(8.0);
        let mut drill = None;
        card(ui, |ui| {
            ui.label(RichText::new(&r.title).size(18.0).strong());
            muted(ui, format!("{} · {}", self.books.company().legal_name, r.subtitle));
            ui.add_space(6.0);
            drill = report_table(ui, &r, &format!("rep{rep:?}"), 620.0);
            ui.add_space(6.0);
            checks(ui, &r);
        });
        match drill {
            Some(Drill::Account(a)) => self.open_account(a),
            Some(Drill::Entry(e)) => self.je_window = Some(e),
            _ => {}
        }
    }

    pub(super) fn persist_saved_reports(&mut self) {
        self.save_saved_reports_remote();
        if self.persist {
            let _ = std::fs::create_dir_all(&self.data_dir);
            let _ = std::fs::write(self.data_dir.join("saved-reports.json"), serde_json::to_vec_pretty(&self.saved_reports).unwrap_or_default());
        }
    }

    pub(super) fn export_report(&mut self, ctx: &egui::Context, r: &Report, fmt: &str) {
        let user = self.user.clone();
        if let Err(e) = self.books.record_export(&user, &r.title, fmt) {
            self.toast(ctx, e.to_string(), false);
            return;
        }
        let stamp = crate::date::fmt_ts(crate::date::now_ts()).replace([' ', ':'], "-").replace("-UTC", "");
        let base: String = r.title.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
        let name = format!("{base}-{stamp}.{fmt}");
        let (bytes, mime) = match fmt {
            "csv" => (export::to_csv(r).into_bytes(), "text/csv"),
            "xls" => (export::to_excel_xml(r).into_bytes(), "application/vnd.ms-excel"),
            _ => (export::report_pdf(r, &self.books.company().legal_name), "application/pdf"),
        };
        self.save_export_file(ctx, &name, bytes, mime);
    }

    pub(super) fn page_custom_reports(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Custom & Saved Reports", "Every report supports date ranges, filters, comparisons and CSV / Excel / PDF export. Saved configurations appear here.");
        let mut open: Option<usize> = None;
        let mut delete: Option<usize> = None;
        card(ui, |ui| {
            section_title(ui, "Saved configurations");
            for (i, s) in self.saved_reports.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.link(&s.name).clicked() {
                        open = Some(i);
                    }
                    muted(ui, format!("{}{}{}", if s.cash_basis { "cash basis · " } else { "" }, if s.compare { "comparison · " } else { "" }, if s.filter.is_empty() { String::new() } else { format!("filter \"{}\"", s.filter) }));
                    if ui.small_button("Remove").clicked() {
                        delete = Some(i);
                    }
                });
            }
            if self.saved_reports.is_empty() {
                muted(ui, "Open any report, set it up, and click “Save configuration”.");
            }
        });
        ui.add_space(8.0);
        card(ui, |ui| {
            section_title(ui, "All reports");
            ui.horizontal_wrapped(|ui| {
                for r in Rep::ALL {
                    if ui.button(r.title()).clicked() {
                        self.go(Page::Report(r));
                    }
                }
            });
        });
        if let Some(i) = delete {
            self.saved_reports.remove(i);
            self.persist_saved_reports();
        }
        if let Some(i) = open {
            let s = self.saved_reports[i].clone();
            if let Some(rep) = Rep::ALL.iter().find(|r| format!("{r:?}") == s.rep) {
                self.rep.range = DateRange { from: s.from, to: s.to };
                self.rep.basis = if s.cash_basis { Basis::Cash } else { Basis::Accrual };
                self.rep.compare = s.compare;
                self.rep.account = s.account;
                self.rep.filter = s.filter;
                self.go(Page::Report(*rep));
            }
        }
    }

    // ═══════════════ Journal entries ═══════════════

    pub(super) fn page_journal(&mut self, ui: &mut Ui, f: JeF) {
        self.page_header(ui, "Journal Entries", "Double-entry: every entry balances. Posted entries can't be edited — corrections are reversals.");
        ui.horizontal(|ui| {
            for (l, ff) in [("All", JeF::All), ("Drafts", JeF::Drafts), ("Pending approval", JeF::Pending), ("Posted", JeF::Posted), ("Reversed", JeF::Reversed)] {
                if ui.selectable_label(f == ff, l).clicked() {
                    self.page = Page::Journal(ff);
                }
            }
            ui.separator();
            if ui.add_enabled(self.can(perm::JOURNAL_CREATE), egui::Button::new(RichText::new("New journal entry").color(Color32::WHITE).strong()).fill(PLUM)).clicked() {
                self.new_je_form(false);
            }
        });
        ui.add_space(6.0);
        let ids: Vec<Id> = self
            .books
            .entries()
            .iter()
            .rev()
            .filter(|e| match f {
                JeF::All => true,
                JeF::Drafts => e.status == JeStatus::Draft,
                JeF::Pending => matches!(e.status, JeStatus::PendingApproval | JeStatus::Approved),
                JeF::Posted => e.status == JeStatus::Posted,
                JeF::Reversed => e.status == JeStatus::Reversed || e.reversal_of.is_some(),
            })
            .map(|e| e.id)
            .collect();
        let mut open = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, ("je", format!("{f:?}")), &[("Entry", 100.0, false), ("Date", 90.0, false), ("Period", 80.0, false), ("Description", 330.0, false), ("Source", 170.0, false), ("Created by", 120.0, false), ("Status", 120.0, false), ("Amount", 0.0, true)], ids.len(), 600.0, |i, c, ui| {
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
                        ui.label(e.period.and_then(|p| books.periods().get(p as usize - 1)).map(|p| p.name.clone()).unwrap_or("-".into()));
                    }
                    3 => {
                        ui.label(&e.description).on_hover_text(&e.description);
                    }
                    4 => {
                        ui.label(RichText::new(format!("{} {}", e.source.kind(), e.source.record_id())).color(MUTED));
                    }
                    5 => {
                        ui.label(books.user_name(&e.created_by));
                    }
                    6 => pill(ui, e.status.name()),
                    _ => amount(ui, e.total_debits()),
                }
            });
        });
        if open.is_some() {
            self.je_window = open;
        }
    }

    pub(super) fn new_je_form(&mut self, opening: bool) {
        self.f.je = Some(JeForm {
            editing: None,
            date: if opening { self.books.fiscal_year_start(self.today).to_string() } else { self.today.to_string() },
            desc: if opening { "Opening balances".into() } else { String::new() },
            opening,
            recurring: false,
            every: 1,
            lines: vec![FormLine::default(), FormLine::default()],
        });
    }

    pub(super) fn je_form_window(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.f.je.take() else { return };
        let mut open = true;
        let mut action: Option<u8> = None;
        egui::Window::new(if form.editing.is_some() { "Edit draft journal entry" } else if form.opening { "New opening balance entry" } else { "New journal entry" }).open(&mut open).default_width(760.0).collapsible(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                App::date_edit(ui, "Date", &mut form.date);
                ui.label(RichText::new("Description").color(MUTED).size(12.0));
                ui.add(egui::TextEdit::singleline(&mut form.desc).desired_width(380.0));
            });
            if let Some(d) = Date::parse(&form.date) {
                match self.books.period_for(d) {
                    Some(p) => muted(ui, format!("Period {} · {}", p.name, p.status.name())),
                    None => {
                        ui.label(RichText::new("No accounting period for this date").color(RED));
                    }
                }
            }
            ui.add_space(4.0);
            let mut remove = None;
            egui::Grid::new("je_lines").num_columns(5).spacing([8.0, 4.0]).show(ui, |ui| {
                for h in ["Account", "Debit", "Credit", "Memo", ""] {
                    ui.label(RichText::new(h).color(MUTED).strong());
                }
                ui.end_row();
                for (i, l) in form.lines.iter_mut().enumerate() {
                    self.account_combo(ui, ("jel", i), &mut l.account, |_| true);
                    App::amount_edit(ui, &mut l.debit, 100.0);
                    App::amount_edit(ui, &mut l.credit, 100.0);
                    ui.add(egui::TextEdit::singleline(&mut l.memo).desired_width(200.0));
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
            if let Some(i) = remove {
                if form.lines.len() > 1 {
                    form.lines.remove(i);
                }
            }
            if ui.small_button("Add line").clicked() {
                form.lines.push(FormLine::default());
            }
            let dsum: Minor = form.lines.iter().filter_map(|l| parse_amount(&l.debit, 2).ok()).sum();
            let csum: Minor = form.lines.iter().filter_map(|l| parse_amount(&l.credit, 2).ok()).sum();
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Debits {}   Credits {}", usd(dsum), usd(csum))).monospace());
                if dsum == csum && dsum > 0 {
                    pill(ui, "Balanced");
                } else {
                    ui.label(RichText::new(format!("Out of balance by {}", usd(dsum - csum))).color(RED).strong());
                }
            });
            if !form.opening && form.editing.is_none() {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut form.recurring, "Also save as a recurring template, every");
                    ui.add(egui::DragValue::new(&mut form.every).range(1..=12));
                    ui.label("month(s)");
                });
            }
            muted(ui, format!("Entries of {} or more need a second approver. {}", usd(self.books.settings().je_approval_threshold), if self.books.settings().require_docs_for_manual_je { "Supporting documents are required." } else { "" }));
            ui.horizontal(|ui| {
                if ui.button("Save draft").clicked() {
                    action = Some(0);
                }
                if primary_button(ui, "Save & submit for posting").clicked() {
                    action = Some(1);
                }
            });
        });
        let mut keep = open;
        if let Some(a) = action {
            let lines: Vec<Line> = form
                .lines
                .iter()
                .filter(|l| l.account.is_some())
                .map(|l| Line {
                    account: l.account.unwrap(),
                    debit: parse_amount(&l.debit, 2).unwrap_or(0),
                    credit: parse_amount(&l.credit, 2).unwrap_or(0),
                    memo: l.memo.clone(),
                    department: String::new(),
                })
                .collect();
            match Date::parse(&form.date) {
                None => self.toast(ctx, "Enter a valid date (YYYY-MM-DD).", false),
                Some(date) => {
                    let ne = NewEntry { date, description: form.desc.clone(), source: if form.opening { Source::OpeningBalance } else { Source::Manual }, lines: lines.clone(), attachments: vec![] };
                    let res = if let Some(id) = form.editing { self.run(ctx, "", |b, u| b.update_draft(u, id, ne).map(|_| id)) } else { self.run(ctx, "", |b, u| b.create_draft(u, ne)) };
                    if let Some(id) = res {
                        keep = false;
                        if form.recurring {
                            let (name, every) = (form.desc.clone(), form.every);
                            self.run(ctx, "", |b, u| b.add_recurring(u, &name, every, date.add_months(every as i32), lines));
                        }
                        if a == 1 {
                            if let Some(st) = self.run(ctx, "", |b, u| b.submit_entry(u, id)) {
                                if st == JeStatus::Approved && self.can(perm::JOURNAL_POST) {
                                    self.run(ctx, "Entry posted to the general ledger.", |b, u| b.post_entry(u, id));
                                } else {
                                    self.toast(ctx, format!("Submitted: {}", st.name()), true);
                                }
                            }
                        } else {
                            self.toast(ctx, "Draft saved.", true);
                        }
                        self.je_window = Some(id);
                    }
                }
            }
        }
        if keep {
            self.f.je = Some(form);
        }
    }

    pub(super) fn je_window_ui(&mut self, ctx: &egui::Context) {
        let Some(id) = self.je_window else { return };
        let Some(e) = self.books.entry(id).cloned() else {
            self.je_window = None;
            return;
        };
        let mut open = true;
        let mut act: Option<&'static str> = None;
        let mut go_acct = None;
        let mut go_je = None;
        if self.f.rev_date.is_empty() {
            self.f.rev_date = self.today.to_string();
        }
        egui::Window::new(format!("Journal entry {}", e.number)).id(egui::Id::unique("je_window")).open(&mut open).default_width(760.0).collapsible(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                pill(ui, e.status.name());
                ui.label(RichText::new(&e.description).strong());
            });
            egui::Grid::new("je_meta").num_columns(4).spacing([18.0, 3.0]).show(ui, |ui| {
                let b = &self.books;
                let kv = |ui: &mut Ui, k: &str, v: String| {
                    ui.label(RichText::new(k).color(MUTED).size(12.0));
                    ui.label(v);
                };
                kv(ui, "Entry id / number", format!("{} / {}", e.id, e.number));
                kv(ui, "Transaction date", e.txn_date.to_string());
                ui.end_row();
                kv(ui, "Posting date", e.posting_date.map(|d| d.to_string()).unwrap_or("-".into()));
                kv(ui, "Period", e.period.and_then(|p| b.periods().get(p as usize - 1)).map(|p| format!("{} ({})", p.name, p.status.name())).unwrap_or("-".into()));
                ui.end_row();
                kv(ui, "Source", format!("{} {}", e.source.kind(), e.source.record_id()));
                kv(ui, "Currency / rate", format!("{} @ {}", e.currency, fmt_amount(e.exchange_rate_ppm, 6)));
                ui.end_row();
                kv(ui, "Created by", format!("{} · {}", b.user_name(&e.created_by), crate::date::fmt_ts(e.created_at)));
                kv(ui, "Approved by", e.approved_by.as_ref().map(|a| b.user_name(a)).unwrap_or("-".into()));
                ui.end_row();
                kv(ui, "Posted", e.posted_at.map(crate::date::fmt_ts).unwrap_or("-".into()));
                kv(ui, "Reversal", e.reversed_by.and_then(|r| b.entry(r)).map(|r| format!("reversed by {}", r.number)).or(e.reversal_of.and_then(|r| b.entry(r)).map(|r| format!("reverses {}", r.number))).unwrap_or("-".into()));
                ui.end_row();
            });
            if let Some(r) = e.reversed_by.or(e.reversal_of) {
                if ui.small_button("Open linked reversal").clicked() {
                    go_je = Some(r);
                }
            }
            ui.separator();
            let books = &self.books;
            egui::Grid::new("je_view_lines").striped(true).num_columns(4).spacing([16.0, 4.0]).min_col_width(80.0).show(ui, |ui| {
                for h in ["Account", "Memo", "Debit", "Credit"] {
                    ui.label(RichText::new(h).color(MUTED).strong());
                }
                ui.end_row();
                for l in &e.lines {
                    if ui.link(books.account_label(l.account)).clicked() {
                        go_acct = Some(l.account);
                    }
                    ui.label(RichText::new(&l.memo).color(MUTED));
                    amount_opt(ui, l.debit);
                    amount_opt(ui, l.credit);
                    ui.end_row();
                }
                ui.label(RichText::new("Total").strong());
                ui.label("");
                amount(ui, e.total_debits());
                amount(ui, e.total_credits());
                ui.end_row();
            });
            if !e.is_balanced() {
                ui.label(RichText::new(format!("Out of balance by {} — can't be posted.", usd(e.total_debits() - e.total_credits()))).color(RED));
            }
            for n in &e.notes {
                ui.label(RichText::new(n).color(AMBER));
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Attachments").color(MUTED));
                for a in &e.attachments {
                    if let Some(d) = self.books.documents().get(*a as usize - 1) {
                        ui.label(format!("{} ({})", d.file_name, d.category));
                    }
                }
                if e.attachments.is_empty() {
                    muted(ui, "none");
                }
                let docs: Vec<(Id, String)> = self.books.documents().iter().filter(|d| !e.attachments.contains(&d.id)).map(|d| (d.id, d.file_name.clone())).collect();
                if !docs.is_empty() && self.can(perm::DOCUMENTS_MANAGE) {
                    egui::ComboBox::from_id_salt("attach").selected_text(self.f.attach_doc.and_then(|d| docs.iter().find(|x| x.0 == d)).map(|x| x.1.clone()).unwrap_or("Attach a document…".into())).width(220.0).show_ui(ui, |ui| {
                        for (id, n) in &docs {
                            ui.selectable_value(&mut self.f.attach_doc, Some(*id), n);
                        }
                    });
                    if self.f.attach_doc.is_some() && ui.small_button("Attach").clicked() {
                        act = Some("attach");
                    }
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| match e.status {
                JeStatus::Draft => {
                    if ui.button("Edit").clicked() {
                        act = Some("edit");
                    }
                    if primary_button(ui, "Submit").clicked() {
                        act = Some("submit");
                    }
                    if danger_button(ui, "Void draft").clicked() {
                        act = Some("void");
                    }
                }
                JeStatus::PendingApproval => {
                    if primary_button(ui, "Approve").clicked() {
                        act = Some("approve");
                    }
                    if danger_button(ui, "Reject…").clicked() {
                        act = Some("reject");
                    }
                    if ui.button("Void").clicked() {
                        act = Some("void");
                    }
                }
                JeStatus::Approved => {
                    if primary_button(ui, "Post to ledger").clicked() {
                        act = Some("post");
                    }
                    if ui.button("Void").clicked() {
                        act = Some("void");
                    }
                }
                JeStatus::Posted => {
                    ui.label(RichText::new("Posted entries are locked.").color(MUTED));
                    ui.label("Reverse on");
                    ui.add(egui::TextEdit::singleline(&mut self.f.rev_date).desired_width(92.0));
                    if danger_button(ui, "Reverse…").clicked() {
                        act = Some("reverse");
                    }
                }
                _ => {
                    muted(ui, "No further actions.");
                }
            });
            let trail: Vec<String> = self.books.audit_log().iter().filter(|a| a.related_txn == Some(e.id) || a.resource_id == e.number).map(|a| format!("{} · {} · {} {}", crate::date::fmt_ts(a.ts), self.books.user_name(&a.user), a.action, if a.reason.is_empty() { String::new() } else { format!("— {}", a.reason) })).collect();
            egui::CollapsingHeader::new(format!("Audit trail ({})", trail.len())).show(ui, |ui| {
                for t in trail {
                    ui.label(RichText::new(t).size(12.0).color(MUTED));
                }
            });
        });
        if !open {
            self.je_window = None;
        }
        if let Some(a) = go_acct {
            self.open_account(a);
        }
        if let Some(j) = go_je {
            self.je_window = Some(j);
        }
        match act {
            Some("edit") => {
                self.f.je = Some(JeForm {
                    editing: Some(id),
                    date: e.txn_date.to_string(),
                    desc: e.description.clone(),
                    opening: e.source == Source::OpeningBalance,
                    recurring: false,
                    every: 1,
                    lines: e.lines.iter().map(|l| FormLine { account: Some(l.account), debit: if l.debit > 0 { fmt_amount(l.debit, 2).replace(',', "") } else { String::new() }, credit: if l.credit > 0 { fmt_amount(l.credit, 2).replace(',', "") } else { String::new() }, memo: l.memo.clone() }).collect(),
                });
            }
            Some("submit") => {
                if let Some(st) = self.run(ctx, "", |b, u| b.submit_entry(u, id)) {
                    self.toast(ctx, format!("Submitted — now {}", st.name()), true);
                }
            }
            Some("approve") => {
                self.run(ctx, "Approved.", |b, u| b.approve_entry(u, id));
            }
            Some("post") => {
                self.run(ctx, "Posted to the general ledger.", |b, u| b.post_entry(u, id));
            }
            Some("void") => self.ask("Void this entry?", "It never reached the ledger, so voiding removes it from the approval queue. The record stays for the audit trail.", Some("Reason"), true, Pending::VoidJe(id)),
            Some("reject") => self.ask("Reject and return to draft?", "The creator will see your reason on the entry.", Some("Reason (required)"), true, Pending::RejectJe(id)),
            Some("reverse") => match Date::parse(&self.f.rev_date) {
                Some(d) => self.ask(&format!("Reverse {}?", e.number), "A new entry with debits and credits swapped will be posted on the chosen date. The original stays in the ledger unchanged and is marked Reversed.", Some("Reason (required)"), true, Pending::ReverseJe(id, d)),
                None => self.toast(ctx, "Enter a valid reversal date.", false),
            },
            Some("attach") => {
                if let Some(doc) = self.f.attach_doc.take() {
                    self.run(ctx, "Document attached.", |b, u| b.attach_to_entry(u, id, doc));
                }
            }
            _ => {}
        }
    }

    pub(super) fn account_window_ui(&mut self, ctx: &egui::Context) {
        let Some((id, mut range)) = self.acct_window.clone() else { return };
        let Some(a) = self.books.account(id).cloned() else {
            self.acct_window = None;
            return;
        };
        let mut open = true;
        let mut drill = None;
        egui::Window::new(format!("{} {}", a.number, a.name)).id(egui::Id::unique("acct_window")).open(&mut open).default_size([860.0, 560.0]).collapsible(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                pill(ui, if a.active { "Active" } else { "Archived" });
                muted(ui, format!("{} · {} · normal {:?} balance · {}", a.atype.name(), a.class.name(), a.normal, a.subtype));
            });
            if !a.description.is_empty() {
                muted(ui, a.description.clone());
            }
            ui.horizontal(|ui| {
                App::date_edit(ui, "From", &mut range.from);
                App::date_edit(ui, "To", &mut range.to);
                let bal = self.books.natural_balance(id, None, range.get().map(|r| r.1));
                ui.label(RichText::new(format!("Balance at end: {}", usd(bal))).strong());
            });
            if let Some((f, t)) = range.get() {
                let r = self.books.report_general_ledger(Some(id), f, t);
                drill = report_table(ui, &r, &format!("acctwin{id}"), 420.0);
            }
        });
        self.acct_window = if open { Some((id, range)) } else { None };
        if let Some(Drill::Entry(e)) = drill {
            self.je_window = Some(e);
        }
    }

    // ═══════════════ Chart of accounts ═══════════════

    pub(super) fn page_accounts(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Chart of Accounts", "Accounts used by transactions can never be deleted — only archived. Balances are as of today.");
        ui.horizontal(|ui| {
            if ui.add_enabled(self.can(perm::ACCOUNTS_MANAGE), egui::Button::new(RichText::new("New account").color(Color32::WHITE).strong()).fill(PLUM)).clicked() {
                self.f.acct = Some(AcctForm { number: String::new(), name: String::new(), atype: AccountType::Expense, class: Class::OperatingExpense, subtype: "Operating".into(), desc: String::new() });
            }
            muted(ui, "Default chart is a starting point; have your CPA confirm it before using these books officially.");
        });
        let today = self.today;
        let accts: Vec<Account> = self.books.accounts().to_vec();
        let s = self.books.sums(None, Some(today), true, false);
        let mut open = None;
        let mut edit = None;
        let mut archive = None;
        let can = self.can(perm::ACCOUNTS_MANAGE);
        for t in AccountType::ALL {
            let list: Vec<&Account> = accts.iter().filter(|a| a.atype == t).collect();
            ui.add_space(6.0);
            card(ui, |ui| {
                section_title(ui, t.name());
                list_table(ui, ("coa", t.name()), &[("Number", 70.0, false), ("Name", 250.0, false), ("Subtype", 150.0, false), ("Reporting", 140.0, false), ("Normal", 60.0, false), ("Status", 80.0, false), ("Balance", 120.0, true), ("", 0.0, false)], list.len(), 900.0, |i, c, ui| {
                    let a = list[i];
                    let raw = *s.get(&a.id).unwrap_or(&0);
                    let bal = if a.normal == Side::Credit { -raw } else { raw };
                    match c {
                        0 => {
                            ui.label(RichText::new(&a.number).monospace());
                        }
                        1 => {
                            ui.add_space(if a.parent.is_some() { 14.0 } else { 0.0 });
                            if ui.link(&a.name).on_hover_text(&a.description).clicked() {
                                open = Some(a.id);
                            }
                            if a.is_header {
                                ui.label(RichText::new("summary").size(10.5).color(MUTED));
                            }
                        }
                        2 => {
                            ui.label(&a.subtype);
                        }
                        3 => {
                            ui.label(RichText::new(a.class.name()).color(MUTED));
                        }
                        4 => {
                            ui.label(format!("{:?}", a.normal));
                        }
                        5 => pill(ui, if a.active { "Active" } else { "Archived" }),
                        6 => amount_opt(ui, bal),
                        _ => {
                            if can {
                                if ui.small_button("Edit").clicked() {
                                    edit = Some(a.id);
                                }
                                if ui.small_button(if a.active { "Archive" } else { "Restore" }).clicked() {
                                    archive = Some((a.id, !a.active));
                                }
                            }
                        }
                    }
                });
            });
        }
        if let Some(a) = open {
            self.open_account(a);
        }
        if let Some(id) = edit {
            let a = self.books.account(id).unwrap();
            self.f.acct_edit = Some((id, a.name.clone(), a.description.clone(), a.tax_treatment.clone()));
        }
        if let Some((id, active)) = archive {
            let name = self.books.account_label(id);
            self.ask(&format!("{} {name}?", if active { "Restore" } else { "Archive" }), if active { "The account becomes available for postings again." } else { "Archived accounts keep their history but accept no new postings. Accounts with a balance can't be archived." }, None, !active, Pending::ArchiveAccount(id, active));
        }
    }

    pub(super) fn acct_forms(&mut self, ctx: &egui::Context) {
        if let Some(mut f) = self.f.acct.take() {
            let mut open = true;
            let mut save = false;
            egui::Window::new("New account").open(&mut open).collapsible(false).show(ctx, |ui| {
                egui::Grid::new("af").num_columns(2).show(ui, |ui| {
                    ui.label("Number");
                    ui.text_edit_singleline(&mut f.number);
                    ui.end_row();
                    ui.label("Name");
                    ui.text_edit_singleline(&mut f.name);
                    ui.end_row();
                    ui.label("Type");
                    egui::ComboBox::from_id_salt("aft").selected_text(f.atype.name()).show_ui(ui, |ui| {
                        for t in AccountType::ALL {
                            ui.selectable_value(&mut f.atype, t, t.name());
                        }
                    });
                    ui.end_row();
                    ui.label("Reporting classification");
                    let classes: &[Class] = match f.atype {
                        AccountType::Asset => &[Class::CurrentAsset, Class::NonCurrentAsset],
                        AccountType::Liability => &[Class::CurrentLiability, Class::LongTermLiability],
                        AccountType::Equity => &[Class::Equity],
                        AccountType::Revenue => &[Class::Revenue, Class::ContraRevenue, Class::OtherIncome],
                        AccountType::Expense => &[Class::CostOfSales, Class::OperatingExpense, Class::OtherExpense],
                    };
                    if !classes.contains(&f.class) {
                        f.class = classes[0];
                    }
                    egui::ComboBox::from_id_salt("afc").selected_text(f.class.name()).show_ui(ui, |ui| {
                        for c in classes {
                            ui.selectable_value(&mut f.class, *c, c.name());
                        }
                    });
                    ui.end_row();
                    ui.label("Subtype");
                    ui.text_edit_singleline(&mut f.subtype);
                    ui.end_row();
                    ui.label("Description");
                    ui.text_edit_singleline(&mut f.desc);
                    ui.end_row();
                });
                if primary_button(ui, "Create account").clicked() {
                    save = true;
                }
            });
            let mut keep = open;
            if save {
                let ff = f.clone();
                if self.run(ctx, "Account created.", |b, u| b.create_account(u, &ff.number, &ff.name, ff.atype, ff.class, &ff.subtype, None, &ff.desc)).is_some() {
                    keep = false;
                }
            }
            if keep {
                self.f.acct = Some(f);
            }
        }
        if let Some((id, mut name, mut desc, mut tax)) = self.f.acct_edit.take() {
            let mut open = true;
            let mut save = false;
            egui::Window::new("Edit account").open(&mut open).collapsible(false).show(ctx, |ui| {
                egui::Grid::new("ae").num_columns(2).show(ui, |ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut name);
                    ui.end_row();
                    ui.label("Description");
                    ui.text_edit_singleline(&mut desc);
                    ui.end_row();
                    ui.label("Default tax treatment");
                    ui.text_edit_singleline(&mut tax);
                    ui.end_row();
                });
                muted(ui, "Number, type and classification are fixed once created so historical reports stay reproducible.");
                if primary_button(ui, "Save").clicked() {
                    save = true;
                }
            });
            let mut keep = open;
            if save && self.run(ctx, "Account updated.", |b, u| b.update_account(u, id, &name, &desc, &tax)).is_some() {
                keep = false;
            }
            if keep {
                self.f.acct_edit = Some((id, name, desc, tax));
            }
        }
    }

    // ═══════════════ Periods, opening balances, recurring, year-end ═══════════════

    pub(super) fn page_periods(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Accounting Periods", "Closed and locked periods reject postings. Only a Super Administrator can reopen, with a written reason.");
        let periods: Vec<Period> = self.books.periods().to_vec();
        let mut ask: Option<(Id, PeriodStatus, String)> = None;
        let can_close = self.can(perm::PERIODS_CLOSE);
        let can_reopen = self.can(perm::PERIODS_REOPEN);
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, "periods", &[("Period", 120.0, false), ("Start", 90.0, false), ("End", 90.0, false), ("FY", 60.0, false), ("Status", 100.0, false), ("Entries", 70.0, true), ("Actions", 0.0, false)], periods.len(), 520.0, |i, c, ui| {
                let p = &periods[i];
                match c {
                    0 => {
                        ui.label(RichText::new(&p.name).strong());
                    }
                    1 => {
                        ui.label(p.start.to_string());
                    }
                    2 => {
                        ui.label(p.end.to_string());
                    }
                    3 => {
                        ui.label(p.fiscal_year.to_string());
                    }
                    4 => pill(ui, p.status.name()),
                    5 => {
                        let n = books.entries().iter().filter(|e| e.period == Some(p.id) && e.status.in_ledger()).count();
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(n.to_string()));
                    }
                    _ => match p.status {
                        PeriodStatus::Open => {
                            if can_close && ui.small_button("Start closing").clicked() {
                                ask = Some((p.id, PeriodStatus::Closing, format!("Start closing {}?", p.name)));
                            }
                            if can_close && ui.small_button("Close").clicked() {
                                ask = Some((p.id, PeriodStatus::Closed, format!("Close {}?", p.name)));
                            }
                        }
                        PeriodStatus::Closing => {
                            if can_close && ui.small_button("Close").clicked() {
                                ask = Some((p.id, PeriodStatus::Closed, format!("Close {}?", p.name)));
                            }
                            if can_close && ui.small_button("Back to open").clicked() {
                                ask = Some((p.id, PeriodStatus::Open, format!("Return {} to open?", p.name)));
                            }
                        }
                        PeriodStatus::Closed => {
                            if can_close && ui.small_button("Lock").clicked() {
                                ask = Some((p.id, PeriodStatus::Locked, format!("Lock {}?", p.name)));
                            }
                            if ui.add_enabled(can_reopen, egui::Button::new("Reopen…").small()).on_disabled_hover_text("Needs accounting.periods.reopen (Super Administrator)").clicked() {
                                ask = Some((p.id, PeriodStatus::Open, format!("Reopen {}?", p.name)));
                            }
                        }
                        PeriodStatus::Locked => {
                            if ui.add_enabled(can_reopen, egui::Button::new("Unlock…").small()).on_disabled_hover_text("Needs accounting.periods.reopen (Super Administrator)").clicked() {
                                ask = Some((p.id, PeriodStatus::Closed, format!("Unlock {}?", p.name)));
                            }
                        }
                    },
                }
            });
            let next_fy = periods.iter().map(|p| p.fiscal_year).max().unwrap_or(self.today.y) + 1;
            if can_close && ui.button(format!("Create fiscal year {next_fy} periods")).clicked() {
                ask = Some((0, PeriodStatus::Open, format!("{next_fy}")));
            }
        });
        if let Some((id, st, title)) = ask {
            if id == 0 {
                let y: i32 = title.parse().unwrap_or(self.today.y + 1);
                self.run(ui.ctx(), "Fiscal year created.", |b, u| b.create_fiscal_year(u, y));
            } else {
                let reopening = matches!(st, PeriodStatus::Open) && periods[id as usize - 1].status != PeriodStatus::Closing || (st == PeriodStatus::Closed && periods[id as usize - 1].status == PeriodStatus::Locked);
                self.ask(&title, if reopening { "Reopening allows backdated postings into this period. Everyone with the Super Administrator role is notified." } else { "Closing prevents new postings dated in this period. Earlier periods must be closed first, and unposted entries in it must be posted or voided." }, Some(if reopening { "Reason (required)" } else { "Note (optional)" }), reopening, Pending::SetPeriod(id, st));
            }
        }
        ui.add_space(8.0);
        let hist: Vec<PeriodEvent> = self.books.period_history().iter().rev().cloned().collect();
        let books = &self.books;
        card(ui, |ui| {
            section_title(ui, "Opening, closing and adjustment history");
            list_table(ui, "phist", &[("When", 150.0, false), ("Period", 110.0, false), ("Change", 170.0, false), ("By", 140.0, false), ("Reason", 0.0, false)], hist.len(), 300.0, |i, c, ui| {
                let h = &hist[i];
                match c {
                    0 => {
                        ui.label(crate::date::fmt_ts(h.ts));
                    }
                    1 => {
                        ui.label(books.periods().get(h.period as usize - 1).map(|p| p.name.clone()).unwrap_or_default());
                    }
                    2 => {
                        ui.label(format!("{} → {}", h.from.name(), h.to.name()));
                    }
                    3 => {
                        ui.label(books.user_name(&h.user));
                    }
                    _ => {
                        ui.label(&h.reason);
                    }
                }
            });
        });
    }

    pub(super) fn page_opening(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Opening Balances", "Opening balances are journal entries like any other: balanced, approved and auditable.");
        if ui.add_enabled(self.can(perm::JOURNAL_CREATE), egui::Button::new("New opening balance entry")).clicked() {
            self.new_je_form(true);
        }
        let ids: Vec<Id> = self.books.entries().iter().filter(|e| e.source == Source::OpeningBalance).map(|e| e.id).collect();
        for id in ids {
            let e = self.books.entry(id).unwrap().clone();
            ui.add_space(6.0);
            let mut open = false;
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.link(&e.number).clicked() {
                        open = true;
                    }
                    pill(ui, e.status.name());
                    ui.label(format!("{} · {}", e.txn_date, e.description));
                });
                for l in &e.lines {
                    ui.horizontal(|ui| {
                        ui.add_sized([320.0, 18.0], egui::Label::new(self.books.account_label(l.account)));
                        ui.add_sized([120.0, 18.0], egui::Label::new(amount_text(l.debit)));
                        ui.add_sized([120.0, 18.0], egui::Label::new(amount_text(l.credit)));
                        muted(ui, l.memo.clone());
                    });
                }
            });
            if open {
                self.je_window = Some(id);
            }
        }
        ui.add_space(6.0);
        muted(ui, "Have your CPA confirm opening balances against the prior year's closing figures before relying on these books.");
    }

    pub(super) fn page_recurring(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Recurring Entries", "Templates create draft journal entries on schedule. Drafts still go through approval and posting — nothing posts automatically.");
        if self.f.run_date.is_empty() {
            self.f.run_date = self.today.to_string();
        }
        ui.horizontal(|ui| {
            App::date_edit(ui, "Generate drafts due through", &mut self.f.run_date);
            if ui.add_enabled(self.can(perm::JOURNAL_CREATE), egui::Button::new("Generate drafts")).clicked() {
                if let Some(d) = Date::parse(&self.f.run_date) {
                    if let Some(n) = self.run(ui.ctx(), "", |b, u| b.generate_recurring(u, d)) {
                        self.toast(ui.ctx(), format!("{n} draft(s) created — review them under Journal Entries → Drafts."), true);
                    }
                }
            }
            if ui.button("New template (from a journal entry form)").clicked() {
                self.new_je_form(false);
                if let Some(f) = &mut self.f.je {
                    f.recurring = true;
                }
            }
        });
        let recs: Vec<RecurringEntry> = self.books.recurring().to_vec();
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, "rec", &[("Template", 330.0, false), ("Every", 90.0, false), ("Next date", 100.0, false), ("Drafts made", 100.0, true), ("Amount", 120.0, true), ("Accounts", 0.0, false)], recs.len(), 400.0, |i, c, ui| {
                let r = &recs[i];
                match c {
                    0 => {
                        ui.label(&r.name);
                    }
                    1 => {
                        ui.label(format!("{} month(s)", r.every_months));
                    }
                    2 => {
                        ui.label(r.next_date.to_string());
                    }
                    3 => {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(r.generated.len().to_string()));
                    }
                    4 => amount(ui, r.lines.iter().map(|l| l.debit).sum()),
                    _ => {
                        ui.label(RichText::new(r.lines.iter().map(|l| books.account(l.account).map(|a| a.name.clone()).unwrap_or_default()).collect::<Vec<_>>().join(" / ")).color(MUTED));
                    }
                }
            });
        });
        ui.add_space(8.0);
        let recurring_bills: Vec<Bill> = self.books.bills().iter().filter(|b| b.recurring_monthly).cloned().collect();
        muted(ui, format!("{} vendor bills are flagged as recurring monthly (see Accounts Payable → Recurring Bills).", recurring_bills.len()));
    }

    pub(super) fn page_year_end(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Closing Entries & Year-End", "Closes the year's revenue and expense accounts into Retained Earnings. Reports still show the year's results.");
        if self.f.year_end_fy == 0 {
            self.f.year_end_fy = self.books.fiscal_year_start(self.today).y + if self.books.settings().fiscal_year_start_month == 1 { 0 } else { 1 };
        }
        let mut years: Vec<i32> = self.books.periods().iter().map(|p| p.fiscal_year).collect();
        years.dedup();
        ui.horizontal(|ui| {
            ui.label("Fiscal year");
            for y in &years {
                ui.selectable_value(&mut self.f.year_end_fy, *y, y.to_string());
            }
        });
        let fy = self.f.year_end_fy;
        let closed = self.books.year_end_closed(fy);
        let open_months: Vec<String> = self.books.periods().iter().filter(|p| p.fiscal_year == fy && matches!(p.status, PeriodStatus::Open | PeriodStatus::Closing)).map(|p| p.name.clone()).collect();
        card(ui, |ui| {
            if closed {
                ui.horizontal(|ui| {
                    pill(ui, "Posted");
                    ui.label(format!("FY{fy} has been closed to retained earnings."));
                });
            } else {
                ui.label(RichText::new("Checklist").strong());
                let items = [
                    ("Every month except the last is closed", open_months.len() <= 1),
                    ("Bank accounts reconciled through year end", self.books.fin_accounts().iter().filter(|f| f.kind != FinKind::Processor && f.kind != FinKind::Cash).all(|f| f.last_reconciled.is_some_and(|d| d.y >= fy && d.m == 12))),
                    ("Suspense account is empty", self.books.try_sys("suspense").map(|s| self.books.balance(s, None, None) == 0).unwrap_or(true)),
                    ("No items waiting for approval", self.books.entries().iter().all(|e| e.status != JeStatus::PendingApproval)),
                    ("CPA has reviewed adjustments", self.books.reviews().iter().all(|r| r.status != "Open")),
                ];
                for (t, ok) in items {
                    ui.horizontal(|ui| {
                        pill(ui, if ok { "Done" } else { "Open" });
                        ui.label(t);
                    });
                }
                if !open_months.is_empty() {
                    muted(ui, format!("Still open: {}", open_months.join(", ")));
                }
            }
        });
        ui.add_space(8.0);
        match self.books.preview_year_end_close(fy) {
            Ok(e) => {
                let books = &self.books;
                card(ui, |ui| {
                    section_title(ui, if closed { "Closing entry (posted)" } else { "Closing entry preview" });
                    list_table(ui, "yec", &[("Account", 340.0, false), ("Debit", 140.0, true), ("Credit", 140.0, true), ("Memo", 0.0, false)], e.lines.len(), 380.0, |i, c, ui| {
                        let l = &e.lines[i];
                        match c {
                            0 => {
                                ui.label(books.account_label(l.account));
                            }
                            1 => amount_opt(ui, l.debit),
                            2 => amount_opt(ui, l.credit),
                            _ => {
                                ui.label(RichText::new(&l.memo).color(MUTED));
                            }
                        }
                    });
                });
                if !closed && ui.add_enabled(self.can(perm::PERIODS_CLOSE), egui::Button::new(RichText::new(format!("Post FY{fy} closing entry")).color(Color32::WHITE)).fill(PLUM)).clicked() {
                    self.ask(&format!("Close FY{fy}?"), "Posts the closing entry dated the last day of the year. Afterwards, close and lock the final month.", None, false, Pending::YearEnd(fy));
                }
            }
            Err(e) => {
                ui.label(e.to_string());
            }
        }
    }

    pub(super) fn forms_windows(&mut self, ctx: &egui::Context) {
        self.je_form_window(ctx);
        self.acct_forms(ctx);
        self.ops_windows(ctx);
        self.more_windows(ctx);
    }
}
