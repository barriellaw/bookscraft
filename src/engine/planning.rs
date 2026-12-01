//! Fixed assets & depreciation, tax records, budgets and forecasts.
//! Budgets and forecasts live in their own tables and never touch the general ledger.

use super::books::{AcctError, Books, R};
use super::date::Date;
use super::model::*;
use super::money::{apply_rate_ppm, mul_div, split_even, usd, Minor};

#[derive(Clone, Debug)]
pub struct ScheduleRow {
    pub month_end: Date,
    pub depreciation: Minor,
    pub accumulated: Minor,
    pub net_book_value: Minor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetSource {
    Manual,
    PriorYearActuals { growth_ppm: i64 },
    HistoricalAverage { months: u32 },
}

/// Full MACRS percentage tables (half-year convention), in ppm of cost.
const MACRS_5: [i64; 6] = [200_000, 320_000, 192_000, 115_200, 115_200, 57_600];
const MACRS_7: [i64; 8] = [142_900, 244_900, 174_900, 124_900, 89_300, 89_200, 89_300, 44_600];

#[derive(Clone, Debug)]
pub struct NewAsset {
    pub tag: String,
    pub name: String,
    pub category: String,
    pub acquired: Date,
    pub cost: Minor,
    pub salvage: Minor,
    pub life_months: u32,
    pub method: DepMethod,
    pub tax_method: TaxDepMethod,
    pub intangible: bool,
    /// Pay for it now from this ledger account (bank/card/AP). `None` = already on the books.
    pub paid_from: Option<Id>,
}

impl Books {
    // ═══════════════ fixed assets ═══════════════

    pub fn add_asset(&mut self, actor: &str, a: NewAsset) -> R<Id> {
        self.require(actor, perm::ASSETS_MANAGE)?;
        if a.cost <= 0 || a.salvage < 0 || a.salvage >= a.cost || a.life_months == 0 {
            return Err(AcctError::Validation("Cost must be positive, salvage below cost, and useful life at least one month.".into()));
        }
        let (asset_acct, accum, exp) = if a.intangible {
            (self.sys("intangibles"), self.sys("accum_amort"), self.sys("amortization"))
        } else if a.category == "Computer hardware" {
            (self.sys("hardware"), self.sys("accum_dep"), self.sys("depreciation"))
        } else {
            (self.sys("equipment"), self.sys("accum_dep"), self.sys("depreciation"))
        };
        let id = self.assets.len() as Id + 1;
        if let Some(from) = a.paid_from {
            self.post_system(
                actor,
                NewEntry {
                    date: a.acquired,
                    description: format!("Asset purchase {} {}", a.tag, a.name),
                    source: Source::Manual,
                    lines: vec![Line::dr(asset_acct, a.cost, &a.name), Line::cr(from, a.cost, &a.name)],
                    attachments: vec![],
                },
            )?;
        }
        self.assets.push(FixedAsset {
            id,
            tag: a.tag.clone(),
            name: a.name.clone(),
            category: a.category,
            acquired: a.acquired,
            cost: a.cost,
            salvage: a.salvage,
            life_months: a.life_months,
            method: a.method,
            tax_method: a.tax_method,
            asset_account: asset_acct,
            accum_account: accum,
            expense_account: exp,
            intangible: a.intangible,
            posted: vec![],
            disposed: None,
        });
        self.log(actor, "asset.create", "fixed_asset", &a.tag, "", &format!("{} {}", a.name, usd(a.cost)), "", None);
        Ok(id)
    }

    /// Book depreciation schedule. Convention: depreciation starts in the month of acquisition
    /// (a policy choice to confirm with the CPA).
    pub fn book_schedule(&self, a: &FixedAsset) -> Vec<ScheduleRow> {
        let base = a.cost - a.salvage;
        let n = a.life_months as usize;
        let start = a.acquired.month_start();
        let mut amounts: Vec<Minor> = match a.method {
            DepMethod::StraightLine => split_even(base, n),
            DepMethod::DecliningBalance(pct) => {
                let mut v = vec![];
                let mut nbv = a.cost;
                for i in 0..n {
                    let mut d = mul_div(nbv, pct as i64, 100 * n as i64);
                    // switch to straight-line on the remainder when that is larger
                    let remaining = (n - i) as i64;
                    let sl = (nbv - a.salvage) / remaining.max(1);
                    if sl > d {
                        d = sl;
                    }
                    if i == n - 1 || nbv - d < a.salvage {
                        d = nbv - a.salvage;
                    }
                    v.push(d);
                    nbv -= d;
                }
                v
            }
            DepMethod::UnitsOfProduction(total, per_month) => {
                let mut v = vec![];
                let mut done = 0;
                let mut units = 0;
                while done < base && v.len() < 600 {
                    units += per_month;
                    let target = mul_div(base, units.min(total), total.max(1));
                    v.push(target - done);
                    done = target;
                }
                v
            }
        };
        if let Some((d, _, _)) = a.disposed {
            let keep = (Date::months_between(start, d.month_start()).max(0)) as usize;
            amounts.truncate(keep);
        }
        let mut acc = 0;
        amounts
            .into_iter()
            .enumerate()
            .map(|(i, d)| {
                acc += d;
                ScheduleRow { month_end: start.add_months(i as i32).month_end(), depreciation: d, accumulated: acc, net_book_value: a.cost - acc }
            })
            .collect()
    }

    /// Tax depreciation by tax year — kept separate from book depreciation.
    pub fn tax_schedule(&self, a: &FixedAsset) -> Vec<(i32, Minor)> {
        let y0 = a.acquired.y;
        let table: Vec<i64> = match a.tax_method {
            TaxDepMethod::Macrs5YearHalfYear => MACRS_5.to_vec(),
            TaxDepMethod::Macrs7YearHalfYear => MACRS_7.to_vec(),
            TaxDepMethod::Section179 => vec![1_000_000],
            TaxDepMethod::SameAsBook => {
                let mut by_year: Vec<(i32, Minor)> = vec![];
                for r in self.book_schedule(a) {
                    match by_year.iter_mut().find(|(y, _)| *y == r.month_end.y) {
                        Some(x) => x.1 += r.depreciation,
                        None => by_year.push((r.month_end.y, r.depreciation)),
                    }
                }
                return by_year;
            }
        };
        let mut out: Vec<(i32, Minor)> = table.iter().enumerate().map(|(i, p)| (y0 + i as i32, apply_rate_ppm(a.cost, *p))).collect();
        let sum: Minor = out.iter().map(|x| x.1).sum();
        if let Some(last) = out.last_mut() {
            last.1 += a.cost - sum;
        }
        out
    }

    pub fn asset_accumulated(&self, a: &FixedAsset) -> Minor {
        a.posted.iter().map(|p| p.1).sum()
    }

    /// Post every scheduled month ending on or before `through` that hasn't been posted.
    pub fn run_depreciation(&mut self, actor: &str, through: Date) -> R<usize> {
        self.require(actor, perm::ASSETS_MANAGE)?;
        let mut count = 0;
        for i in 0..self.assets.len() {
            count += self.depreciate_asset(actor, i, through)?;
        }
        if count > 0 {
            self.log(actor, "asset.depreciate", "depreciation_schedules", "-", "", &format!("{count} month(s) through {through}"), "", None);
        }
        Ok(count)
    }

    fn depreciate_asset(&mut self, actor: &str, i: usize, through: Date) -> R<usize> {
        let a = self.assets[i].clone();
        if a.disposed.is_some() {
            return Ok(0);
        }
        let mut count = 0;
        for row in self.book_schedule(&a) {
            if row.month_end > through || a.posted.iter().any(|p| p.0 == row.month_end) || row.depreciation == 0 {
                continue;
            }
            let je = self.post_system(
                actor,
                NewEntry {
                    date: row.month_end,
                    description: format!("{} — {} {}", if a.intangible { "Amortization" } else { "Depreciation" }, a.tag, row.month_end.month_label()),
                    source: Source::Depreciation(a.id),
                    lines: vec![Line::dr(a.expense_account, row.depreciation, &a.name), Line::cr(a.accum_account, row.depreciation, &a.name)],
                    attachments: vec![],
                },
            )?;
            self.assets[i].posted.push((row.month_end, row.depreciation, je));
            count += 1;
        }
        Ok(count)
    }

    pub fn dispose_asset(&mut self, actor: &str, id: Id, date: Date, proceeds: Minor, deposit_to: Id) -> R<Id> {
        self.require(actor, perm::ASSETS_MANAGE)?;
        let i = id as usize - 1;
        let a = self.assets.get(i).ok_or(AcctError::NotFound("Asset".into()))?.clone();
        if a.disposed.is_some() {
            return Err(AcctError::InvalidState("Asset already disposed.".into()));
        }
        // Catch up depreciation through the month before disposal.
        let prior = date.month_start().add_days(-1);
        self.depreciate_asset(actor, i, prior)?;
        let accum = self.asset_accumulated(&self.assets[i]);
        let nbv = a.cost - accum;
        let gain = proceeds - nbv;
        let mut lines = vec![];
        if proceeds > 0 {
            lines.push(Line::dr(deposit_to, proceeds, "Sale proceeds"));
        }
        if accum > 0 {
            lines.push(Line::dr(a.accum_account, accum, "Remove accumulated depreciation"));
        }
        if gain < 0 {
            lines.push(Line::dr(self.sys("loss_disposal"), -gain, "Loss on disposal"));
        }
        lines.push(Line::cr(a.asset_account, a.cost, "Remove asset cost"));
        if gain > 0 {
            lines.push(Line::cr(self.sys("gain_disposal"), gain, "Gain on disposal"));
        }
        let je = self.post_system(
            actor,
            NewEntry { date, description: format!("Disposal of {} {}", a.tag, a.name), source: Source::AssetDisposal(id), lines, attachments: vec![] },
        )?;
        self.assets[i].disposed = Some((date, proceeds, je));
        self.log(actor, "asset.dispose", "asset_disposal", &a.tag, "In service", "Disposed", &format!("proceeds {}", usd(proceeds)), Some(je));
        Ok(je)
    }

    // ═══════════════ tax ═══════════════

    pub fn add_jurisdiction(&mut self, actor: &str, name: &str, level: &str) -> R<Id> {
        self.require(actor, perm::TAX_MANAGE)?;
        let id = self.jurisdictions.len() as Id + 1;
        self.jurisdictions.push(TaxJurisdiction { id, name: name.into(), level: level.into() });
        self.log(actor, "tax.jurisdiction", "tax_jurisdictions", &id.to_string(), "", name, "", None);
        Ok(id)
    }

    /// Add a rate. A new rate for the same jurisdiction & name creates a new version and ends the old one.
    pub fn add_tax_rate(&mut self, actor: &str, jurisdiction: Id, name: &str, rate_ppm: i64, effective_from: Date, note: &str) -> R<Id> {
        self.require(actor, perm::TAX_MANAGE)?;
        if !(0..=300_000).contains(&rate_ppm) {
            return Err(AcctError::Validation("Rate must be between 0% and 30%.".into()));
        }
        let mut version = 1;
        let day_before = effective_from.add_days(-1);
        for r in self.tax_rates.iter_mut().filter(|r| r.jurisdiction == jurisdiction && r.name == name && r.effective_to.is_none()) {
            if r.effective_from >= effective_from {
                return Err(AcctError::Validation("A new version must start after the current one.".into()));
            }
            r.effective_to = Some(day_before);
            version = r.version + 1;
        }
        let id = self.tax_rates.len() as Id + 1;
        self.tax_rates.push(TaxRate { id, jurisdiction, name: name.into(), rate_ppm, effective_from, effective_to: None, version, note: note.into() });
        self.log(actor, "tax.rate", "tax_rates", &id.to_string(), "", &format!("{name} v{version}"), note, None);
        Ok(id)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_tax_txn(
        &mut self,
        date: Date,
        direction: TaxDirection,
        jurisdiction: Option<Id>,
        rate: Option<Id>,
        taxable_amount: Minor,
        tax: Minor,
        source: &str,
        je: Option<Id>,
    ) {
        let id = self.tax_txns.len() as Id + 1;
        self.tax_txns.push(TaxTransaction { id, date, direction, jurisdiction, rate, taxable_amount, tax, source: source.into(), je });
    }

    pub fn pay_sales_tax(&mut self, actor: &str, jurisdiction: Id, date: Date, amount: Minor, from_account: Id, reference: &str) -> R<Id> {
        self.require(actor, perm::TAX_MANAGE)?;
        let payable = -self.balance(self.sys("sales_tax"), None, Some(date));
        if amount <= 0 || amount > payable {
            return Err(AcctError::Validation(format!("Payment must be positive and at most the payable balance {}.", usd(payable))));
        }
        let tid = self.tax_txns.len() as Id + 1;
        let jname = self.jurisdictions.get(jurisdiction as usize - 1).map(|j| j.name.clone()).unwrap_or_default();
        let je = self.post_system(
            actor,
            NewEntry {
                date,
                description: format!("Sales tax payment — {jname} {reference}"),
                source: Source::TaxPayment(tid),
                lines: vec![Line::dr(self.sys("sales_tax"), amount, reference), Line::cr(from_account, amount, &jname)],
                attachments: vec![],
            },
        )?;
        self.record_tax_txn(date, TaxDirection::RemittedToAuthority, Some(jurisdiction), None, 0, amount, reference, Some(je));
        self.log(actor, "tax.payment", "tax_payments", &tid.to_string(), "", &usd(amount), reference, Some(je));
        Ok(je)
    }

    /// Per jurisdiction: (name, collected, remitted, outstanding).
    pub fn tax_liability_by_jurisdiction(&self, from: Date, to: Date) -> Vec<(String, Minor, Minor, Minor)> {
        let mut out = vec![];
        for j in &self.jurisdictions {
            let inr = |t: &&TaxTransaction| t.jurisdiction == Some(j.id) && t.date >= from && t.date <= to;
            let col: Minor = self.tax_txns.iter().filter(inr).filter(|t| t.direction == TaxDirection::CollectedFromCustomer).map(|t| t.tax).sum();
            let paid: Minor = self.tax_txns.iter().filter(inr).filter(|t| t.direction == TaxDirection::RemittedToAuthority).map(|t| t.tax).sum();
            out.push((j.name.clone(), col, paid, col - paid));
        }
        out
    }

    // ═══════════════ budgets & forecasts ═══════════════

    pub fn create_budget(&mut self, actor: &str, name: &str, fiscal_year: i32, department: &str, source: BudgetSource) -> R<Id> {
        self.require(actor, perm::BUDGETS_MANAGE)?;
        let pl: Vec<Id> = self
            .accounts
            .iter()
            .filter(|a| matches!(a.atype, AccountType::Revenue | AccountType::Expense) && a.active)
            .map(|a| a.id)
            .collect();
        let fy_start = Date::new(if self.settings.fiscal_year_start_month == 1 { fiscal_year } else { fiscal_year - 1 }, self.settings.fiscal_year_start_month, 1);
        let mut lines = vec![];
        let label;
        for acc in pl {
            let months: [Minor; 12] = match source {
                BudgetSource::Manual => [0; 12],
                BudgetSource::PriorYearActuals { growth_ppm } => {
                    let mut m = [0; 12];
                    for (i, slot) in m.iter_mut().enumerate() {
                        let s = fy_start.add_months(i as i32 - 12);
                        let act = self.natural_balance(acc, Some(s), Some(s.month_end()));
                        *slot = act + apply_rate_ppm(act, growth_ppm);
                    }
                    m
                }
                BudgetSource::HistoricalAverage { months } => {
                    let n = months.max(1) as i32;
                    let end = fy_start.add_days(-1);
                    let start = fy_start.add_months(-n);
                    let total = self.natural_balance(acc, Some(start), Some(end));
                    let avg = total / n as i64;
                    [avg; 12]
                }
            };
            if months.iter().any(|m| *m != 0) || matches!(source, BudgetSource::Manual) {
                lines.push(BudgetLine { account: acc, months });
            }
        }
        label = match source {
            BudgetSource::Manual => "Manual input".to_string(),
            BudgetSource::PriorYearActuals { growth_ppm } => format!("Prior-year actuals {:+}%", growth_ppm / 10_000),
            BudgetSource::HistoricalAverage { months } => format!("Average of last {months} months"),
        };
        let id = self.budgets.len() as Id + 1;
        self.budgets.push(Budget { id, name: name.into(), fiscal_year, department: department.into(), created_from: label.clone(), created_by: actor.into(), lines });
        self.log(actor, "budget.create", "budgets", &id.to_string(), "", &format!("{name} ({label})"), "", None);
        Ok(id)
    }

    pub fn set_budget_cell(&mut self, actor: &str, budget: Id, account: Id, month: usize, amount: Minor) -> R<()> {
        self.require(actor, perm::BUDGETS_MANAGE)?;
        let b = self.budgets.get_mut(budget as usize - 1).ok_or(AcctError::NotFound("Budget".into()))?;
        let before;
        match b.lines.iter_mut().find(|l| l.account == account) {
            Some(l) => {
                before = l.months[month];
                l.months[month] = amount;
            }
            None => {
                before = 0;
                let mut months = [0; 12];
                months[month] = amount;
                b.lines.push(BudgetLine { account, months });
            }
        }
        self.log(actor, "budget.update", "budget_lines", &format!("{budget}/{account}/{month}"), &usd(before), &usd(amount), "", None);
        Ok(())
    }

    pub fn add_scenario(&mut self, actor: &str, name: &str, revenue_growth_ppm: i64, expense_growth_ppm: i64, one_time_cash: Minor, notes: &str) -> R<Id> {
        self.require(actor, perm::BUDGETS_MANAGE)?;
        let id = self.scenarios.len() as Id + 1;
        self.scenarios.push(Scenario { id, name: name.into(), revenue_growth_ppm, expense_growth_ppm, one_time_cash, notes: notes.into() });
        self.log(actor, "forecast.scenario", "forecast_scenarios", &id.to_string(), "", name, "", None);
        Ok(id)
    }

    // ═══════════════ documents ═══════════════

    #[allow(clippy::too_many_arguments)]
    pub fn register_document(
        &mut self,
        actor: &str,
        file_name: &str,
        bytes_len: u64,
        fingerprint: u64,
        stored_as: &str,
        category: &str,
        vendor: Option<Id>,
        customer: Option<Id>,
        transaction: Option<Id>,
        notes: &str,
    ) -> R<Id> {
        self.require(actor, perm::DOCUMENTS_MANAGE)?;
        let ext = file_name.rsplit('.').next().unwrap_or("").to_lowercase();
        let allowed = ["pdf", "jpg", "jpeg", "png", "csv", "xlsx", "docx", "ofx", "qfx", "txt"];
        if !allowed.contains(&ext.as_str()) {
            return Err(AcctError::Validation(format!("'.{ext}' files aren't accepted. Allowed: PDF, JPG, PNG, CSV, XLSX, DOCX.")));
        }
        let id = self.documents.len() as Id + 1;
        let ts = self.now();
        let years = self.settings.document_retention_years;
        self.documents.push(FinancialDocument {
            id,
            file_name: file_name.into(),
            file_type: ext.to_uppercase(),
            uploaded: ts,
            uploaded_by: actor.into(),
            vendor,
            customer,
            transaction,
            category: category.into(),
            notes: notes.into(),
            retention: format!("Keep {years} years"),
            stored_as: stored_as.into(),
            size: bytes_len,
            fingerprint,
        });
        if let Some(t) = transaction {
            if let Some(e) = self.entries.get_mut(t as usize - 1) {
                if !e.attachments.contains(&id) {
                    e.attachments.push(id);
                }
            }
        }
        self.log(actor, "document.upload", "financial_document", &id.to_string(), "", file_name, "", transaction);
        Ok(id)
    }
}
