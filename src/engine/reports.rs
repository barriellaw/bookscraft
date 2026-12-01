//! Financial reports. Every figure is computed from posted general-ledger lines
//! (plus approved subledgers for aging), so any report can be reproduced and drilled
//! down to the entries behind it.

use super::books::Books;
use super::date::Date;
use super::model::*;
use super::money::{usd, Minor};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Text(String),
    Money(Minor),
    Empty,
}

impl Cell {
    pub fn t(s: impl Into<String>) -> Cell {
        Cell::Text(s.into())
    }
    pub fn plain(&self) -> String {
        match self {
            Cell::Text(s) => s.clone(),
            Cell::Money(m) => super::money::fmt_amount(*m, 2).replace(',', ""),
            Cell::Empty => String::new(),
        }
    }
    pub fn display(&self) -> String {
        match self {
            Cell::Text(s) => s.clone(),
            Cell::Money(m) => super::money::usd_acct(*m),
            Cell::Empty => String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Normal,
    Section,
    Subtotal,
    Total,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drill {
    None,
    Account(Id),
    Entry(Id),
}

#[derive(Clone, Debug)]
pub struct Row {
    pub cells: Vec<Cell>,
    pub kind: RowKind,
    pub drill: Drill,
    pub indent: u8,
}

impl Row {
    pub fn new(cells: Vec<Cell>) -> Row {
        Row { cells, kind: RowKind::Normal, drill: Drill::None, indent: 0 }
    }
    pub fn kind(mut self, k: RowKind) -> Row {
        self.kind = k;
        self
    }
    pub fn drill(mut self, d: Drill) -> Row {
        self.drill = d;
        self
    }
    pub fn indent(mut self, i: u8) -> Row {
        self.indent = i;
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub title: String,
    pub subtitle: String,
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
    /// Integrity checks shown with the report (label, passed).
    pub checks: Vec<(String, bool)>,
    pub notes: Vec<String>,
}

impl Report {
    fn new(title: &str, subtitle: String, cols: &[&str]) -> Report {
        Report { title: title.into(), subtitle, columns: cols.iter().map(|c| c.to_string()).collect(), ..Default::default() }
    }
    fn section(&mut self, s: &str) {
        let mut cells = vec![Cell::t(s)];
        cells.resize(self.columns.len(), Cell::Empty);
        self.rows.push(Row::new(cells).kind(RowKind::Section));
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pnl {
    pub revenue: Minor,
    pub contra: Minor,
    pub net_revenue: Minor,
    pub cogs: Minor,
    pub gross_profit: Minor,
    pub opex: Minor,
    pub operating_income: Minor,
    pub other_income: Minor,
    pub other_expense: Minor,
    pub net_income: Minor,
}

#[derive(Clone, Debug, Default)]
pub struct MonthPoint {
    pub month: Date,
    pub revenue: Minor,
    pub expenses: Minor,
    pub net_income: Minor,
    pub cash_in: Minor,
    pub cash_out: Minor,
    pub cash_end: Minor,
    pub ar_end: Minor,
    pub ap_end: Minor,
}

#[derive(Clone, Debug, Default)]
pub struct DashboardData {
    pub from: Date,
    pub to: Date,
    pub cash: Minor,
    pub pnl: Pnl,
    pub ar: Minor,
    pub ap: Minor,
    pub assets: Minor,
    pub liabilities: Minor,
    pub equity: Minor,
    pub month_pnl: Minor,
    pub months: Vec<MonthPoint>,
    pub revenue_breakdown: Vec<(String, Minor)>,
    pub expense_breakdown: Vec<(String, Minor)>,
    pub ap_upcoming: Vec<(String, Minor)>,
    pub monthly_burn: Minor,
    /// Runway in tenths of a month; None when not burning cash.
    pub runway_tenths: Option<i64>,
    pub clearing: Minor,
    pub suspense: Minor,
    pub unreviewed_bank: usize,
    pub pending_approvals: usize,
}

impl Books {
    /// Debit-positive sums per account over a date range, in one pass.
    pub fn sums(&self, from: Option<Date>, to: Option<Date>, include_closing: bool, cash_basis: bool) -> HashMap<Id, Minor> {
        let cash_accts: Vec<Id> = if cash_basis {
            self.accounts.iter().filter(|a| a.cash_flow == CashFlowClass::Cash).map(|a| a.id).collect()
        } else {
            vec![]
        };
        let mut m: HashMap<Id, Minor> = HashMap::new();
        for e in self.entries.iter().filter(|e| e.status.in_ledger()) {
            if from.is_some_and(|f| e.txn_date < f) || to.is_some_and(|t| e.txn_date > t) {
                continue;
            }
            if !include_closing && matches!(e.source, Source::YearEndClose(_)) {
                continue;
            }
            if cash_basis && !e.lines.iter().any(|l| cash_accts.contains(&l.account)) {
                continue;
            }
            for l in &e.lines {
                *m.entry(l.account).or_insert(0) += l.signed();
            }
        }
        m
    }

    pub fn pnl(&self, from: Date, to: Date, basis: Basis) -> Pnl {
        let s = self.sums(Some(from), Some(to), false, basis == Basis::Cash);
        let mut p = Pnl::default();
        for a in &self.accounts {
            let v = -*s.get(&a.id).unwrap_or(&0); // credit-positive = income-positive
            match a.class {
                Class::Revenue => p.revenue += v,
                Class::ContraRevenue => p.contra += -v,
                Class::OtherIncome => p.other_income += v,
                Class::CostOfSales => p.cogs += -v,
                Class::OperatingExpense => p.opex += -v,
                Class::OtherExpense => p.other_expense += -v,
                _ => {}
            }
        }
        p.net_revenue = p.revenue - p.contra;
        p.gross_profit = p.net_revenue - p.cogs;
        p.operating_income = p.gross_profit - p.opex;
        p.net_income = p.operating_income + p.other_income - p.other_expense;
        p
    }

    // ───────────── Profit & Loss ─────────────

    pub fn report_pnl(&self, from: Date, to: Date, basis: Basis, compare: Option<(Date, Date)>) -> Report {
        let mut cols = vec!["Account", "Amount"];
        if compare.is_some() {
            cols.extend(["Comparison", "Change"]);
        }
        let mut r = Report::new(
            "Profit & Loss",
            format!("{from} to {to} · {} basis{}", if basis == Basis::Cash { "Cash" } else { "Accrual" }, if compare.is_some() { " · with comparison" } else { "" }),
            &cols,
        );
        let cur = self.sums(Some(from), Some(to), false, basis == Basis::Cash);
        let prev = compare.map(|(f, t)| self.sums(Some(f), Some(t), false, basis == Basis::Cash));
        let pc = self.pnl(from, to, basis);
        let pp = compare.map(|(f, t)| self.pnl(f, t, basis));
        let money_row = |label: &str, a: Minor, b: Option<Minor>| -> Vec<Cell> {
            let mut c = vec![Cell::t(label), Cell::Money(a)];
            if let Some(b) = b {
                c.push(Cell::Money(b));
                c.push(Cell::Money(a - b));
            }
            c
        };
        let groups: [(&str, Class, bool); 6] = [
            ("Revenue", Class::Revenue, true),
            ("Contra-revenue (refunds, discounts, chargebacks)", Class::ContraRevenue, false),
            ("Cost of sales", Class::CostOfSales, false),
            ("Operating expenses", Class::OperatingExpense, false),
            ("Other income", Class::OtherIncome, true),
            ("Other expenses", Class::OtherExpense, false),
        ];
        for (gi, (title, class, income)) in groups.iter().enumerate() {
            r.section(title);
            for a in self.accounts.iter().filter(|a| a.class == *class) {
                let v = |s: &HashMap<Id, Minor>| {
                    let x = *s.get(&a.id).unwrap_or(&0);
                    if *income { -x } else { x }
                };
                let a_cur = v(&cur);
                let a_prev = prev.as_ref().map(v);
                if a_cur == 0 && a_prev.unwrap_or(0) == 0 {
                    continue;
                }
                r.rows.push(Row::new(money_row(&format!("{} {}", a.number, a.name), a_cur, a_prev)).drill(Drill::Account(a.id)).indent(1));
            }
            match gi {
                1 => r.rows.push(Row::new(money_row("Net revenue", pc.net_revenue, pp.as_ref().map(|p| p.net_revenue))).kind(RowKind::Subtotal)),
                2 => r.rows.push(Row::new(money_row("Gross profit", pc.gross_profit, pp.as_ref().map(|p| p.gross_profit))).kind(RowKind::Subtotal)),
                3 => r.rows.push(Row::new(money_row("Operating income", pc.operating_income, pp.as_ref().map(|p| p.operating_income))).kind(RowKind::Subtotal)),
                _ => {}
            }
        }
        r.rows.push(Row::new(money_row("Net income", pc.net_income, pp.as_ref().map(|p| p.net_income))).kind(RowKind::Total));
        if basis == Basis::Cash {
            r.notes.push("Cash basis includes only entries that moved cash or bank balances.".into());
        }
        r
    }

    // ───────────── Balance sheet ─────────────

    /// (assets, liabilities, equity incl. earnings) as of a date.
    pub fn balance_totals(&self, as_of: Date) -> (Minor, Minor, Minor) {
        let s = self.sums(None, Some(as_of), true, false);
        let mut assets = 0;
        let mut liab = 0;
        let mut eq = 0;
        for a in &self.accounts {
            let b = *s.get(&a.id).unwrap_or(&0);
            match a.atype {
                AccountType::Asset => assets += b,
                AccountType::Liability => liab -= b,
                AccountType::Equity => eq -= b,
                AccountType::Revenue | AccountType::Expense => eq -= b, // undistributed earnings
            }
        }
        (assets, liab, eq)
    }

    pub fn report_balance_sheet(&self, as_of: Date, compare: Option<Date>) -> Report {
        let mut cols = vec!["Account", "Balance"];
        if compare.is_some() {
            cols.extend(["Comparison", "Change"]);
        }
        let mut r = Report::new("Balance Sheet", format!("As of {as_of}{}", compare.map(|c| format!(" · compared with {c}")).unwrap_or_default()), &cols);
        let dates: Vec<Date> = std::iter::once(as_of).chain(compare).collect();
        let sums: Vec<HashMap<Id, Minor>> = dates.iter().map(|d| self.sums(None, Some(*d), true, false)).collect();
        let row = |label: String, vals: Vec<Minor>| -> Vec<Cell> {
            let mut c = vec![Cell::t(label), Cell::Money(vals[0])];
            if vals.len() > 1 {
                c.push(Cell::Money(vals[1]));
                c.push(Cell::Money(vals[0] - vals[1]));
            }
            c
        };
        let add_group = |r: &mut Report, title: &str, filter: &dyn Fn(&Account) -> bool, credit_pos: bool| -> Vec<Minor> {
            r.section(title);
            let mut tot = vec![0; dates.len()];
            for a in self.accounts.iter().filter(|a| filter(a)) {
                let vals: Vec<Minor> = sums.iter().map(|s| {
                    let b = *s.get(&a.id).unwrap_or(&0);
                    if credit_pos { -b } else { b }
                }).collect();
                if vals.iter().all(|v| *v == 0) {
                    continue;
                }
                for (t, v) in tot.iter_mut().zip(&vals) {
                    *t += v;
                }
                r.rows.push(Row::new(row(format!("{} {}", a.number, a.name), vals)).drill(Drill::Account(a.id)).indent(1));
            }
            r.rows.push(Row::new(row(format!("Total {}", title.to_lowercase()), tot.clone())).kind(RowKind::Subtotal));
            tot
        };
        let ca = add_group(&mut r, "Current assets", &|a| a.class == Class::CurrentAsset, false);
        let nca = add_group(&mut r, "Non-current assets", &|a| a.class == Class::NonCurrentAsset, false);
        let ta: Vec<Minor> = ca.iter().zip(&nca).map(|(a, b)| a + b).collect();
        r.rows.push(Row::new(row("Total assets".into(), ta.clone())).kind(RowKind::Total));
        let cl = add_group(&mut r, "Current liabilities", &|a| a.class == Class::CurrentLiability, true);
        let ltl = add_group(&mut r, "Long-term liabilities", &|a| a.class == Class::LongTermLiability, true);
        let tl: Vec<Minor> = cl.iter().zip(&ltl).map(|(a, b)| a + b).collect();
        r.rows.push(Row::new(row("Total liabilities".into(), tl.clone())).kind(RowKind::Total));
        r.section("Shareholders' equity");
        let mut te = vec![0; dates.len()];
        for a in self.accounts.iter().filter(|a| a.atype == AccountType::Equity && a.class == Class::Equity) {
            let vals: Vec<Minor> = sums.iter().map(|s| -*s.get(&a.id).unwrap_or(&0)).collect();
            if vals.iter().all(|v| *v == 0) {
                continue;
            }
            for (t, v) in te.iter_mut().zip(&vals) {
                *t += v;
            }
            r.rows.push(Row::new(row(format!("{} {}", a.number, a.name), vals)).drill(Drill::Account(a.id)).indent(1));
        }
        // Retained earnings = RE account + earnings of prior fiscal years not yet closed.
        let mut re_vals = vec![];
        let mut cye_vals = vec![];
        for d in &dates {
            let fy = self.fiscal_year_start(*d);
            let re_acct = self.try_sys("retained").map(|id| -self.balance(id, None, Some(*d))).unwrap_or(0);
            let prior = self.sums(None, Some(fy.add_days(-1)), true, false);
            let cur = self.sums(Some(fy), Some(*d), true, false);
            let earn = |s: &HashMap<Id, Minor>| -> Minor {
                self.accounts.iter().filter(|a| matches!(a.atype, AccountType::Revenue | AccountType::Expense)).map(|a| -*s.get(&a.id).unwrap_or(&0)).sum()
            };
            re_vals.push(re_acct + earn(&prior));
            cye_vals.push(earn(&cur));
        }
        let re_id = self.try_sys("retained");
        let mut re_row = Row::new(row("Retained earnings".into(), re_vals.clone())).indent(1);
        if let Some(id) = re_id {
            re_row = re_row.drill(Drill::Account(id));
        }
        r.rows.push(re_row);
        r.rows.push(Row::new(row("Current year earnings".into(), cye_vals.clone())).indent(1));
        for i in 0..dates.len() {
            te[i] += re_vals[i] + cye_vals[i];
        }
        r.rows.push(Row::new(row("Total equity".into(), te.clone())).kind(RowKind::Subtotal));
        let tle: Vec<Minor> = tl.iter().zip(&te).map(|(a, b)| a + b).collect();
        r.rows.push(Row::new(row("Total liabilities & equity".into(), tle.clone())).kind(RowKind::Total));
        for (i, d) in dates.iter().enumerate() {
            r.checks.push((format!("Assets = Liabilities + Equity at {d} ({} vs {})", usd(ta[i]), usd(tle[i])), ta[i] == tle[i]));
        }
        r
    }

    // ───────────── Cash flow (indirect) ─────────────

    pub fn report_cash_flow(&self, from: Date, to: Date) -> Report {
        let mut r = Report::new("Cash Flow Statement", format!("{from} to {to} · indirect method"), &["Line", "Amount"]);
        let s = self.sums(Some(from), Some(to), false, false);
        let ni = self.pnl(from, to, Basis::Accrual).net_income;
        let mut sections: [(String, Vec<(String, Minor, Id)>); 3] =
            [("Operating activities".into(), vec![]), ("Investing activities".into(), vec![]), ("Financing activities".into(), vec![])];
        let mut cash_change = 0;
        for a in &self.accounts {
            let delta = *s.get(&a.id).unwrap_or(&0);
            if delta == 0 {
                continue;
            }
            let effect = -delta; // an increase in a debit balance uses cash
            let label = if a.subtype == "Accumulated depreciation" {
                format!("Add back: {}", a.name)
            } else if a.atype == AccountType::Asset {
                format!("(Increase)/decrease in {}", a.name)
            } else {
                format!("Increase/(decrease) in {}", a.name)
            };
            match (a.atype.is_balance_sheet(), a.cash_flow, a.class) {
                (true, CashFlowClass::Cash, _) => cash_change += delta,
                (true, CashFlowClass::Operating, _) | (true, CashFlowClass::None, Class::RetainedEarnings) => sections[0].1.push((label, effect, a.id)),
                (true, CashFlowClass::Investing, _) => sections[1].1.push((label, effect, a.id)),
                (true, CashFlowClass::Financing, _) => sections[2].1.push((label, effect, a.id)),
                _ => {}
            }
        }
        let mut total = 0;
        for (i, (title, items)) in sections.iter().enumerate() {
            r.section(title);
            let mut sub = 0;
            if i == 0 {
                r.rows.push(Row::new(vec![Cell::t("Net income"), Cell::Money(ni)]).indent(1));
                sub += ni;
            }
            for (label, v, id) in items {
                r.rows.push(Row::new(vec![Cell::t(label.clone()), Cell::Money(*v)]).drill(Drill::Account(*id)).indent(1));
                sub += v;
            }
            r.rows.push(Row::new(vec![Cell::t(format!("Net cash from {}", title.to_lowercase())), Cell::Money(sub)]).kind(RowKind::Subtotal));
            total += sub;
        }
        let begin: Minor = self.accounts.iter().filter(|a| a.cash_flow == CashFlowClass::Cash).map(|a| self.balance(a.id, None, Some(from.add_days(-1)))).sum();
        r.rows.push(Row::new(vec![Cell::t("Net change in cash"), Cell::Money(total)]).kind(RowKind::Total));
        r.rows.push(Row::new(vec![Cell::t("Cash at beginning of period"), Cell::Money(begin)]));
        r.rows.push(Row::new(vec![Cell::t("Cash at end of period"), Cell::Money(begin + total)]).kind(RowKind::Total));
        r.checks.push((format!("Statement change {} equals ledger cash change {}", usd(total), usd(cash_change)), total == cash_change));
        r
    }

    // ───────────── Trial balance ─────────────

    pub fn report_trial_balance(&self, as_of: Date) -> Report {
        let mut r = Report::new("Trial Balance", format!("As of {as_of}"), &["Account", "Type", "Debit", "Credit"]);
        let s = self.sums(None, Some(as_of), true, false);
        let (mut td, mut tc) = (0, 0);
        for a in &self.accounts {
            let b = *s.get(&a.id).unwrap_or(&0);
            if b == 0 {
                continue;
            }
            let (d, c) = if b > 0 { (Cell::Money(b), Cell::Empty) } else { (Cell::Empty, Cell::Money(-b)) };
            if b > 0 { td += b } else { tc += -b }
            r.rows.push(Row::new(vec![Cell::t(format!("{} {}", a.number, a.name)), Cell::t(a.atype.name()), d, c]).drill(Drill::Account(a.id)));
        }
        r.rows.push(Row::new(vec![Cell::t("Totals"), Cell::Empty, Cell::Money(td), Cell::Money(tc)]).kind(RowKind::Total));
        r.checks.push((format!("Total debits {} equal total credits {}", usd(td), usd(tc)), td == tc));
        r
    }

    // ───────────── General ledger / account transactions ─────────────

    pub fn report_general_ledger(&self, account: Option<Id>, from: Date, to: Date) -> Report {
        let mut r = Report::new(
            if account.is_some() { "Account Transactions" } else { "General Ledger" },
            format!("{from} to {to}"),
            &["Date", "Entry", "Description", "Source", "Debit", "Credit", "Balance"],
        );
        let accts: Vec<&Account> = self.accounts.iter().filter(|a| account.is_none_or(|x| x == a.id)).collect();
        for a in accts {
            let opening = self.balance(a.id, None, Some(from.add_days(-1)));
            let lines: Vec<(&JournalEntry, &Line)> = self
                .ledger_lines()
                .filter(|(e, _, l)| l.account == a.id && e.txn_date >= from && e.txn_date <= to)
                .map(|(e, _, l)| (e, l))
                .collect();
            if lines.is_empty() && opening == 0 && account.is_none() {
                continue;
            }
            r.rows.push(
                Row::new(vec![Cell::t(format!("{} {}", a.number, a.name)), Cell::Empty, Cell::t("Opening balance"), Cell::Empty, Cell::Empty, Cell::Empty, Cell::Money(opening)])
                    .kind(RowKind::Section)
                    .drill(Drill::Account(a.id)),
            );
            let mut bal = opening;
            let mut sorted = lines;
            sorted.sort_by_key(|(e, _)| (e.txn_date, e.id));
            for (e, l) in sorted {
                bal += l.signed();
                r.rows.push(
                    Row::new(vec![
                        Cell::t(e.txn_date.to_string()),
                        Cell::t(e.number.clone()),
                        Cell::t(if l.memo.is_empty() { e.description.clone() } else { format!("{} — {}", e.description, l.memo) }),
                        Cell::t(e.source.kind()),
                        if l.debit > 0 { Cell::Money(l.debit) } else { Cell::Empty },
                        if l.credit > 0 { Cell::Money(l.credit) } else { Cell::Empty },
                        Cell::Money(bal),
                    ])
                    .drill(Drill::Entry(e.id))
                    .indent(1),
                );
            }
            r.rows.push(
                Row::new(vec![Cell::Empty, Cell::Empty, Cell::t("Closing balance"), Cell::Empty, Cell::Empty, Cell::Empty, Cell::Money(bal)]).kind(RowKind::Subtotal),
            );
        }
        r.notes.push("Balances are debit-positive; credit balances show in parentheses.".into());
        r
    }

    pub fn report_journal_register(&self, from: Date, to: Date) -> Report {
        let mut r = Report::new("Journal Entry Register", format!("{from} to {to}"), &["Date", "Entry", "Status", "Description", "Source", "Created by", "Amount"]);
        for e in self.entries.iter().filter(|e| e.txn_date >= from && e.txn_date <= to) {
            r.rows.push(
                Row::new(vec![
                    Cell::t(e.txn_date.to_string()),
                    Cell::t(e.number.clone()),
                    Cell::t(e.status.name()),
                    Cell::t(e.description.clone()),
                    Cell::t(format!("{} {}", e.source.kind(), e.source.record_id())),
                    Cell::t(self.user_name(&e.created_by)),
                    Cell::Money(e.total_debits()),
                ])
                .drill(Drill::Entry(e.id)),
            );
        }
        r
    }

    // ───────────── Aging ─────────────

    fn bucket(days_past_due: i64) -> usize {
        match days_past_due {
            d if d <= 0 => 0,
            1..=30 => 1,
            31..=60 => 2,
            61..=90 => 3,
            _ => 4,
        }
    }

    pub fn report_ar_aging(&self, as_of: Date) -> Report {
        let mut r = Report::new("Accounts Receivable Aging", format!("As of {as_of} · by due date"), &["Customer", "Current", "1–30", "31–60", "61–90", "90+", "Total"]);
        let mut grand = [0; 6];
        for c in &self.customers {
            let mut b = [0; 6];
            for inv in self.invoices.iter().filter(|i| i.customer == c.id && i.issue_date <= as_of) {
                let bal = self.invoice_balance(inv);
                if bal == 0 {
                    continue;
                }
                b[Self::bucket(as_of.days() - inv.due_date.days())] += bal;
                b[5] += bal;
            }
            if b[5] == 0 {
                continue;
            }
            for i in 0..6 {
                grand[i] += b[i];
            }
            let mut cells = vec![Cell::t(c.name.clone())];
            cells.extend(b.iter().map(|v| Cell::Money(*v)));
            r.rows.push(Row::new(cells));
        }
        let mut cells = vec![Cell::t("Total")];
        cells.extend(grand.iter().map(|v| Cell::Money(*v)));
        r.rows.push(Row::new(cells).kind(RowKind::Total));
        let ledger = self.balance(self.sys("ar"), None, Some(as_of));
        let unapplied: Minor = self.customer_payments.iter().filter(|p| p.date <= as_of).map(|p| p.amount - p.allocations.iter().map(|(_, a)| a).sum::<Minor>()).sum();
        r.checks.push((format!("Aging {} less unapplied credits {} agrees with AR ledger {}", usd(grand[5]), usd(unapplied), usd(ledger)), grand[5] - unapplied == ledger));
        r
    }

    pub fn report_ap_aging(&self, as_of: Date) -> Report {
        let mut r = Report::new("Accounts Payable Aging", format!("As of {as_of} · by due date"), &["Vendor", "Current", "1–30", "31–60", "61–90", "90+", "Total"]);
        let mut grand = [0; 6];
        for v in &self.vendors {
            let mut b = [0; 6];
            for bill in self.bills.iter().filter(|b| b.vendor == v.id && b.bill_date <= as_of) {
                let bal = self.bill_balance(bill);
                if bal == 0 {
                    continue;
                }
                b[Self::bucket(as_of.days() - bill.due_date.days())] += bal;
                b[5] += bal;
            }
            if b[5] == 0 {
                continue;
            }
            for i in 0..6 {
                grand[i] += b[i];
            }
            let mut cells = vec![Cell::t(v.name.clone())];
            cells.extend(b.iter().map(|x| Cell::Money(*x)));
            r.rows.push(Row::new(cells));
        }
        let mut cells = vec![Cell::t("Total")];
        cells.extend(grand.iter().map(|v| Cell::Money(*v)));
        r.rows.push(Row::new(cells).kind(RowKind::Total));
        let ledger = -self.balance(self.sys("ap"), None, Some(as_of));
        r.checks.push((format!("Aging {} agrees with AP ledger {}", usd(grand[5]), usd(ledger)), grand[5] == ledger));
        r
    }

    // ───────────── Revenue / expense breakdowns ─────────────

    pub fn report_by_class(&self, from: Date, to: Date, revenue: bool) -> Report {
        let title = if revenue { "Revenue by Source" } else { "Expenses by Category" };
        let mut r = Report::new(title, format!("{from} to {to}"), &["Account", "Amount", "Share"]);
        let s = self.sums(Some(from), Some(to), false, false);
        let classes: &[Class] = if revenue { &[Class::Revenue, Class::ContraRevenue, Class::OtherIncome] } else { &[Class::CostOfSales, Class::OperatingExpense, Class::OtherExpense] };
        let items: Vec<(&Account, Minor)> = self
            .accounts
            .iter()
            .filter(|a| classes.contains(&a.class))
            .map(|a| (a, if revenue { -*s.get(&a.id).unwrap_or(&0) } else { *s.get(&a.id).unwrap_or(&0) }))
            .filter(|(_, v)| *v != 0)
            .collect();
        let total: Minor = items.iter().map(|x| x.1).sum();
        for (a, v) in &items {
            let share = if total != 0 { format!("{:.1}%", *v as f64 * 100.0 / total as f64) } else { "-".into() };
            r.rows.push(Row::new(vec![Cell::t(format!("{} {}", a.number, a.name)), Cell::Money(*v), Cell::t(share)]).drill(Drill::Account(a.id)));
        }
        r.rows.push(Row::new(vec![Cell::t(if revenue { "Net revenue & other income" } else { "Total expenses" }), Cell::Money(total), Cell::t("100%")]).kind(RowKind::Total));
        r
    }

    pub fn report_processor_reconciliation(&self, from: Date, to: Date) -> Report {
        let mut r = Report::new("Payment Processor Reconciliation", format!("{from} to {to} · clearing account"), &["Line", "Amount"]);
        let rows = self.processor_summary(from, to);
        for (l, v) in &rows {
            r.rows.push(Row::new(vec![Cell::t(l.clone()), Cell::Money(*v)]));
        }
        let begin = self.balance(self.sys("clearing"), None, Some(from.add_days(-1)));
        let expected = begin + rows[5].1;
        r.rows.push(Row::new(vec![Cell::t("Clearing balance at start of period"), Cell::Money(begin)]));
        r.checks.push((format!("Opening {} + activity equals ledger clearing balance {}", usd(begin), usd(rows[6].1)), expected == rows[6].1));
        r.notes.push("A non-zero clearing balance is money captured but not yet paid out by the processor.".into());
        r
    }

    pub fn report_fixed_assets(&self, as_of: Date) -> Report {
        let mut r = Report::new("Fixed Asset Register", format!("As of {as_of}"), &["Tag", "Asset", "Acquired", "Method", "Cost", "Accumulated", "Net book value", "Status"]);
        let (mut tc, mut ta) = (0, 0);
        for a in &self.assets {
            let acc: Minor = a.posted.iter().filter(|p| p.0 <= as_of).map(|p| p.1).sum();
            let status = match a.disposed {
                Some((d, _, _)) if d <= as_of => "Disposed".to_string(),
                _ => "In service".to_string(),
            };
            if status == "In service" {
                tc += a.cost;
                ta += acc;
            }
            r.rows.push(Row::new(vec![
                Cell::t(a.tag.clone()),
                Cell::t(a.name.clone()),
                Cell::t(a.acquired.to_string()),
                Cell::t(a.method.name()),
                Cell::Money(a.cost),
                Cell::Money(acc),
                Cell::Money(a.cost - acc),
                Cell::t(status),
            ]));
        }
        r.rows.push(Row::new(vec![Cell::t("Total in service"), Cell::Empty, Cell::Empty, Cell::Empty, Cell::Money(tc), Cell::Money(ta), Cell::Money(tc - ta), Cell::Empty]).kind(RowKind::Total));
        let gl_acc = -self.balance(self.sys("accum_dep"), None, Some(as_of)) - self.balance(self.sys("accum_amort"), None, Some(as_of));
        r.checks.push((format!("Register accumulated {} agrees with ledger accumulated depreciation/amortization {}", usd(ta), usd(gl_acc)), ta == gl_acc));
        r
    }

    pub fn report_depreciation_schedule(&self) -> Report {
        let mut r = Report::new("Depreciation Schedule", "Book vs tax, per asset".into(), &["Asset", "Period", "Book depreciation", "Accumulated", "Net book value", "Posted"]);
        for a in &self.assets {
            r.section(&format!("{} {} — {} · tax: {}", a.tag, a.name, a.method.name(), a.tax_method.name()));
            for row in self.book_schedule(a) {
                let posted = a.posted.iter().find(|p| p.0 == row.month_end).map(|p| Drill::Entry(p.2));
                let mut rr = Row::new(vec![
                    Cell::t(a.tag.clone()),
                    Cell::t(row.month_end.month_label()),
                    Cell::Money(row.depreciation),
                    Cell::Money(row.accumulated),
                    Cell::Money(row.net_book_value),
                    Cell::t(if posted.is_some() { "Posted" } else { "Scheduled" }),
                ])
                .indent(1);
                if let Some(d) = posted {
                    rr = rr.drill(d);
                }
                r.rows.push(rr);
            }
            for (y, amt) in self.tax_schedule(a) {
                r.rows.push(Row::new(vec![Cell::t(a.tag.clone()), Cell::t(format!("Tax year {y}")), Cell::Money(amt), Cell::Empty, Cell::Empty, Cell::t("Tax (memo only)")]).indent(2));
            }
        }
        r.notes.push("Tax depreciation is shown for reference and is never posted to the books.".into());
        r
    }

    pub fn report_tax_liability(&self, from: Date, to: Date) -> Report {
        let mut r = Report::new("Sales Tax Liability", format!("{from} to {to}"), &["Jurisdiction", "Collected", "Remitted", "Outstanding"]);
        for (j, c, p, o) in self.tax_liability_by_jurisdiction(from, to) {
            r.rows.push(Row::new(vec![Cell::t(j), Cell::Money(c), Cell::Money(p), Cell::Money(o)]));
        }
        let gl = -self.balance(self.sys("sales_tax"), None, Some(to));
        r.rows.push(Row::new(vec![Cell::t("Sales Tax Payable (ledger, as of end date)"), Cell::Empty, Cell::Empty, Cell::Money(gl)]).kind(RowKind::Total).drill(Drill::Account(self.sys("sales_tax"))));
        let paid_vendor: Minor = self.tax_txns.iter().filter(|t| t.direction == TaxDirection::PaidToVendor && t.date >= from && t.date <= to).map(|t| t.tax).sum();
        r.rows.push(Row::new(vec![Cell::t("Tax paid to vendors (in expenses, memo)"), Cell::Money(paid_vendor), Cell::Empty, Cell::Empty]));
        r.notes.push("Internal working report — this is not a filed tax return. Filing is handled by your tax professional.".into());
        r
    }

    pub fn report_budget_vs_actual(&self, budget: Id, through: Date) -> Report {
        let Some(b) = self.budgets.get(budget as usize - 1) else { return Report::default() };
        let fy = Date::new(if self.settings.fiscal_year_start_month == 1 { b.fiscal_year } else { b.fiscal_year - 1 }, self.settings.fiscal_year_start_month, 1);
        let months = (Date::months_between(fy, through.month_start()) + 1).clamp(0, 12) as usize;
        let mut r = Report::new("Budget vs. Actual", format!("{} · year to date through {}", b.name, through), &["Account", "Budget YTD", "Actual YTD", "Variance", "Variance %", "Annual budget"]);
        let s = self.sums(Some(fy), Some(through), false, false);
        for class_group in [(true, "Income"), (false, "Expenses")] {
            r.section(class_group.1);
            let (mut tb, mut ta, mut tann) = (0, 0, 0);
            for l in &b.lines {
                let Some(a) = self.account(l.account) else { continue };
                let is_income = a.atype == AccountType::Revenue;
                if is_income != class_group.0 {
                    continue;
                }
                let bud: Minor = l.months[..months].iter().sum();
                let ann: Minor = l.months.iter().sum();
                let raw = *s.get(&a.id).unwrap_or(&0);
                let act = if a.normal == Side::Credit { -raw } else { raw };
                if bud == 0 && act == 0 && ann == 0 {
                    continue;
                }
                let var = if is_income && a.class != Class::ContraRevenue { act - bud } else { bud - act };
                let pct = if bud != 0 { format!("{:+.1}%", var as f64 * 100.0 / bud as f64) } else { "-".into() };
                tb += bud;
                ta += act;
                tann += ann;
                r.rows.push(Row::new(vec![Cell::t(format!("{} {}", a.number, a.name)), Cell::Money(bud), Cell::Money(act), Cell::Money(var), Cell::t(pct), Cell::Money(ann)]).drill(Drill::Account(a.id)).indent(1));
            }
            r.rows.push(Row::new(vec![Cell::t(format!("Total {}", class_group.1.to_lowercase())), Cell::Money(tb), Cell::Money(ta), Cell::Empty, Cell::Empty, Cell::Money(tann)]).kind(RowKind::Subtotal));
        }
        r.notes.push("Positive variance is favourable. Budgets are planning data and never post to the ledger.".into());
        r
    }

    pub fn report_monthly_summary(&self, year: i32) -> Report {
        let mut cols: Vec<String> = vec!["Line".into()];
        cols.extend(super::date::MONTHS.iter().map(|m| m.to_string()));
        cols.push("Year".into());
        let mut r = Report { title: "Monthly Financial Summary".into(), subtitle: format!("Fiscal {year}"), columns: cols, ..Default::default() };
        let fy = Date::new(if self.settings.fiscal_year_start_month == 1 { year } else { year - 1 }, self.settings.fiscal_year_start_month, 1);
        let ps: Vec<Pnl> = (0..12).map(|i| {
            let s = fy.add_months(i);
            self.pnl(s, s.month_end(), Basis::Accrual)
        }).collect();
        let yr = self.pnl(fy, fy.add_months(12).add_days(-1), Basis::Accrual);
        let lines: [(&str, fn(&Pnl) -> Minor); 5] = [
            ("Net revenue", |p| p.net_revenue),
            ("Gross profit", |p| p.gross_profit),
            ("Operating expenses", |p| p.opex),
            ("Operating income", |p| p.operating_income),
            ("Net income", |p| p.net_income),
        ];
        for (label, f) in lines {
            let mut cells = vec![Cell::t(label)];
            cells.extend(ps.iter().map(|p| Cell::Money(f(p))));
            cells.push(Cell::Money(f(&yr)));
            r.rows.push(Row::new(cells).kind(if label == "Net income" { RowKind::Total } else { RowKind::Normal }));
        }
        let mut cash = vec![Cell::t("Cash at month end")];
        for i in 0..12 {
            let e = fy.add_months(i).month_end();
            cash.push(Cell::Money(self.cash_balance(e)));
        }
        cash.push(Cell::Empty);
        r.rows.push(Row::new(cash));
        r
    }

    pub fn report_equity(&self, from: Date, to: Date) -> Report {
        let mut r = Report::new("Statement of Shareholders' Equity", format!("{from} to {to}"), &["Line", "Amount"]);
        let (_, _, eq_begin) = self.balance_totals(from.add_days(-1));
        let (_, _, eq_end) = self.balance_totals(to);
        let ni = self.pnl(from, to, Basis::Accrual).net_income;
        r.rows.push(Row::new(vec![Cell::t("Equity at beginning of period"), Cell::Money(eq_begin)]));
        let s = self.sums(Some(from), Some(to), true, false);
        let mut contributions = 0;
        for a in self.accounts.iter().filter(|a| a.atype == AccountType::Equity && a.class == Class::Equity) {
            let v = -*s.get(&a.id).unwrap_or(&0);
            if v != 0 {
                contributions += v;
                r.rows.push(Row::new(vec![Cell::t(format!("{} {}", a.number, a.name)), Cell::Money(v)]).drill(Drill::Account(a.id)).indent(1));
            }
        }
        r.rows.push(Row::new(vec![Cell::t("Net income"), Cell::Money(ni)]).indent(1));
        let re_adj = self.try_sys("retained").map(|id| -*s.get(&id).unwrap_or(&0)).unwrap_or(0);
        let closing_re: Minor = self.entries.iter().filter(|e| e.status.in_ledger() && matches!(e.source, Source::YearEndClose(_)) && e.txn_date >= from && e.txn_date <= to)
            .flat_map(|e| e.lines.iter()).filter(|l| Some(l.account) == self.try_sys("retained")).map(|l| -l.signed()).sum();
        if re_adj - closing_re != 0 {
            r.rows.push(Row::new(vec![Cell::t("Prior-period adjustments to retained earnings"), Cell::Money(re_adj - closing_re)]).indent(1));
        }
        r.rows.push(Row::new(vec![Cell::t("Equity at end of period"), Cell::Money(eq_end)]).kind(RowKind::Total));
        let calc = eq_begin + contributions + ni + re_adj - closing_re;
        r.checks.push((format!("Roll-forward {} equals balance sheet equity {}", usd(calc), usd(eq_end)), calc == eq_end));
        r
    }

    pub fn report_ratios(&self, from: Date, to: Date) -> Report {
        let mut r = Report::new("Financial Ratios", format!("Income measures {from} to {to}; balances as of {to}"), &["Ratio", "Value", "How it's calculated"]);
        let s = self.sums(None, Some(to), true, false);
        let sum_class = |c: Class, credit: bool| -> Minor {
            self.accounts.iter().filter(|a| a.class == c).map(|a| { let b = *s.get(&a.id).unwrap_or(&0); if credit { -b } else { b } }).sum()
        };
        let ca = sum_class(Class::CurrentAsset, false);
        let cl = sum_class(Class::CurrentLiability, true);
        let cash = self.cash_balance(to);
        let ar = self.balance(self.sys("ar"), None, Some(to));
        let (ta, tl, te) = self.balance_totals(to);
        let p = self.pnl(from, to, Basis::Accrual);
        let ratio = |a: Minor, b: Minor| if b == 0 { "n/a".to_string() } else { format!("{:.2}", a as f64 / b as f64) };
        let pct = |a: Minor, b: Minor| if b == 0 { "n/a".to_string() } else { format!("{:.1}%", a as f64 * 100.0 / b as f64) };
        let rows = [
            ("Current ratio", ratio(ca, cl), "Current assets ÷ current liabilities"),
            ("Quick ratio", ratio(cash + ar, cl), "(Cash + receivables) ÷ current liabilities"),
            ("Cash ratio", ratio(cash, cl), "Cash ÷ current liabilities"),
            ("Gross margin", pct(p.gross_profit, p.net_revenue), "Gross profit ÷ net revenue"),
            ("Operating margin", pct(p.operating_income, p.net_revenue), "Operating income ÷ net revenue"),
            ("Net margin", pct(p.net_income, p.net_revenue), "Net income ÷ net revenue"),
            ("Debt to equity", ratio(tl, te), "Total liabilities ÷ total equity"),
            ("Debt ratio", ratio(tl, ta), "Total liabilities ÷ total assets"),
        ];
        for (a, b, c) in rows {
            r.rows.push(Row::new(vec![Cell::t(a), Cell::t(b), Cell::t(c)]));
        }
        r.notes.push("Ratios are display values (rounded); they are never fed back into accounting figures.".into());
        r
    }

    pub fn report_customer_statement(&self, customer: Id, as_of: Date) -> Report {
        let Some(c) = self.customers.get(customer as usize - 1) else { return Report::default() };
        let mut r = Report::new("Customer Statement", format!("{} · as of {as_of}", c.name), &["Date", "Document", "Detail", "Charges", "Payments & credits", "Balance"]);
        let mut items: Vec<(Date, String, String, Minor, Minor, Drill)> = vec![];
        for i in self.invoices.iter().filter(|i| i.customer == customer && i.je.is_some() && i.issue_date <= as_of) {
            items.push((i.issue_date, i.number.clone(), format!("Invoice, due {}", i.due_date), i.total(), 0, Drill::Entry(i.je.unwrap())));
            if i.written_off > 0 {
                items.push((i.issue_date, i.number.clone(), "Written off".into(), 0, i.written_off, Drill::None));
            }
        }
        for p in self.customer_payments.iter().filter(|p| p.customer == customer && p.date <= as_of) {
            items.push((p.date, format!("PMT-{}", p.id), format!("Payment {}", p.reference), 0, p.amount, Drill::Entry(p.je)));
        }
        for cn in self.credit_notes.iter().filter(|n| n.customer == customer && n.date <= as_of) {
            items.push((cn.date, cn.number.clone(), cn.reason.clone(), 0, cn.amount, Drill::Entry(cn.je)));
        }
        items.sort_by_key(|x| x.0);
        let mut bal = 0;
        for (d, doc, det, ch, pay, drill) in items {
            bal += ch - pay;
            r.rows.push(Row::new(vec![Cell::t(d.to_string()), Cell::t(doc), Cell::t(det), if ch > 0 { Cell::Money(ch) } else { Cell::Empty }, if pay > 0 { Cell::Money(pay) } else { Cell::Empty }, Cell::Money(bal)]).drill(drill));
        }
        r.rows.push(Row::new(vec![Cell::Empty, Cell::Empty, Cell::t("Amount due"), Cell::Empty, Cell::Empty, Cell::Money(bal)]).kind(RowKind::Total));
        r
    }

    pub fn report_vendor_statement(&self, vendor: Id, as_of: Date) -> Report {
        let Some(v) = self.vendors.get(vendor as usize - 1) else { return Report::default() };
        let mut r = Report::new("Vendor Statement", format!("{} · as of {as_of}", v.name), &["Date", "Document", "Detail", "Billed", "Paid & credits", "Balance"]);
        let mut items: Vec<(Date, String, String, Minor, Minor, Drill)> = vec![];
        for b in self.bills.iter().filter(|b| b.vendor == vendor && b.je.is_some() && b.bill_date <= as_of) {
            items.push((b.bill_date, b.number.clone(), format!("Bill {} due {}", b.vendor_ref, b.due_date), b.total(), 0, Drill::Entry(b.je.unwrap())));
        }
        for p in self.vendor_payments.iter().filter(|p| p.vendor == vendor && p.date <= as_of) {
            items.push((p.date, format!("VP-{}", p.id), "Payment".into(), 0, p.amount, Drill::Entry(p.je)));
        }
        for c in self.vendor_credits.iter().filter(|c| c.vendor == vendor && c.date <= as_of) {
            items.push((c.date, format!("VC-{}", c.id), c.reason.clone(), 0, c.amount, Drill::Entry(c.je)));
        }
        items.sort_by_key(|x| x.0);
        let mut bal = 0;
        for (d, doc, det, ch, pay, drill) in items {
            bal += ch - pay;
            r.rows.push(Row::new(vec![Cell::t(d.to_string()), Cell::t(doc), Cell::t(det), if ch > 0 { Cell::Money(ch) } else { Cell::Empty }, if pay > 0 { Cell::Money(pay) } else { Cell::Empty }, Cell::Money(bal)]).drill(drill));
        }
        r.rows.push(Row::new(vec![Cell::Empty, Cell::Empty, Cell::t("Balance owed"), Cell::Empty, Cell::Empty, Cell::Money(bal)]).kind(RowKind::Total));
        r
    }

    pub fn report_1099(&self, year: i32) -> Report {
        let mut r = Report::new("1099 Vendor Tracking", format!("Calendar {year} · threshold {}", usd(self.settings.form_1099_threshold)), &["Vendor", "Tax ID", "Paid in year", "Over threshold"]);
        for v in self.vendors.iter().filter(|v| v.is_1099) {
            let paid = self.vendor_paid_in_year(v.id, year);
            r.rows.push(Row::new(vec![Cell::t(v.name.clone()), Cell::t(v.tax_id_masked.clone()), Cell::Money(paid), Cell::t(if paid >= self.settings.form_1099_threshold { "Yes — prepare 1099" } else { "No" })]));
        }
        r.notes.push("The reporting threshold is a setting; confirm the current IRS threshold with your CPA.".into());
        r
    }

    // ───────────── Dashboard ─────────────

    pub fn cash_balance(&self, as_of: Date) -> Minor {
        self.accounts.iter().filter(|a| a.cash_flow == CashFlowClass::Cash).map(|a| self.balance(a.id, None, Some(as_of))).sum()
    }

    pub fn dashboard(&self, from: Date, to: Date) -> DashboardData {
        let mut d = DashboardData { from, to, ..Default::default() };
        let bal = self.sums(None, Some(to), true, false);
        let cash_ids: Vec<Id> = self.accounts.iter().filter(|a| a.cash_flow == CashFlowClass::Cash).map(|a| a.id).collect();
        d.cash = cash_ids.iter().map(|id| bal.get(id).copied().unwrap_or(0)).sum();
        d.pnl = self.pnl(from, to, Basis::Accrual);
        d.ar = bal.get(&self.sys("ar")).copied().unwrap_or(0);
        d.ap = -bal.get(&self.sys("ap")).copied().unwrap_or(0);
        let (a, l, e) = self.balance_totals(to);
        d.assets = a;
        d.liabilities = l;
        d.equity = e;
        d.month_pnl = self.pnl(to.month_start(), to, Basis::Accrual).net_income;
        d.clearing = bal.get(&self.sys("clearing")).copied().unwrap_or(0);
        d.suspense = self.try_sys("suspense").and_then(|s| bal.get(&s).copied()).unwrap_or(0);
        // 12 months ending with `to`'s month.
        let last = to.month_start();
        for i in (0..12).rev() {
            let m = last.add_months(-i);
            let me = m.month_end();
            let p = self.pnl(m, me, Basis::Accrual);
            let (mut cin, mut cout) = (0, 0);
            for e in self.entries.iter().filter(|e| e.status.in_ledger() && e.txn_date >= m && e.txn_date <= me) {
                // Transfers between our own cash accounts are not inflows/outflows.
                let net: Minor = e.lines.iter().filter(|l| cash_ids.contains(&l.account)).map(|l| l.signed()).sum();
                if net > 0 { cin += net } else { cout += -net }
            }
            d.months.push(MonthPoint {
                month: m,
                revenue: p.net_revenue + p.other_income,
                expenses: p.cogs + p.opex + p.other_expense,
                net_income: p.net_income,
                cash_in: cin,
                cash_out: cout,
                cash_end: self.cash_balance(me.min(to)),
                ar_end: self.balance(self.sys("ar"), None, Some(me.min(to))),
                ap_end: -self.balance(self.sys("ap"), None, Some(me.min(to))),
            });
        }
        let s = self.sums(Some(from), Some(to), false, false);
        let get = |k: &str| self.try_sys(k).map(|id| -s.get(&id).copied().unwrap_or(0)).unwrap_or(0);
        d.revenue_breakdown = vec![
            ("Subscriptions".into(), get("rev_subscription")),
            ("Product sales".into(), get("rev_product") + get("rev_shipping")),
            ("Partnerships & other sales".into(), get("rev_other")),
            ("Other income".into(), self.accounts.iter().filter(|a| a.class == Class::OtherIncome).map(|a| -s.get(&a.id).copied().unwrap_or(0)).sum()),
        ];
        let mut exp: Vec<(String, Minor)> = self
            .accounts
            .iter()
            .filter(|a| matches!(a.class, Class::OperatingExpense | Class::CostOfSales | Class::OtherExpense))
            .map(|a| (a.name.clone(), s.get(&a.id).copied().unwrap_or(0)))
            .filter(|x| x.1 > 0)
            .collect();
        exp.sort_by(|a, b| b.1.cmp(&a.1));
        if exp.len() > 6 {
            let rest: Minor = exp[6..].iter().map(|x| x.1).sum();
            exp.truncate(6);
            exp.push(("All other".into(), rest));
        }
        d.expense_breakdown = exp;
        let mut buckets = [0; 4];
        for b in &self.bills {
            let bal = self.bill_balance(b);
            if bal <= 0 {
                continue;
            }
            let days = b.due_date.days() - to.days();
            let i = if days < 0 { 0 } else if days <= 7 { 1 } else if days <= 30 { 2 } else { 3 };
            buckets[i] += bal;
        }
        d.ap_upcoming = vec![
            ("Overdue".into(), buckets[0]),
            ("Due in 7 days".into(), buckets[1]),
            ("8–30 days".into(), buckets[2]),
            ("Later".into(), buckets[3]),
        ];
        // Burn rate from full months before `to`'s month.
        let n = match self.settings.burn_method {
            BurnMethod::Last3MonthsAverage => 3,
            BurnMethod::Last6MonthsAverage => 6,
            BurnMethod::LastMonth => 1,
        };
        let full: Vec<&MonthPoint> = d.months.iter().rev().skip(1).take(n).collect();
        if !full.is_empty() {
            let net: Minor = full.iter().map(|m| m.cash_out - m.cash_in).sum();
            d.monthly_burn = net / full.len() as i64;
        }
        d.runway_tenths = if d.monthly_burn > 0 { Some(d.cash * 10 / d.monthly_burn) } else { None };
        d.unreviewed_bank = self.bank_txns.iter().filter(|t| t.status == BankTxnStatus::Unreviewed).count();
        d.pending_approvals = self.entries.iter().filter(|e| e.status == JeStatus::PendingApproval).count()
            + self.bills.iter().filter(|b| b.status == BillStatus::PendingApproval).count()
            + self.expenses.iter().filter(|e| e.status == ExpenseStatus::PendingApproval).count()
            + self.invoices.iter().filter(|i| i.status == InvoiceStatus::PendingApproval).count();
        d
    }

    /// Alerts computed from the books as of a date.
    pub fn alerts(&self, as_of: Date) -> Vec<(u8, String)> {
        let mut v = vec![];
        let overdue_inv: Vec<&Invoice> = self.invoices.iter().filter(|i| self.invoice_status(i, as_of) == InvoiceStatus::Overdue).collect();
        if !overdue_inv.is_empty() {
            let t: Minor = overdue_inv.iter().map(|i| self.invoice_balance(i)).sum();
            v.push((2, format!("{} overdue invoice(s) totalling {}", overdue_inv.len(), usd(t))));
        }
        let overdue_bills: Vec<&Bill> = self.bills.iter().filter(|b| self.bill_status(b, as_of) == BillStatus::Overdue).collect();
        if !overdue_bills.is_empty() {
            let t: Minor = overdue_bills.iter().map(|b| self.bill_balance(b)).sum();
            v.push((2, format!("{} overdue bill(s) totalling {}", overdue_bills.len(), usd(t))));
        }
        let soon: Vec<&Bill> = self.bills.iter().filter(|b| self.bill_balance(b) > 0 && b.due_date >= as_of && b.due_date.days() - as_of.days() <= 7).collect();
        if !soon.is_empty() {
            v.push((1, format!("{} bill(s) due within 7 days", soon.len())));
        }
        let pend = self.entries.iter().filter(|e| e.status == JeStatus::PendingApproval).count()
            + self.bills.iter().filter(|b| b.status == BillStatus::PendingApproval).count()
            + self.expenses.iter().filter(|e| e.status == ExpenseStatus::PendingApproval).count()
            + self.invoices.iter().filter(|i| i.status == InvoiceStatus::PendingApproval).count();
        if pend > 0 {
            v.push((1, format!("{pend} item(s) waiting for approval")));
        }
        let unrev = self.bank_txns.iter().filter(|t| t.status == BankTxnStatus::Unreviewed).count();
        if unrev > 0 {
            v.push((1, format!("{unrev} imported bank transaction(s) to review")));
        }
        for f in &self.fin_accounts {
            match f.last_reconciled {
                Some(d) if as_of.days() - d.days() > 45 => v.push((1, format!("{} last reconciled {d}", f.display_name))),
                None if f.kind != FinKind::Processor => v.push((1, format!("{} has never been reconciled", f.display_name))),
                _ => {}
            }
        }
        if let Some(s) = self.try_sys("suspense") {
            let b = self.balance(s, None, Some(as_of));
            if b != 0 {
                v.push((2, format!("Suspense account holds {} — reclassify before closing", usd(b))));
            }
        }
        let prev_me = as_of.month_start().add_days(-1);
        let due_dep = self.assets.iter().filter(|a| a.disposed.is_none()).any(|a| {
            self.book_schedule(a).iter().any(|r| r.month_end <= prev_me && !a.posted.iter().any(|p| p.0 == r.month_end))
        });
        if due_dep {
            v.push((1, format!("Depreciation not yet run through {}", prev_me.month_label())));
        }
        let due_rev = self.deferred.iter().flat_map(|s| s.lines.iter()).any(|l| l.0 <= prev_me && l.2.is_none() && l.1 > 0);
        if due_rev {
            v.push((1, format!("Deferred revenue not yet recognized through {}", prev_me.month_label())));
        }
        let failed = self.events.iter().filter(|e| e.status != EventStatus::Processed).count();
        if failed > 0 {
            v.push((2, format!("{failed} integration event(s) failed or dead-lettered")));
        }
        if let Some(p) = self.periods.iter().find(|p| p.end < as_of.month_start() && p.status == PeriodStatus::Open) {
            v.push((0, format!("{} is still open — ready to close?", p.name)));
        }
        v.sort_by(|a, b| b.0.cmp(&a.0));
        v
    }
}
