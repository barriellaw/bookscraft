//! Assets, liabilities, tax, budgets & forecasts, documents and settings.

use super::nav::*;
use super::widgets::*;
use super::*;
use crate::money::{apply_rate_ppm, fmt_amount, fmt_ppm_pct, parse_pct_ppm, to_display_f32, usd};
use crate::planning::{BudgetSource, NewAsset};

#[derive(Clone)]
pub struct AssetForm {
    pub tag: String,
    pub name: String,
    pub category: String,
    pub acquired: String,
    pub cost: String,
    pub salvage: String,
    pub life: String,
    pub method: usize,
    pub db_pct: String,
    pub tax_method: TaxDepMethod,
    pub intangible: bool,
    pub paid_from: Option<Id>,
}

const DOC_CATEGORIES: [&str; 7] = ["Receipt", "Vendor invoice", "Customer invoice", "Bank statement", "Tax document", "Contract", "Attachment"];

fn primary(ui: &mut Ui, enabled: bool, text: &str) -> bool {
    ui.add_enabled(enabled, egui::Button::new(RichText::new(text).color(Color32::WHITE).strong()).fill(PLUM)).clicked()
}

impl App {
    // ═══════════════ Fixed assets ═══════════════

    pub(super) fn page_assets(&mut self, ui: &mut Ui, f: AssetF) {
        let (title, sub) = match f {
            AssetF::Register => ("Fixed Asset Register", "Book depreciation posts to the ledger monthly. Tax depreciation is tracked separately and never changes book figures."),
            AssetF::Intangible => ("Intangible Assets", "Intangibles are amortized straight-line over their useful life."),
            AssetF::Disposal => ("Asset Disposal", "Disposing removes cost and accumulated depreciation and books the gain or loss."),
        };
        self.page_header(ui, title, sub);
        if self.f.run_date.is_empty() {
            self.f.run_date = self.today.to_string();
        }
        ui.horizontal(|ui| {
            if primary(ui, self.can(perm::ASSETS_MANAGE), "Add asset") {
                self.f.asset = Some(AssetForm {
                    tag: format!("FA-{:03}", self.books.assets().len() + 1),
                    name: String::new(),
                    category: if f == AssetF::Intangible { "Intangible".into() } else { "Computer hardware".into() },
                    acquired: self.today.to_string(),
                    cost: String::new(),
                    salvage: "0".into(),
                    life: "36".into(),
                    method: 0,
                    db_pct: "20".into(),
                    tax_method: TaxDepMethod::Macrs5YearHalfYear,
                    intangible: f == AssetF::Intangible,
                    paid_from: None,
                });
            }
            ui.separator();
            App::date_edit(ui, "Run depreciation through", &mut self.f.run_date);
            if ui.add_enabled(self.can(perm::JOURNAL_POST) || self.can(perm::ASSETS_MANAGE), egui::Button::new("Run depreciation")).clicked() {
                let d = Date::parse(&self.f.run_date).unwrap_or(self.today);
                if let Some(n) = self.run(ui.ctx(), "", |b, u| b.run_depreciation(u, d)) {
                    self.toast(ui.ctx(), format!("{n} depreciation entr{} posted.", if n == 1 { "y" } else { "ies" }), true);
                }
            }
        });
        let today = self.today;
        let assets: Vec<FixedAsset> = self
            .books
            .assets()
            .iter()
            .filter(|a| match f {
                AssetF::Register => !a.intangible,
                AssetF::Intangible => a.intangible,
                AssetF::Disposal => true,
            })
            .cloned()
            .collect();
        let mut act: Option<(u8, Id)> = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, ("assets", format!("{f:?}")), &[("Tag", 70.0, false), ("Asset", 230.0, false), ("Acquired", 90.0, false), ("Book method", 190.0, false), ("Tax method", 180.0, false), ("Cost", 100.0, true), ("Accumulated", 100.0, true), ("Net book value", 110.0, true), ("", 0.0, false)], assets.len(), 360.0, |i, c, ui| {
                let a = &assets[i];
                let acc = books.asset_accumulated(a);
                match c {
                    0 => {
                        ui.label(RichText::new(&a.tag).monospace());
                    }
                    1 => {
                        ui.label(RichText::new(&a.name).strong());
                        if a.disposed.is_some() {
                            pill(ui, "Disposed");
                        }
                    }
                    2 => {
                        ui.label(a.acquired.to_string());
                    }
                    3 => {
                        ui.label(format!("{} · {} mo", a.method.name(), a.life_months));
                    }
                    4 => {
                        ui.label(RichText::new(a.tax_method.name()).color(MUTED));
                    }
                    5 => amount(ui, a.cost),
                    6 => amount(ui, acc),
                    7 => amount(ui, if a.disposed.is_some() { 0 } else { a.cost - acc }),
                    _ => {
                        if ui.small_button("Schedules").clicked() {
                            act = Some((0, a.id));
                        }
                        if a.disposed.is_none() && f == AssetF::Disposal && ui.small_button("Dispose…").clicked() {
                            act = Some((1, a.id));
                        }
                    }
                }
            });
        });
        match act {
            Some((0, id)) => self.f.asset_sel = Some(id),
            Some((1, id)) => self.f.dispose = Some((id, today.to_string(), String::new(), self.books.try_sys("cash_checking"))),
            _ => {}
        }
        if let Some(id) = self.f.asset_sel {
            if let Some(a) = self.books.assets().iter().find(|a| a.id == id).cloned() {
                let book = self.books.book_schedule(&a);
                let tax = self.books.tax_schedule(&a);
                ui.add_space(8.0);
                ui.columns(2, |cols| {
                    card(&mut cols[0], |ui| {
                        section_title(ui, &format!("{} — book schedule (posts to the ledger)", a.tag));
                        list_table(ui, ("bks", id), &[("Month", 90.0, false), ("Depreciation", 100.0, true), ("Accumulated", 100.0, true), ("Net book value", 0.0, true)], book.len(), 300.0, |i, c, ui| {
                            let r = &book[i];
                            match c {
                                0 => {
                                    ui.label(RichText::new(r.month_end.to_string()).color(if a.posted.iter().any(|p| p.0 == r.month_end) { TEXT } else { MUTED }));
                                }
                                1 => amount(ui, r.depreciation),
                                2 => amount(ui, r.accumulated),
                                _ => amount(ui, r.net_book_value),
                            }
                        });
                        muted(ui, "Dark rows are posted; grey rows are scheduled.");
                    });
                    card(&mut cols[1], |ui| {
                        section_title(ui, &format!("{} — tax schedule (records only)", a.tag));
                        list_table(ui, ("txs", id), &[("Tax year", 90.0, false), ("Tax depreciation", 0.0, true)], tax.len(), 300.0, |i, c, ui| match c {
                            0 => {
                                ui.label(tax[i].0.to_string());
                            }
                            _ => amount(ui, tax[i].1),
                        });
                        muted(ui, "The book-vs-tax difference is a temporary difference for your tax preparer.");
                    });
                });
            }
        }
        ui.add_space(8.0);
        let r = self.books.report_fixed_assets(today);
        card(ui, |ui| {
            checks(ui, &r);
        });
    }

    // ═══════════════ Liabilities ═══════════════

    pub(super) fn page_liabilities(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Liabilities", "Everything the company owes, from posted entries.");
        let today = self.today;
        let accts: Vec<Account> = self.books.accounts().iter().filter(|a| a.atype == AccountType::Liability && !a.is_header).cloned().collect();
        let mut open = None;
        let books = &self.books;
        let mut total = 0;
        for a in &accts {
            total += books.natural_balance(a.id, None, Some(today));
        }
        card(ui, |ui| {
            list_table(ui, "liabs", &[("Number", 70.0, false), ("Account", 280.0, false), ("Classification", 200.0, false), ("Description", 380.0, false), ("Balance", 0.0, true)], accts.len(), 520.0, |i, c, ui| {
                let a = &accts[i];
                match c {
                    0 => {
                        ui.label(RichText::new(&a.number).monospace());
                    }
                    1 => {
                        if ui.link(&a.name).clicked() {
                            open = Some(a.id);
                        }
                    }
                    2 => {
                        ui.label(a.class.name());
                    }
                    3 => {
                        ui.label(RichText::new(&a.description).color(MUTED));
                    }
                    _ => amount_opt(ui, books.natural_balance(a.id, None, Some(today))),
                }
            });
            ui.separator();
            ui.label(RichText::new(format!("Total liabilities {}", usd(total))).strong());
        });
        if let Some(a) = open {
            self.open_account(a);
        }
    }

    // ═══════════════ Tax ═══════════════

    pub(super) fn page_tax_overview(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Tax Center", "Organized records for your tax preparer. This app does not file returns or give tax advice.");
        let (a, b) = (self.books.fiscal_year_start(self.today), self.today);
        let rows = self.books.tax_liability_by_jurisdiction(a, b);
        let payable = self.books.try_sys("sales_tax").map(|s| self.books.natural_balance(s, None, Some(b))).unwrap_or(0);
        ui.horizontal(|ui| {
            stat_card(ui, 220.0, "Sales tax payable (ledger)", payable, &format!("as of {b}"), AMBER);
            stat_card(ui, 220.0, "Collected this fiscal year", rows.iter().map(|r| r.1).sum(), "", PLUM);
            stat_card(ui, 220.0, "Remitted this fiscal year", rows.iter().map(|r| r.2).sum(), "", TEAL);
        });
        card(ui, |ui| {
            section_title(ui, "By jurisdiction (fiscal year to date)");
            list_table(ui, "taxj", &[("Jurisdiction", 320.0, false), ("Collected", 120.0, true), ("Remitted", 120.0, true), ("Outstanding", 0.0, true)], rows.len(), 240.0, |i, c, ui| {
                let r = &rows[i];
                match c {
                    0 => {
                        ui.label(&r.0);
                    }
                    1 => amount(ui, r.1),
                    2 => amount(ui, r.2),
                    _ => amount(ui, r.3),
                }
            });
        });
        ui.add_space(8.0);
        let txs: Vec<TaxTransaction> = self.books.tax_txns().iter().rev().cloned().collect();
        let mut open = None;
        let books = &self.books;
        card(ui, |ui| {
            section_title(ui, "Tax transactions");
            list_table(ui, "taxt", &[("Date", 90.0, false), ("Direction", 190.0, false), ("Jurisdiction", 240.0, false), ("Source", 200.0, false), ("Taxable", 110.0, true), ("Tax", 110.0, true), ("", 0.0, false)], txs.len(), 360.0, |i, c, ui| {
                let t = &txs[i];
                match c {
                    0 => {
                        ui.label(t.date.to_string());
                    }
                    1 => {
                        ui.label(t.direction.name());
                    }
                    2 => {
                        ui.label(t.jurisdiction.and_then(|j| books.jurisdictions().get(j as usize - 1)).map(|j| j.name.clone()).unwrap_or_default());
                    }
                    3 => {
                        ui.label(&t.source);
                    }
                    4 => amount_opt(ui, t.taxable_amount),
                    5 => amount(ui, t.tax),
                    _ => {
                        if let Some(j) = t.je {
                            if ui.small_button("Entry").clicked() {
                                open = Some(j);
                            }
                        }
                    }
                }
            });
        });
        if open.is_some() {
            self.je_window = open;
        }
        ui.add_space(8.0);
        card(ui, |ui| {
            section_title(ui, "Not in this phase");
            muted(ui, "Payroll tax records arrive with payroll integration; income-tax estimates and filing stay with your CPA. The 1099 summary is under Reports.");
        });
    }

    pub(super) fn page_tax_rates(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Tax Rates & Jurisdictions", "Rates are versioned with effective dates. A new rate never rewrites old transactions.");
        let can = self.can(perm::TAX_MANAGE);
        ui.horizontal(|ui| {
            if primary(ui, can, "New rate version") {
                self.f.rate = Some((self.books.jurisdictions().first().map(|j| j.id), "State sales tax".into(), String::new(), self.today.to_string(), String::new()));
            }
            if ui.add_enabled(can, egui::Button::new("New jurisdiction")).clicked() {
                self.f.jur = Some((String::new(), "State".into()));
            }
        });
        let rates: Vec<TaxRate> = self.books.tax_rates().to_vec();
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, "rates", &[("Jurisdiction", 280.0, false), ("Name", 170.0, false), ("Rate", 80.0, true), ("Version", 70.0, true), ("Effective from", 110.0, false), ("Effective to", 110.0, false), ("Note", 0.0, false)], rates.len(), 360.0, |i, c, ui| {
                let r = &rates[i];
                match c {
                    0 => {
                        ui.label(books.jurisdictions().get(r.jurisdiction as usize - 1).map(|j| format!("{} ({})", j.name, j.level)).unwrap_or_default());
                    }
                    1 => {
                        ui.label(&r.name);
                    }
                    2 => {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(fmt_ppm_pct(r.rate_ppm)));
                    }
                    3 => {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(format!("v{}", r.version)));
                    }
                    4 => {
                        ui.label(r.effective_from.to_string());
                    }
                    5 => match r.effective_to {
                        Some(d) => {
                            ui.label(d.to_string());
                        }
                        None => pill(ui, "Current"),
                    },
                    _ => {
                        ui.label(RichText::new(&r.note).color(MUTED));
                    }
                }
            });
        });
        muted(ui, "Sample rates only. Your CPA should confirm where you have sales-tax nexus and the correct rates.");
    }

    pub(super) fn page_tax_payments(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Tax Payments", "Remitting sales tax posts Dr Sales Tax Payable / Cr Bank.");
        if self.f.tax_pay.is_none() {
            self.f.tax_pay = Some((self.books.jurisdictions().first().map(|j| j.id), self.today.to_string(), String::new(), self.books.try_sys("cash_checking")));
        }
        let (mut jur, mut date, mut amt, mut from) = self.f.tax_pay.take().unwrap();
        let mut go = false;
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Jurisdiction");
                let name = jur.and_then(|j| self.books.jurisdictions().get(j as usize - 1)).map(|j| j.name.clone()).unwrap_or("Choose…".into());
                egui::ComboBox::from_id_salt("tpj").width(260.0).selected_text(name).show_ui(ui, |ui| {
                    for j in self.books.jurisdictions() {
                        ui.selectable_value(&mut jur, Some(j.id), &j.name);
                    }
                });
                App::date_edit(ui, "Date", &mut date);
                ui.label("Amount");
                App::amount_edit(ui, &mut amt, 100.0);
                ui.label("From");
                let fins: Vec<Id> = self.books.fin_accounts().iter().map(|f| f.gl_account).collect();
                self.account_combo(ui, "tpf", &mut from, |a| fins.contains(&a.id));
                go = primary(ui, self.can(perm::TAX_MANAGE), "Record payment");
            });
        });
        if go {
            match (jur, Date::parse(&date), parse_amount(&amt, 2), from) {
                (Some(j), Some(d), Ok(a), Some(f)) => {
                    if self.run(ui.ctx(), "Tax payment posted.", |b, u| b.pay_sales_tax(u, j, d, a, f, "Return payment")).is_some() {
                        amt.clear();
                    }
                }
                _ => self.toast(ui.ctx(), "Fill in jurisdiction, date, amount and account.", false),
            }
        }
        self.f.tax_pay = Some((jur, date, amt, from));
        let ids: Vec<Id> = self.books.entries().iter().rev().filter(|e| e.status.in_ledger() && matches!(e.source, Source::TaxPayment(_))).map(|e| e.id).collect();
        let mut open = None;
        let books = &self.books;
        card(ui, |ui| {
            section_title(ui, "Payment history");
            list_table(ui, "tph", &[("Entry", 100.0, false), ("Date", 90.0, false), ("Description", 420.0, false), ("Amount", 0.0, true)], ids.len(), 300.0, |i, c, ui| {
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
                    _ => amount(ui, e.total_debits()),
                }
            });
        });
        if open.is_some() {
            self.je_window = open;
        }
    }

    pub(super) fn page_tax_export(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Tax Reports & Export", "A package of reports for your tax preparer. Exports are logged in the audit trail.");
        let today = self.today;
        let fy = self.books.fiscal_year_start(today);
        let year_end = fy.add_months(12).add_days(-1);
        card(ui, |ui| {
            ui.label(format!("Fiscal year {} – {}", fy, year_end));
            ui.add_space(4.0);
            let can = self.can(perm::REPORTS_EXPORT);
            ui.horizontal_wrapped(|ui| {
                let items: [(&str, u8); 7] = [("Profit & Loss", 0), ("Balance Sheet", 1), ("Trial Balance", 2), ("Sales tax liability", 3), ("Fixed asset register", 4), ("Depreciation (book & tax)", 5), ("1099 vendor summary", 6)];
                for (label, k) in items {
                    if ui.add_enabled(can, egui::Button::new(format!("{label} (Excel)"))).clicked() {
                        let r = match k {
                            0 => self.books.report_pnl(fy, today, Basis::Accrual, None),
                            1 => self.books.report_balance_sheet(today, None),
                            2 => self.books.report_trial_balance(today),
                            3 => self.books.report_tax_liability(fy, today),
                            4 => self.books.report_fixed_assets(today),
                            5 => self.books.report_depreciation_schedule(),
                            _ => self.books.report_1099(today.y),
                        };
                        self.export_report(ui.ctx(), &r, "xls");
                    }
                }
            });
            muted(ui, "Every export is a snapshot of posted entries at the time of export.");
        });
        ui.add_space(8.0);
        let r = self.books.report_1099(today.y);
        card(ui, |ui| {
            section_title(ui, &r.title);
            report_table(ui, &r, "t1099", 300.0);
        });
    }

    // ═══════════════ Budgets & forecasts ═══════════════

    pub(super) fn page_budgets(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Budgets", "Budgets are plans. They live in their own tables and never change the general ledger.");
        let can = self.can(perm::BUDGETS_MANAGE);
        ui.horizontal(|ui| {
            if primary(ui, can, "New budget") {
                self.f.budget_new = Some((format!("FY{} Operating Budget", self.today.y + 1), (self.today.y + 1).to_string(), "Company".into(), 1, "10".into()));
            }
            let name = self.books.budgets().iter().find(|b| b.id == self.rep.budget).map(|b| b.name.clone()).unwrap_or("Choose budget…".into());
            egui::ComboBox::from_id_salt("bsel").width(260.0).selected_text(name).show_ui(ui, |ui| {
                for b in self.books.budgets() {
                    ui.selectable_value(&mut self.rep.budget, b.id, &b.name);
                }
            });
            if ui.button("Budget vs. actual report").clicked() {
                self.go(Page::Report(Rep::BudgetVsActual));
            }
        });
        let Some(bud) = self.books.budgets().iter().find(|b| b.id == self.rep.budget).cloned() else {
            muted(ui, "No budget yet.");
            return;
        };
        muted(ui, format!("FY{} · {} · created from {} by {}", bud.fiscal_year, bud.department, bud.created_from, self.books.user_name(&bud.created_by)));
        let fy_start = Date::new(bud.fiscal_year - if self.books.settings().fiscal_year_start_month == 1 { 0 } else { 1 }, self.books.settings().fiscal_year_start_month, 1);
        let mut commit: Option<(Id, usize, Minor)> = None;
        card(ui, |ui| {
            egui::ScrollArea::both().max_height(560.0).show(ui, |ui| {
                egui::Grid::new("budg").striped(true).spacing([6.0, 3.0]).show(ui, |ui| {
                    ui.label(RichText::new("Account").strong());
                    for m in 0..12 {
                        ui.label(RichText::new(crate::date::MONTHS[(fy_start.add_months(m).m - 1) as usize]).strong().size(11.5));
                    }
                    ui.label(RichText::new("Total").strong());
                    ui.end_row();
                    for l in &bud.lines {
                        ui.allocate_ui_with_layout(Vec2::new(200.0, 18.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_width(200.0);
                            ui.add(egui::Label::new(self.books.account_label(l.account)).truncate());
                        });
                        for m in 0..12 {
                            let key = (l.account, m);
                            let s = self.f.budget_cells.entry(key).or_insert_with(|| {
                                let t = fmt_amount(l.months[m], 2).replace(',', "");
                                t.strip_suffix(".00").map(|x| x.to_string()).unwrap_or(t)
                            });
                            let r = ui.add_enabled(can, egui::TextEdit::singleline(s).desired_width(64.0).font(egui::TextStyle::Body).align(Align2::RIGHT_CENTER));
                            if r.lost_focus() {
                                if let Ok(v) = parse_amount(s, 2) {
                                    if v != l.months[m] {
                                        commit = Some((l.account, m, v));
                                    }
                                }
                            }
                        }
                        amount(ui, l.months.iter().sum());
                        ui.end_row();
                    }
                });
            });
        });
        if let Some((a, m, v)) = commit {
            let id = bud.id;
            self.run(ui.ctx(), "Budget updated (ledger untouched).", |b, u| b.set_budget_cell(u, id, a, m, v));
        }
    }

    pub(super) fn page_forecasts(&mut self, ui: &mut Ui) {
        self.page_header(ui, "Forecasts & Scenarios", "Projections from the last three months of actual results. Estimates only — clearly separate from booked numbers.");
        let can = self.can(perm::BUDGETS_MANAGE);
        let scen: Vec<Scenario> = self.books.scenarios().to_vec();
        if !scen.iter().any(|s| s.id == self.f.scenario_sel) && !scen.is_empty() {
            self.f.scenario_sel = scen[0].id;
        }
        ui.horizontal(|ui| {
            for s in &scen {
                ui.selectable_value(&mut self.f.scenario_sel, s.id, &s.name);
            }
            if ui.add_enabled(can, egui::Button::new("New scenario")).clicked() {
                self.f.scenario = Some(("New scenario".into(), "3".into(), "2".into(), "0".into(), String::new()));
            }
        });
        let Some(s) = scen.iter().find(|s| s.id == self.f.scenario_sel).cloned() else {
            muted(ui, "No scenarios yet.");
            return;
        };
        let d = self.dash_data();
        let last3: Vec<&crate::reports::MonthPoint> = d.months.iter().rev().skip(1).take(3).collect();
        let n = last3.len().max(1) as i64;
        let base_rev = last3.iter().map(|m| m.revenue).sum::<Minor>() / n;
        let base_exp = last3.iter().map(|m| m.expenses).sum::<Minor>() / n;
        let mut cash = d.cash + s.one_time_cash;
        let (mut rev, mut exp) = (base_rev, base_exp);
        let mut rows = vec![];
        let start = self.today.month_start().add_months(1);
        let mut zero_month = None;
        for i in 0..12 {
            rev += apply_rate_ppm(rev, s.revenue_growth_ppm);
            exp += apply_rate_ppm(exp, s.expense_growth_ppm);
            cash += rev - exp;
            if cash < 0 && zero_month.is_none() {
                zero_month = Some(start.add_months(i));
            }
            rows.push((start.add_months(i), rev, exp, cash));
        }
        ui.horizontal(|ui| {
            stat_card(ui, 210.0, "Starting cash", d.cash, &format!("+ {} one-time", usd(s.one_time_cash)), TEAL);
            stat_card(ui, 210.0, "Base monthly revenue", base_rev, "avg of last 3 full months", PLUM);
            stat_card(ui, 210.0, "Base monthly spend", base_exp, "avg of last 3 full months", CORAL);
            stat_card(ui, 210.0, "Cash in 12 months", rows.last().map(|r| r.3).unwrap_or(0), &zero_month.map(|m| format!("runs out {}", m.month_label())).unwrap_or("stays positive".into()), if zero_month.is_some() { RED } else { TEAL });
        });
        card(ui, |ui| {
            section_title(ui, &format!("{} — revenue +{} / costs +{} per month", s.name, fmt_ppm_pct(s.revenue_growth_ppm), fmt_ppm_pct(s.expense_growth_ppm)));
            muted(ui, s.notes.clone());
            let labels: Vec<String> = d.months.iter().map(|m| m.month.month_label()).chain(rows.iter().map(|r| r.0.month_label())).collect();
            let actual_n = d.months.len();
            let cash_series: Vec<f32> = d.months.iter().map(|m| to_display_f32(m.cash_end, 2)).chain(rows.iter().map(|r| to_display_f32(r.3, 2))).collect();
            let rev_series: Vec<f32> = d.months.iter().map(|m| to_display_f32(m.revenue, 2)).chain(rows.iter().map(|r| to_display_f32(r.1, 2))).collect();
            line_chart(ui, &labels, &[("Cash (actual, then projected)", TEAL, cash_series), ("Revenue", PLUM, rev_series)], 220.0, Some(actual_n.saturating_sub(1)));
            muted(ui, "Dashed lines are projections.");
        });
        ui.add_space(8.0);
        card(ui, |ui| {
            list_table(ui, "fc", &[("Month", 110.0, false), ("Revenue", 130.0, true), ("Spend", 130.0, true), ("Net", 130.0, true), ("Ending cash", 0.0, true)], rows.len(), 400.0, |i, c, ui| {
                let r = &rows[i];
                match c {
                    0 => {
                        ui.label(r.0.month_label());
                    }
                    1 => amount(ui, r.1),
                    2 => amount(ui, r.2),
                    3 => amount(ui, r.1 - r.2),
                    _ => amount(ui, r.3),
                }
            });
        });
    }

    // ═══════════════ Documents ═══════════════

    pub(super) fn page_documents(&mut self, ui: &mut Ui, f: DocF) {
        let (title, cat): (&str, Option<&str>) = match f {
            DocF::All => ("Financial Documents", None),
            DocF::Receipts => ("Receipts", Some("Receipt")),
            DocF::VendorInvoices => ("Vendor Invoices", Some("Vendor invoice")),
            DocF::CustomerInvoices => ("Customer Invoices", Some("Customer invoice")),
            DocF::BankStatements => ("Bank Statements", Some("Bank statement")),
            DocF::Tax => ("Tax Documents", Some("Tax document")),
            DocF::Contracts => ("Contracts", Some("Contract")),
            DocF::Attachments => ("Financial Attachments", Some("Attachment")),
            DocF::Archive => ("Document Archive", None),
        };
        self.page_header(ui, title, &format!("Allowed: PDF, JPG, PNG, CSV, XLSX, DOCX. Kept for {} years. Every view is logged.", self.books.settings().document_retention_years));
        if primary(ui, self.can(perm::DOCUMENTS_MANAGE), "Upload document") {
            self.f.upload_open = true;
            if let Some(c) = cat {
                self.f.upload_category = c.to_string();
            }
        }
        let mut docs: Vec<FinancialDocument> = self.books.documents().iter().filter(|d| cat.is_none_or(|c| d.category == c)).cloned().collect();
        if f == DocF::Archive {
            docs.sort_by_key(|d| d.uploaded);
        } else {
            docs.reverse();
        }
        let mut open_doc = None;
        let mut open_je = None;
        let books = &self.books;
        card(ui, |ui| {
            list_table(ui, ("docs", format!("{f:?}")), &[("File", 280.0, false), ("Type", 50.0, false), ("Category", 120.0, false), ("Linked to", 200.0, false), ("Uploaded", 200.0, false), ("Size", 70.0, true), ("Retention", 110.0, false), ("", 0.0, false)], docs.len(), 560.0, |i, c, ui| {
                let d = &docs[i];
                match c {
                    0 => {
                        ui.label(RichText::new(&d.file_name).strong()).on_hover_text(&d.notes);
                    }
                    1 => {
                        ui.label(&d.file_type);
                    }
                    2 => {
                        ui.label(&d.category);
                    }
                    3 => {
                        let mut parts = vec![];
                        if let Some(v) = d.vendor {
                            parts.push(books.vendors().get(v as usize - 1).map(|v| v.name.clone()).unwrap_or_default());
                        }
                        if let Some(cu) = d.customer {
                            parts.push(books.customers().get(cu as usize - 1).map(|c| c.name.clone()).unwrap_or_default());
                        }
                        ui.label(parts.join(", "));
                        if let Some(t) = d.transaction {
                            if ui.small_button(books.entry(t).map(|e| e.number.clone()).unwrap_or_default()).clicked() {
                                open_je = Some(t);
                            }
                        }
                    }
                    4 => {
                        ui.label(format!("{} · {}", crate::date::fmt_ts(d.uploaded), books.user_name(&d.uploaded_by)));
                    }
                    5 => {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(format!("{} KB", d.size.div_ceil(1024))));
                    }
                    6 => {
                        ui.label(RichText::new(&d.retention).color(MUTED));
                    }
                    _ => {
                        if ui.small_button("Open").clicked() {
                            open_doc = Some(d.id);
                        }
                    }
                }
            });
            if docs.is_empty() {
                muted(ui, "No documents here yet.");
            }
        });
        if open_je.is_some() {
            self.je_window = open_je;
        }
        if let Some(id) = open_doc {
            let ctx = ui.ctx().clone();
            if self.run(&ctx, "", |b, u| b.log_document_access(u, id)).is_some() {
                let d = self.books.documents().iter().find(|d| d.id == id).cloned().unwrap();
                if d.stored_as.is_empty() {
                    self.toast(&ctx, "Sample record only — this demo document has no file attached. The view was still logged.", true);
                } else if self.remote.is_some() {
                    ctx.open_url(egui::OpenUrl::new_tab(format!("api/documents/{}", d.stored_as)));
                } else {
                    let p = storage::document_path(&self.data_dir, &d.stored_as);
                    let opener = if cfg!(target_os = "macos") { "open" } else if cfg!(target_os = "windows") { "explorer" } else { "xdg-open" };
                    match std::process::Command::new(opener).arg(&p).spawn() {
                        Ok(_) => self.toast(&ctx, format!("Opened {} (view logged).", d.file_name), true),
                        Err(_) => self.toast(&ctx, format!("Stored at {}", p.display()), true),
                    }
                }
            }
        }
    }

    fn upload_window(&mut self, ctx: &egui::Context) {
        if !self.f.upload_open {
            return;
        }
        let mut open = true;
        let mut go = false;
        if self.f.upload_category.is_empty() {
            self.f.upload_category = "Receipt".into();
        }
        egui::Window::new("Upload financial document").open(&mut open).collapsible(false).default_width(560.0).show(ctx, |ui| {
            egui::Grid::new("upl").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("File");
                if self.remote.is_some() {
                    ui.horizontal(|ui| {
                        ui.label(if self.f.upload_bytes.is_some() { self.f.upload_path.clone() } else { "No file chosen".into() });
                        if ui.button("Choose file…").clicked() {
                            self.pick(ui.ctx(), super::remote::Pick::Document, ".pdf,.jpg,.jpeg,.png,.csv,.xlsx,.docx,.ofx,.qfx,.txt");
                        }
                    });
                } else {
                    ui.add(egui::TextEdit::singleline(&mut self.f.upload_path).hint_text("Drop a file on the window, or type its full path").desired_width(380.0));
                }
                ui.end_row();
                ui.label("Category");
                egui::ComboBox::from_id_salt("uplc").selected_text(self.f.upload_category.clone()).show_ui(ui, |ui| {
                    for c in DOC_CATEGORIES {
                        ui.selectable_value(&mut self.f.upload_category, c.to_string(), c);
                    }
                });
                ui.end_row();
                ui.label("Attach to entry #");
                ui.add(egui::TextEdit::singleline(&mut self.f.upload_txn).hint_text("e.g. JE-000123 (optional)").desired_width(160.0));
                ui.end_row();
                ui.label("Notes");
                ui.add(egui::TextEdit::singleline(&mut self.f.upload_notes).desired_width(380.0));
                ui.end_row();
            });
            muted(ui, "A copy is stored in the app's private data folder with a fingerprint, so later changes to the original don't affect the record.");
            go = primary_button(ui, "Upload").clicked();
        });
        if !open {
            self.f.upload_open = false;
        }
        if go && self.remote.is_some() {
            let Some((name, bytes)) = self.f.upload_bytes.clone() else {
                self.toast(ctx, "Choose a file first.", false);
                return;
            };
            if !self.can(perm::DOCUMENTS_MANAGE) {
                self.toast(ctx, "Your role can't upload documents.", false);
                return;
            }
            let q = self.f.upload_txn.trim().to_string();
            let txn = if q.is_empty() { None } else { self.books.entries().iter().find(|e| e.number.eq_ignore_ascii_case(&q) || e.id.to_string() == q).map(|e| e.id) };
            if !q.is_empty() && txn.is_none() {
                self.toast(ctx, "No journal entry with that number.", false);
                return;
            }
            let (cat, notes) = (self.f.upload_category.clone(), self.f.upload_notes.clone());
            self.upload_to_server(name, bytes, cat, notes, txn, ctx);
            self.toast(ctx, "Uploading…", true);
            return;
        }
        if go {
            if !self.persist {
                self.toast(ctx, "Preview mode: uploads are disabled.", false);
                return;
            }
            let src = PathBuf::from(self.f.upload_path.trim());
            let name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let txn = {
                let q = self.f.upload_txn.trim();
                if q.is_empty() { None } else { self.books.entries().iter().find(|e| e.number.eq_ignore_ascii_case(q) || e.id.to_string() == q).map(|e| e.id) }
            };
            if !self.f.upload_txn.trim().is_empty() && txn.is_none() {
                self.toast(ctx, "No journal entry with that number.", false);
                return;
            }
            let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
            if !["pdf", "jpg", "jpeg", "png", "csv", "xlsx", "docx", "ofx", "qfx", "txt"].contains(&ext.as_str()) {
                self.toast(ctx, format!("'.{ext}' files aren't accepted. Allowed: PDF, JPG, PNG, CSV, XLSX, DOCX."), false);
                return;
            }
            match storage::store_document(&self.data_dir, &src) {
                Ok((stored, size, fp)) => {
                    let (cat, notes) = (self.f.upload_category.clone(), self.f.upload_notes.clone());
                    if self.run(ctx, "Document uploaded.", |b, u| b.register_document(u, &name, size, fp, &stored, &cat, None, None, txn, &notes)).is_some() {
                        self.f.upload_open = false;
                        self.f.upload_path.clear();
                        self.f.upload_notes.clear();
                        self.f.upload_txn.clear();
                    }
                }
                Err(e) => self.toast(ctx, e, false),
            }
        }
    }

    // ═══════════════ Settings ═══════════════

    pub(super) fn page_settings(&mut self, ui: &mut Ui, s: SetF) {
        let title = match s {
            SetF::Company => "Company Accounting Profile",
            SetF::Fiscal => "Fiscal Year, Method & Currency",
            SetF::Numbering => "Invoices & Numbering",
            SetF::Workflows => "Approval Workflows",
            SetF::Integrations => "Payment & Bank Integrations",
            SetF::Permissions => "Accounting Permissions",
            SetF::Notifications => "Notifications & Retention",
            SetF::Data => "Data, Backups & Restore",
            SetF::Review => "CPA Review Requests",
        };
        self.page_header(ui, title, "");
        let can = self.can(perm::SETTINGS_MANAGE);
        if self.f.settings.is_none() {
            self.f.settings = Some(self.books.settings().clone());
        }
        if self.f.company.is_none() {
            self.f.company = Some(self.books.company().clone());
        }
        let mut save_settings = false;
        match s {
            SetF::Company => {
                let mut save = false;
                let c = self.f.company.as_mut().unwrap();
                card(ui, |ui| {
                    egui::Grid::new("co").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                        ui.label("Legal name");
                        ui.add_enabled(can, egui::TextEdit::singleline(&mut c.legal_name).desired_width(360.0));
                        ui.end_row();
                        ui.label("Entity type");
                        ui.add_enabled(can, egui::TextEdit::singleline(&mut c.entity_type).desired_width(360.0));
                        ui.end_row();
                        ui.label("EIN (masked)");
                        ui.add_enabled(can, egui::TextEdit::singleline(&mut c.ein_masked).desired_width(160.0));
                        ui.end_row();
                        ui.label("State of incorporation");
                        ui.add_enabled(can, egui::TextEdit::singleline(&mut c.state_of_incorporation).desired_width(160.0));
                        ui.end_row();
                        ui.label("Address");
                        ui.add_enabled(can, egui::TextEdit::singleline(&mut c.address).desired_width(360.0));
                        ui.end_row();
                    });
                    save = primary(ui, can, "Save profile");
                });
                if save {
                    let c = self.f.company.clone().unwrap();
                    self.run(ui.ctx(), "Company profile saved.", |b, u| b.update_company(u, c));
                }
            }
            SetF::Fiscal => {
                let locked = !self.books.entries().is_empty();
                let st = self.f.settings.as_mut().unwrap();
                card(ui, |ui| {
                    egui::Grid::new("fis").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                        ui.label("Fiscal year starts in");
                        ui.add_enabled_ui(can && !locked, |ui| {
                            egui::ComboBox::from_id_salt("fym").selected_text(crate::date::MONTHS_LONG[st.fiscal_year_start_month as usize - 1]).show_ui(ui, |ui| {
                                for m in 1..=12u32 {
                                    ui.selectable_value(&mut st.fiscal_year_start_month, m, crate::date::MONTHS_LONG[m as usize - 1]);
                                }
                            });
                        });
                        ui.end_row();
                        ui.label("Books are kept on");
                        ui.horizontal(|ui| {
                            ui.add_enabled_ui(can, |ui| {
                                ui.selectable_value(&mut st.accounting_method, Basis::Accrual, "Accrual basis");
                                ui.selectable_value(&mut st.accounting_method, Basis::Cash, "Cash basis");
                            });
                        });
                        ui.end_row();
                        ui.label("Base currency");
                        ui.label(format!("{} (multi-currency is a later phase; every entry stores currency and rate already)", st.base_currency));
                        ui.end_row();
                        ui.label("Runway burn method");
                        ui.add_enabled_ui(can, |ui| {
                            egui::ComboBox::from_id_salt("burn").selected_text(st.burn_method.name()).show_ui(ui, |ui| {
                                for b in [BurnMethod::Last3MonthsAverage, BurnMethod::Last6MonthsAverage, BurnMethod::LastMonth] {
                                    ui.selectable_value(&mut st.burn_method, b, b.name());
                                }
                            });
                        });
                        ui.end_row();
                    });
                    if locked {
                        muted(ui, "The fiscal year start is locked because entries exist. Changing it needs your CPA (short-period return).");
                    }
                    muted(ui, "Accrual and cash-basis reports are both always available; this sets the default basis.");
                    save_settings = primary(ui, can, "Save changes…");
                });
            }
            SetF::Numbering => {
                let st = self.f.settings.as_mut().unwrap();
                card(ui, |ui| {
                    egui::Grid::new("num").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                        for (l, v) in [("Journal entry prefix", &mut st.je_prefix), ("Invoice prefix", &mut st.invoice_prefix), ("Bill prefix", &mut st.bill_prefix), ("Credit note prefix", &mut st.credit_note_prefix)] {
                            ui.label(l);
                            ui.add_enabled(can, egui::TextEdit::singleline(v).desired_width(100.0));
                            ui.end_row();
                        }
                        ui.label("Default invoice terms (days)");
                        ui.add_enabled(can, egui::DragValue::new(&mut st.default_invoice_terms).range(0..=120));
                        ui.end_row();
                    });
                    muted(ui, "Numbers are sequential and never reused; a prefix change applies to new documents only.");
                    save_settings = primary(ui, can, "Save changes…");
                });
            }
            SetF::Workflows => {
                let st = self.f.settings.as_mut().unwrap();
                card(ui, |ui| {
                    egui::Grid::new("wf").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                        let money_row = |ui: &mut Ui, l: &str, v: &mut Minor| {
                            ui.label(l);
                            let mut s = fmt_amount(*v, 2).replace(',', "");
                            if ui.add_enabled(can, egui::TextEdit::singleline(&mut s).desired_width(120.0)).changed() {
                                if let Ok(x) = parse_amount(&s, 2) {
                                    *v = x;
                                }
                            }
                            ui.end_row();
                        };
                        money_row(ui, "Journal entries need approval at or above", &mut st.je_approval_threshold);
                        money_row(ui, "Expenses need approval at or above", &mut st.expense_approval_threshold);
                        money_row(ui, "Invoices need approval at or above", &mut st.invoice_approval_threshold);
                        money_row(ui, "1099 reporting threshold", &mut st.form_1099_threshold);
                        ui.label("Separation of duties");
                        ui.add_enabled(can, egui::Checkbox::new(&mut st.separation_of_duties, "Creators can't approve their own items"));
                        ui.end_row();
                        ui.label("Manual journal entries");
                        ui.add_enabled(can, egui::Checkbox::new(&mut st.require_docs_for_manual_je, "Require a supporting document before posting"));
                        ui.end_row();
                    });
                    muted(ui, "These are sensible defaults, not accounting advice — confirm thresholds with your CPA.");
                    save_settings = primary(ui, can, "Save changes…");
                });
            }
            SetF::Integrations => {
                let st = self.f.settings.as_mut().unwrap();
                let cons: Vec<Connector> = self.books.connectors().to_vec();
                card(ui, |ui| {
                    section_title(ui, "Connectors");
                    list_table(ui, "cons", &[("Connector", 200.0, false), ("Kind", 180.0, false), ("Status", 240.0, false), ("Signing secret", 0.0, false)], cons.len(), 200.0, |i, c, ui| {
                        let x = &cons[i];
                        match c {
                            0 => {
                                ui.label(RichText::new(&x.name).strong());
                            }
                            1 => {
                                ui.label(&x.kind);
                            }
                            2 => pill(ui, &x.status),
                            _ => {
                                ui.label(RichText::new(&x.secret_fingerprint).monospace());
                            }
                        }
                    });
                    muted(ui, "Secrets are shown masked. Real keys belong in a secret store; this prototype uses demo secrets to verify signatures.");
                    ui.add_space(6.0);
                    ui.add_enabled(can, egui::Checkbox::new(&mut st.shop_principal, "The shop sells as principal (book gross revenue; uncheck if acting as agent — ask your CPA)"));
                    save_settings = primary(ui, can, "Save changes…");
                });
                ui.add_space(8.0);
                card(ui, |ui| {
                    section_title(ui, "Bank connections");
                    muted(ui, "Statement import (CSV / OFX / QFX) is live. Direct bank feeds through an aggregator are a later phase.");
                });
            }
            SetF::Permissions => self.permissions_page(ui),
            SetF::Notifications => {
                let st = self.f.settings.as_mut().unwrap();
                card(ui, |ui| {
                    ui.add_enabled(can, egui::Checkbox::new(&mut st.notify_pending_approvals, "Notify approvers when something is waiting"));
                    ui.add_enabled(can, egui::Checkbox::new(&mut st.notify_overdue, "Notify about overdue invoices and bills"));
                    ui.horizontal(|ui| {
                        ui.label("Keep audit records for");
                        ui.add_enabled(can, egui::DragValue::new(&mut st.audit_retention_years).range(7..=30));
                        ui.label("years");
                    });
                    ui.horizontal(|ui| {
                        ui.label("Keep financial documents for");
                        ui.add_enabled(can, egui::DragValue::new(&mut st.document_retention_years).range(3..=30));
                        ui.label("years");
                    });
                    muted(ui, "Notifications appear inside the app under Alerts. Email delivery is a later phase.");
                    save_settings = primary(ui, can, "Save changes…");
                });
            }
            SetF::Data => self.data_page(ui),
            SetF::Review => self.review_page(ui),
        }
        if save_settings {
            let st = self.f.settings.clone().unwrap();
            self.ask("Save accounting settings?", "Settings changes are recorded in the audit log with before/after values.", Some("Reason (required)"), false, Pending::SaveSettings(Box::new(st)));
            self.f.settings = None;
        }
    }

    fn permissions_page(&mut self, ui: &mut Ui) {
        let users: Vec<User> = self.books.users().iter().filter(|u| u.id != "system").cloned().collect();
        let can = self.can(perm::PERMISSIONS_MANAGE);
        let mut change: Option<(String, Role)> = None;
        card(ui, |ui| {
            section_title(ui, "People");
            egui::Grid::new("people").num_columns(3).spacing([16.0, 4.0]).show(ui, |ui| {
            for u in &users {
                {
                    ui.label(RichText::new(&u.name).strong());
                    let mut r = u.role;
                    ui.add_enabled_ui(can && u.id != self.user, |ui| {
                        egui::ComboBox::from_id_salt(("role", &u.id)).width(200.0).selected_text(r.name()).show_ui(ui, |ui| {
                            for role in Role::ALL {
                                ui.selectable_value(&mut r, role, role.name());
                            }
                        });
                    });
                    if r != u.role {
                        change = Some((u.id.clone(), r));
                    }
                    match &u.delegate_to {
                        Some(d) => muted(ui, format!("delegates approvals to {}", self.books.user_name(d))),
                        None => {
                            ui.label("");
                        }
                    }
                    ui.end_row();
                }
            }
            });
            muted(ui, "Nobody can change their own role. Every change is audited.");
        });
        if let Some((u, r)) = change {
            let name = self.books.user_name(&u);
            self.ask(&format!("Make {name} a {}?", r.name()), "Their permissions change immediately.", Some("Reason (required)"), false, Pending::ChangeRole(u, r));
        }
        ui.add_space(8.0);
        let perms: Vec<&str> = perm::ALL.to_vec();
        card(ui, |ui| {
            section_title(ui, "Permission matrix");
            egui::ScrollArea::both().max_height(520.0).show(ui, |ui| {
                egui::Grid::new("pm").striped(true).spacing([10.0, 3.0]).show(ui, |ui| {
                    ui.label(RichText::new("Permission").strong());
                    for r in Role::ALL {
                        ui.label(RichText::new(r.name()).strong().size(11.5));
                    }
                    ui.end_row();
                    for p in &perms {
                        ui.label(RichText::new(*p).monospace().size(12.0));
                        for r in Role::ALL {
                            if r.has(p) {
                                ui.label(RichText::new("✔").color(TEAL));
                            } else {
                                ui.label(RichText::new("·").color(MUTED));
                            }
                        }
                        ui.end_row();
                    }
                });
            });
        });
    }

    fn data_page_web(&mut self, ui: &mut Ui) {
        let can = self.can(perm::SETTINGS_MANAGE);
        let ctx = ui.ctx().clone();
        self.request_backups(&ctx);
        let mut backup = false;
        let mut download = false;
        card(ui, |ui| {
            section_title(ui, "Where your books live");
            ui.label("On the BooksCraft server. Every change is saved there automatically, and the server checks that history isn't rewritten before accepting it.");
            if let Some(r) = &self.remote {
                muted(ui, format!("Sign-in: {}{}", match r.auth.as_str() { "basic" => "BooksCraft passwords", "proxy" => "your platform account", _ => "off (demo mode — anyone with the address can use it)" }, r.signed_in.as_ref().map(|u| format!(" · you are {}", self.books.user_name(u))).unwrap_or_default()));
            }
            if let Some(e) = &self.save_error {
                ui.label(RichText::new(format!("Last save failed: {e}")).color(RED));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                backup = ui.add_enabled(can, egui::Button::new("Back up now")).clicked();
                download = ui.add_enabled(self.can(perm::REPORTS_EXPORT), egui::Button::new("Download a copy of the books (JSON)")).clicked();
            });
        });
        ui.add_space(8.0);
        let list = self.remote.as_ref().and_then(|r| r.backups.clone()).unwrap_or_default();
        card(ui, |ui| {
            section_title(ui, "Backups on the server");
            muted(ui, "The server also keeps one automatic backup per day, taken before the first change of the day.");
            for b in list.iter().take(20) {
                ui.label(RichText::new(b).monospace());
            }
            if list.is_empty() {
                muted(ui, "No backups yet.");
            }
            ui.add_space(4.0);
            muted(ui, "To restore one, the server administrator runs: bookscraft-server --restore /data/backups/<file> (see DEPLOY.md).");
        });
        if backup {
            self.backup_on_server(&ctx);
        }
        if download {
            let user = self.user.clone();
            let _ = self.books.record_export(&user, "Books (full JSON copy)", "json");
            let bytes = serde_json::to_vec_pretty(&self.books).unwrap_or_default();
            let name = format!("bookscraft-books-{}.json", self.today);
            self.save_export_file(&ctx, &name, bytes, "application/json");
        }
    }

    fn data_page(&mut self, ui: &mut Ui) {
        if self.remote.is_some() {
            return self.data_page_web(ui);
        }
        let can = self.can(perm::SETTINGS_MANAGE);
        let mut act: Option<Pending> = None;
        card(ui, |ui| {
            section_title(ui, "Where your books live");
            ui.label(RichText::new(self.data_dir.display().to_string()).monospace());
            muted(ui, if self.persist { "Saved automatically after every change (written to a temporary file, then swapped in, so a crash can't leave half-written books)." } else { "Preview mode: nothing is saved." });
            if let Some(e) = &self.save_error {
                ui.label(RichText::new(format!("Last save failed: {e}")).color(RED));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(self.persist, egui::Button::new("Back up now")).clicked() {
                    match storage::backup(&self.books, &self.data_dir) {
                        Ok(p) => self.toast(ui.ctx(), format!("Backup written: {}", p.display()), true),
                        Err(e) => self.toast(ui.ctx(), e, false),
                    }
                }
                if ui.add_enabled(can, egui::Button::new("Start fresh books…")).clicked() {
                    act = Some(Pending::FreshBooks);
                }
            });
        });
        ui.add_space(8.0);
        let backups = if self.persist { storage::list_backups(&self.data_dir) } else { vec![] };
        card(ui, |ui| {
            section_title(ui, "Backups");
            for b in backups.iter().rev().take(20) {
                ui.horizontal(|ui| {
                    ui.label(b.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
                    if ui.add_enabled(can, egui::Button::new("Restore…").small()).clicked() {
                        act = Some(Pending::Restore(b.clone()));
                    }
                });
            }
            if backups.is_empty() {
                muted(ui, "No backups yet.");
            }
        });
        match act {
            Some(Pending::FreshBooks) => self.ask("Start fresh books?", "Replaces the demo data with an empty company using the default chart of accounts. Your current books are backed up first.", None, true, Pending::FreshBooks),
            Some(Pending::Restore(p)) => self.ask("Restore this backup?", "The backup is checked for integrity first. Your current books are backed up before being replaced.", None, true, Pending::Restore(p)),
            _ => {}
        }
    }

    fn review_page(&mut self, ui: &mut Ui) {
        let can_req = self.can(perm::REVIEW_REQUEST) || self.can(perm::JOURNAL_CREATE);
        let is_auditor = self.books.user(&self.user).is_some_and(|u| u.role == Role::Auditor);
        card(ui, |ui| {
            section_title(ui, "Ask your CPA to review something");
            ui.horizontal(|ui| {
                ui.label("Subject");
                ui.add(egui::TextEdit::singleline(&mut self.f.review.0).desired_width(320.0));
            });
            ui.horizontal(|ui| {
                ui.label("Details");
                ui.add(egui::TextEdit::singleline(&mut self.f.review.1).desired_width(520.0).hint_text("e.g. please confirm the deferred revenue treatment for annual plans"));
            });
            if primary(ui, can_req, "Send review request") {
                let (s, d) = self.f.review.clone();
                if self.run(ui.ctx(), "Review request sent to the CPA / Auditor.", |b, u| b.add_review_request(u, &s, &d, None)).is_some() {
                    self.f.review = Default::default();
                }
            }
        });
        ui.add_space(8.0);
        let reqs: Vec<ReviewRequest> = self.books.reviews().iter().rev().cloned().collect();
        let mut respond: Option<(Id, String)> = None;
        for r in &reqs {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    pill(ui, &r.status);
                    ui.label(RichText::new(&r.subject).strong());
                    muted(ui, format!("{} · {}", self.books.user_name(&r.by), crate::date::fmt_ts(r.ts)));
                });
                ui.label(&r.detail);
                if !r.response.is_empty() {
                    ui.label(RichText::new(format!("CPA: {}", r.response)).color(TEAL));
                }
                if r.status == "Open" && is_auditor {
                    let s = self.f.review_resp.entry(r.id).or_default();
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(s).desired_width(480.0).hint_text("Your response"));
                        if ui.button("Respond & close").clicked() {
                            respond = Some((r.id, s.clone()));
                        }
                    });
                }
            });
            ui.add_space(6.0);
        }
        if reqs.is_empty() {
            muted(ui, "No review requests yet.");
        }
        if !is_auditor {
            muted(ui, "Switch to the CPA / Auditor user (top right) to answer requests. The auditor role can read everything but can't change the books.");
        }
        if let Some((id, text)) = respond {
            self.run(ui.ctx(), "Response recorded.", |b, u| b.respond_review(u, id, &text));
        }
    }

    // ═══════════════ windows ═══════════════

    pub(super) fn more_windows(&mut self, ctx: &egui::Context) {
        self.upload_window(ctx);
        if let Some(mut f) = self.f.asset.take() {
            let mut open = true;
            let mut go = false;
            egui::Window::new("Add fixed asset").open(&mut open).collapsible(false).default_width(560.0).show(ctx, |ui| {
                egui::Grid::new("af").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Tag");
                    ui.text_edit_singleline(&mut f.tag);
                    ui.end_row();
                    ui.label("Name");
                    ui.text_edit_singleline(&mut f.name);
                    ui.end_row();
                    ui.label("Category");
                    ui.text_edit_singleline(&mut f.category);
                    ui.end_row();
                    ui.label("Intangible");
                    ui.checkbox(&mut f.intangible, "Amortize instead of depreciate");
                    ui.end_row();
                    ui.label("Acquired");
                    ui.add(egui::TextEdit::singleline(&mut f.acquired).desired_width(100.0));
                    ui.end_row();
                    ui.label("Cost");
                    App::amount_edit(ui, &mut f.cost, 110.0);
                    ui.end_row();
                    ui.label("Salvage value");
                    App::amount_edit(ui, &mut f.salvage, 110.0);
                    ui.end_row();
                    ui.label("Useful life (months)");
                    ui.add(egui::TextEdit::singleline(&mut f.life).desired_width(60.0));
                    ui.end_row();
                    ui.label("Book method");
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut f.method, 0, "Straight-line");
                        if !f.intangible {
                            ui.selectable_value(&mut f.method, 1, "Declining balance");
                            if f.method == 1 {
                                ui.add(egui::TextEdit::singleline(&mut f.db_pct).desired_width(36.0));
                                ui.label("% per year");
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Tax method");
                    egui::ComboBox::from_id_salt("aftm").width(260.0).selected_text(f.tax_method.name()).show_ui(ui, |ui| {
                        for t in [TaxDepMethod::Macrs5YearHalfYear, TaxDepMethod::Macrs7YearHalfYear, TaxDepMethod::Section179, TaxDepMethod::SameAsBook] {
                            ui.selectable_value(&mut f.tax_method, t, t.name());
                        }
                    });
                    ui.end_row();
                    ui.label("Paid from");
                    let text = f.paid_from.map(|p| self.books.account_label(p)).unwrap_or("Already on the books (no payment entry)".into());
                    egui::ComboBox::from_id_salt("afp").width(300.0).selected_text(text).show_ui(ui, |ui| {
                        ui.selectable_value(&mut f.paid_from, None, "Already on the books (no payment entry)");
                        let fins: Vec<Id> = self.books.fin_accounts().iter().map(|x| x.gl_account).chain(self.books.try_sys("ap")).collect();
                        for a in self.books.accounts().iter().filter(|a| fins.contains(&a.id)) {
                            ui.selectable_value(&mut f.paid_from, Some(a.id), format!("{} {}", a.number, a.name));
                        }
                    });
                    ui.end_row();
                });
                muted(ui, "Tax treatment is a records-only choice; confirm it with your tax preparer.");
                go = primary_button(ui, "Add asset").clicked();
            });
            let mut keep = open;
            if go {
                match (Date::parse(&f.acquired), parse_amount(&f.cost, 2), parse_amount(&f.salvage, 2), f.life.trim().parse::<u32>()) {
                    (Some(d), Ok(cost), Ok(salv), Ok(life)) => {
                        let a = NewAsset {
                            tag: f.tag.clone(),
                            name: f.name.clone(),
                            category: f.category.clone(),
                            acquired: d,
                            cost,
                            salvage: salv,
                            life_months: life,
                            method: if f.method == 1 && !f.intangible { DepMethod::DecliningBalance(f.db_pct.trim().parse().unwrap_or(20)) } else { DepMethod::StraightLine },
                            tax_method: f.tax_method,
                            intangible: f.intangible,
                            paid_from: f.paid_from,
                        };
                        if self.run(ctx, "Asset added.", |b, u| b.add_asset(u, a)).is_some() {
                            keep = false;
                        }
                    }
                    _ => self.toast(ctx, "Check the date, cost, salvage and life.", false),
                }
            }
            if keep {
                self.f.asset = Some(f);
            }
        }
        if let Some((id, mut date, mut proceeds, mut to)) = self.f.dispose.take() {
            let mut open = true;
            let mut go = false;
            egui::Window::new("Dispose of asset").open(&mut open).collapsible(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    App::date_edit(ui, "Disposal date", &mut date);
                    ui.label("Sale proceeds");
                    App::amount_edit(ui, &mut proceeds, 100.0);
                });
                ui.horizontal(|ui| {
                    ui.label("Proceeds deposited to");
                    let fins: Vec<Id> = self.books.fin_accounts().iter().map(|f| f.gl_account).collect();
                    self.account_combo(ui, "dpt", &mut to, |a| fins.contains(&a.id));
                });
                muted(ui, "Depreciation is brought up to date first; any gain or loss is booked automatically.");
                go = danger_button(ui, "Dispose…").clicked();
            });
            if go {
                match (Date::parse(&date), to) {
                    (Some(d), Some(t)) => {
                        let p = parse_amount(&proceeds, 2).unwrap_or(0);
                        self.ask("Dispose of this asset?", "Removes it from the register and posts the disposal entry. This is reversed only by a correcting entry.", None, true, Pending::DisposeAsset(id, d, p, t));
                        open = false;
                    }
                    _ => self.toast(ctx, "Enter a valid date and deposit account.", false),
                }
            }
            if open {
                self.f.dispose = Some((id, date, proceeds, to));
            }
        }
        if let Some((mut jur, mut name, mut pct, mut date, mut note)) = self.f.rate.take() {
            let mut open = true;
            let mut go = false;
            egui::Window::new("New tax rate version").open(&mut open).collapsible(false).show(ctx, |ui| {
                egui::Grid::new("nr").num_columns(2).show(ui, |ui| {
                    ui.label("Jurisdiction");
                    let jn = jur.and_then(|j| self.books.jurisdictions().get(j as usize - 1)).map(|j| j.name.clone()).unwrap_or("Choose…".into());
                    egui::ComboBox::from_id_salt("nrj").width(260.0).selected_text(jn).show_ui(ui, |ui| {
                        for j in self.books.jurisdictions() {
                            ui.selectable_value(&mut jur, Some(j.id), &j.name);
                        }
                    });
                    ui.end_row();
                    ui.label("Name");
                    ui.text_edit_singleline(&mut name);
                    ui.end_row();
                    ui.label("Rate %");
                    ui.add(egui::TextEdit::singleline(&mut pct).hint_text("6.25").desired_width(70.0));
                    ui.end_row();
                    ui.label("Effective from");
                    ui.add(egui::TextEdit::singleline(&mut date).desired_width(100.0));
                    ui.end_row();
                    ui.label("Note");
                    ui.text_edit_singleline(&mut note);
                    ui.end_row();
                });
                muted(ui, "A new version with the same name closes the previous one the day before.");
                go = primary_button(ui, "Add rate").clicked();
            });
            let mut keep = open;
            if go {
                match (jur, parse_pct_ppm(&pct), Date::parse(&date)) {
                    (Some(j), Ok(p), Some(d)) => {
                        if self.run(ctx, "Rate added.", |b, u| b.add_tax_rate(u, j, &name, p, d, &note)).is_some() {
                            keep = false;
                        }
                    }
                    _ => self.toast(ctx, "Choose a jurisdiction and enter a valid rate and date.", false),
                }
            }
            if keep {
                self.f.rate = Some((jur, name, pct, date, note));
            }
        }
        if let Some((mut name, mut level)) = self.f.jur.take() {
            let mut open = true;
            let mut go = false;
            egui::Window::new("New jurisdiction").open(&mut open).collapsible(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut name);
                });
                ui.horizontal(|ui| {
                    ui.label("Level");
                    for l in ["Federal", "State", "County", "City"] {
                        ui.selectable_value(&mut level, l.to_string(), l);
                    }
                });
                go = primary_button(ui, "Add jurisdiction").clicked();
            });
            let mut keep = open;
            if go && self.run(ctx, "Jurisdiction added.", |b, u| b.add_jurisdiction(u, &name, &level)).is_some() {
                keep = false;
            }
            if keep {
                self.f.jur = Some((name, level));
            }
        }
        if let Some((mut name, mut fy, mut dept, mut src, mut growth)) = self.f.budget_new.take() {
            let mut open = true;
            let mut go = false;
            egui::Window::new("New budget").open(&mut open).collapsible(false).show(ctx, |ui| {
                egui::Grid::new("nb").num_columns(2).show(ui, |ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut name);
                    ui.end_row();
                    ui.label("Fiscal year");
                    ui.add(egui::TextEdit::singleline(&mut fy).desired_width(60.0));
                    ui.end_row();
                    ui.label("Department");
                    ui.text_edit_singleline(&mut dept);
                    ui.end_row();
                    ui.label("Start from");
                    ui.vertical(|ui| {
                        ui.radio_value(&mut src, 0, "Blank (enter amounts by hand)");
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut src, 1, "Prior-year actuals, plus");
                            ui.add(egui::TextEdit::singleline(&mut growth).desired_width(40.0));
                            ui.label("%");
                        });
                        ui.radio_value(&mut src, 2, "Average of the last 6 months");
                    });
                    ui.end_row();
                });
                go = primary_button(ui, "Create budget").clicked();
            });
            let mut keep = open;
            if go {
                let source = match src {
                    0 => BudgetSource::Manual,
                    1 => BudgetSource::PriorYearActuals { growth_ppm: parse_pct_ppm(&growth).unwrap_or(0) },
                    _ => BudgetSource::HistoricalAverage { months: 6 },
                };
                let y: i32 = fy.trim().parse().unwrap_or(self.today.y + 1);
                if let Some(id) = self.run(ctx, "Budget created.", |b, u| b.create_budget(u, &name, y, &dept, source)) {
                    self.rep.budget = id;
                    self.f.budget_cells.clear();
                    keep = false;
                }
            }
            if keep {
                self.f.budget_new = Some((name, fy, dept, src, growth));
            }
        }
        if let Some((mut name, mut rg, mut eg, mut cash, mut notes)) = self.f.scenario.take() {
            let mut open = true;
            let mut go = false;
            egui::Window::new("New scenario").open(&mut open).collapsible(false).show(ctx, |ui| {
                egui::Grid::new("ns").num_columns(2).show(ui, |ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut name);
                    ui.end_row();
                    ui.label("Revenue growth % per month");
                    ui.add(egui::TextEdit::singleline(&mut rg).desired_width(60.0));
                    ui.end_row();
                    ui.label("Cost growth % per month");
                    ui.add(egui::TextEdit::singleline(&mut eg).desired_width(60.0));
                    ui.end_row();
                    ui.label("One-time cash (e.g. funding)");
                    App::amount_edit(ui, &mut cash, 110.0);
                    ui.end_row();
                    ui.label("Notes");
                    ui.text_edit_singleline(&mut notes);
                    ui.end_row();
                });
                go = primary_button(ui, "Create scenario").clicked();
            });
            let mut keep = open;
            if go {
                match (parse_pct_ppm(&rg), parse_pct_ppm(&eg), parse_amount(&cash, 2)) {
                    (Ok(r), Ok(e), Ok(c)) => {
                        if let Some(id) = self.run(ctx, "Scenario created (ledger untouched).", |b, u| b.add_scenario(u, &name, r, e, c, &notes)) {
                            self.f.scenario_sel = id;
                            keep = false;
                        }
                    }
                    _ => self.toast(ctx, "Enter growth rates as percentages and a valid amount.", false),
                }
            }
            if keep {
                self.f.scenario = Some((name, rg, eg, cash, notes));
            }
        }
    }
}
