//! The accounting engine core: the `Books` aggregate, permissions, audit trail,
//! chart of accounts, accounting periods and the double-entry journal.
//!
//! Invariants enforced here (and only here):
//! * a posted entry has ≥ 2 lines and debits == credits;
//! * posted entries are never edited or deleted — corrections are reversals;
//! * nothing posts into a Closed or Locked period;
//! * every change writes a hash-chained, append-only audit event.

use super::date::{now_ts, Date};
use super::model::*;
use super::money::{usd, Minor};
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcctError {
    Forbidden(String),
    Unbalanced { debits: Minor, credits: Minor },
    TooFewLines,
    InvalidLine(String),
    PeriodClosed(String),
    NoPeriod(Date),
    NotFound(String),
    InvalidState(String),
    SelfApproval,
    Duplicate(String),
    Validation(String),
    Unauthenticated(String),
}

impl fmt::Display for AcctError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AcctError::Forbidden(p) => write!(f, "You don't have permission for this ({p})."),
            AcctError::Unbalanced { debits, credits } => write!(
                f,
                "Entry does not balance: debits {} vs credits {} (difference {}).",
                usd(*debits),
                usd(*credits),
                usd(debits - credits)
            ),
            AcctError::TooFewLines => write!(f, "A journal entry needs at least two lines."),
            AcctError::InvalidLine(s) => write!(f, "Invalid line: {s}"),
            AcctError::PeriodClosed(p) => write!(f, "Accounting period {p} is closed to postings."),
            AcctError::NoPeriod(d) => write!(f, "No accounting period exists for {d}."),
            AcctError::NotFound(s) => write!(f, "{s} was not found."),
            AcctError::InvalidState(s) => write!(f, "{s}"),
            AcctError::SelfApproval => write!(f, "Separation of duties: you can't approve your own transaction."),
            AcctError::Duplicate(s) => write!(f, "Possible duplicate: {s}"),
            AcctError::Validation(s) => write!(f, "{s}"),
            AcctError::Unauthenticated(s) => write!(f, "Rejected event: {s}"),
        }
    }
}

pub type R<T> = Result<T, AcctError>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Books {
    pub(crate) company: CompanyProfile,
    pub(crate) settings: Settings,
    pub(crate) users: Vec<User>,
    pub(crate) accounts: Vec<Account>,
    pub(crate) periods: Vec<Period>,
    pub(crate) period_history: Vec<PeriodEvent>,
    pub(crate) entries: Vec<JournalEntry>,
    pub(crate) recurring: Vec<RecurringEntry>,
    pub(crate) audit: Vec<AuditEvent>,
    pub(crate) customers: Vec<Customer>,
    pub(crate) invoices: Vec<Invoice>,
    pub(crate) customer_payments: Vec<CustomerPayment>,
    pub(crate) credit_notes: Vec<CreditNote>,
    pub(crate) vendors: Vec<Vendor>,
    pub(crate) bills: Vec<Bill>,
    pub(crate) vendor_payments: Vec<VendorPayment>,
    pub(crate) vendor_credits: Vec<VendorCredit>,
    pub(crate) expenses: Vec<Expense>,
    pub(crate) fin_accounts: Vec<FinancialAccount>,
    pub(crate) bank_txns: Vec<BankTransaction>,
    pub(crate) import_batches: Vec<ImportBatch>,
    pub(crate) reconciliations: Vec<Reconciliation>,
    pub(crate) events: Vec<EventRecord>,
    pub(crate) deferred: Vec<DeferredSchedule>,
    pub(crate) connectors: Vec<Connector>,
    pub(crate) assets: Vec<FixedAsset>,
    pub(crate) jurisdictions: Vec<TaxJurisdiction>,
    pub(crate) tax_rates: Vec<TaxRate>,
    pub(crate) tax_txns: Vec<TaxTransaction>,
    pub(crate) budgets: Vec<Budget>,
    pub(crate) scenarios: Vec<Scenario>,
    pub(crate) documents: Vec<FinancialDocument>,
    pub(crate) notifications: Vec<Notification>,
    pub(crate) reviews: Vec<ReviewRequest>,
    pub(crate) counters: Counters,
    /// Fixed clock used while seeding demo data / tests. `None` = wall clock.
    #[serde(skip)]
    pub(crate) clock: Option<i64>,
    /// Bumped on every mutation; UI caches (dashboard) invalidate on change.
    #[serde(skip)]
    pub(crate) revision: u64,
}

/// FNV-1a 64-bit — deterministic across builds (used for audit chain, fingerprints, signatures).
pub fn fnv64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

impl Books {
    // ───────────── construction ─────────────

    pub fn empty() -> Books {
        Books {
            company: CompanyProfile {
                legal_name: "BooksCraft Inc.".into(),
                entity_type: "C corporation".into(),
                ein_masked: "**-***4417".into(),
                state_of_incorporation: "Delaware".into(),
                address: "Registered office on file".into(),
            },
            settings: Settings {
                base_currency: "USD".into(),
                fiscal_year_start_month: 1,
                accounting_method: Basis::Accrual,
                je_approval_threshold: 1_000_000,
                require_docs_for_manual_je: false,
                expense_approval_threshold: 50_000,
                invoice_approval_threshold: 2_500_000,
                separation_of_duties: true,
                default_invoice_terms: 30,
                invoice_prefix: "INV-".into(),
                bill_prefix: "BILL-".into(),
                je_prefix: "JE-".into(),
                credit_note_prefix: "CN-".into(),
                form_1099_threshold: 200_000,
                burn_method: BurnMethod::Last3MonthsAverage,
                shop_principal: true,
                notify_pending_approvals: true,
                notify_overdue: true,
                audit_retention_years: 7,
                document_retention_years: 7,
                mileage_rate_ppm_cents: 70_000_000,
            },
            users: vec![
                User { id: "alex".into(), name: "Alex Rivera".into(), role: Role::SuperAdmin, delegate_to: None },
                User { id: "jordan".into(), name: "Jordan Lee".into(), role: Role::FinanceAdmin, delegate_to: None },
                User { id: "sam".into(), name: "Sam Patel".into(), role: Role::Accountant, delegate_to: None },
                User { id: "casey".into(), name: "Casey Kim".into(), role: Role::ApClerk, delegate_to: None },
                User { id: "riley".into(), name: "Riley Chen".into(), role: Role::ArClerk, delegate_to: None },
                User { id: "morgan".into(), name: "Morgan Diaz".into(), role: Role::Analyst, delegate_to: None },
                User { id: "taylor".into(), name: "Taylor Brooks, CPA".into(), role: Role::Auditor, delegate_to: None },
                User { id: "system".into(), name: "Accounting engine".into(), role: Role::SuperAdmin, delegate_to: None },
            ],
            accounts: vec![],
            periods: vec![],
            period_history: vec![],
            entries: vec![],
            recurring: vec![],
            audit: vec![],
            customers: vec![],
            invoices: vec![],
            customer_payments: vec![],
            credit_notes: vec![],
            vendors: vec![],
            bills: vec![],
            vendor_payments: vec![],
            vendor_credits: vec![],
            expenses: vec![],
            fin_accounts: vec![],
            bank_txns: vec![],
            import_batches: vec![],
            reconciliations: vec![],
            events: vec![],
            deferred: vec![],
            connectors: vec![
                Connector {
                    name: "Stripe".into(),
                    kind: "Payment processor".into(),
                    status: "Connected (signed webhooks)".into(),
                    secret_fingerprint: "whsec_••••9c1e".into(),
                },
                Connector {
                    name: "BooksCraft Subscriptions".into(),
                    kind: "Internal event bus".into(),
                    status: "Connected (outbox)".into(),
                    secret_fingerprint: "svc_••••a02f".into(),
                },
                Connector {
                    name: "BooksCraft Shop".into(),
                    kind: "Internal event bus".into(),
                    status: "Connected (outbox)".into(),
                    secret_fingerprint: "svc_••••77b3".into(),
                },
                Connector {
                    name: "BooksCraft Pay (future)".into(),
                    kind: "Proprietary processor".into(),
                    status: "Not connected — planned".into(),
                    secret_fingerprint: "-".into(),
                },
            ],
            assets: vec![],
            jurisdictions: vec![],
            tax_rates: vec![],
            tax_txns: vec![],
            budgets: vec![],
            scenarios: vec![],
            documents: vec![],
            notifications: vec![],
            reviews: vec![],
            counters: Counters::default(),
            clock: None,
            revision: 0,
        }
    }

    // ───────────── read access (UI gets shared references only) ─────────────

    pub fn company(&self) -> &CompanyProfile { &self.company }
    pub fn settings(&self) -> &Settings { &self.settings }
    pub fn users(&self) -> &[User] { &self.users }
    pub fn accounts(&self) -> &[Account] { &self.accounts }
    pub fn periods(&self) -> &[Period] { &self.periods }
    pub fn period_history(&self) -> &[PeriodEvent] { &self.period_history }
    pub fn entries(&self) -> &[JournalEntry] { &self.entries }
    pub fn recurring(&self) -> &[RecurringEntry] { &self.recurring }
    pub fn audit_log(&self) -> &[AuditEvent] { &self.audit }
    pub fn customers(&self) -> &[Customer] { &self.customers }
    pub fn invoices(&self) -> &[Invoice] { &self.invoices }
    pub fn customer_payments(&self) -> &[CustomerPayment] { &self.customer_payments }
    pub fn credit_notes(&self) -> &[CreditNote] { &self.credit_notes }
    pub fn vendors(&self) -> &[Vendor] { &self.vendors }
    pub fn bills(&self) -> &[Bill] { &self.bills }
    pub fn vendor_payments(&self) -> &[VendorPayment] { &self.vendor_payments }
    pub fn vendor_credits(&self) -> &[VendorCredit] { &self.vendor_credits }
    pub fn expenses(&self) -> &[Expense] { &self.expenses }
    pub fn fin_accounts(&self) -> &[FinancialAccount] { &self.fin_accounts }
    pub fn bank_txns(&self) -> &[BankTransaction] { &self.bank_txns }
    pub fn import_batches(&self) -> &[ImportBatch] { &self.import_batches }
    pub fn reconciliations(&self) -> &[Reconciliation] { &self.reconciliations }
    pub fn events(&self) -> &[EventRecord] { &self.events }
    pub fn deferred(&self) -> &[DeferredSchedule] { &self.deferred }
    pub fn connectors(&self) -> &[Connector] { &self.connectors }
    pub fn assets(&self) -> &[FixedAsset] { &self.assets }
    pub fn jurisdictions(&self) -> &[TaxJurisdiction] { &self.jurisdictions }
    pub fn tax_rates(&self) -> &[TaxRate] { &self.tax_rates }
    pub fn tax_txns(&self) -> &[TaxTransaction] { &self.tax_txns }
    pub fn budgets(&self) -> &[Budget] { &self.budgets }
    pub fn scenarios(&self) -> &[Scenario] { &self.scenarios }
    pub fn documents(&self) -> &[FinancialDocument] { &self.documents }
    pub fn notifications(&self) -> &[Notification] { &self.notifications }
    pub fn reviews(&self) -> &[ReviewRequest] { &self.reviews }
    pub fn revision(&self) -> u64 { self.revision }

    pub fn account(&self, id: Id) -> Option<&Account> {
        self.accounts.get((id as usize).wrapping_sub(1))
    }
    pub fn entry(&self, id: Id) -> Option<&JournalEntry> {
        self.entries.get((id as usize).wrapping_sub(1))
    }
    pub fn user(&self, id: &str) -> Option<&User> {
        self.users.iter().find(|u| u.id == id)
    }
    pub fn user_name(&self, id: &str) -> String {
        self.user(id).map(|u| u.name.clone()).unwrap_or_else(|| id.to_string())
    }
    pub fn account_label(&self, id: Id) -> String {
        self.account(id).map(|a| format!("{} {}", a.number, a.name)).unwrap_or_else(|| format!("#{id}"))
    }
    /// Look up a system account by its stable key (e.g. "cash_checking").
    pub fn sys(&self, key: &str) -> Id {
        self.accounts
            .iter()
            .find(|a| a.system_key.as_deref() == Some(key))
            .map(|a| a.id)
            .unwrap_or_else(|| panic!("system account '{key}' missing from chart of accounts"))
    }
    pub fn try_sys(&self, key: &str) -> Option<Id> {
        self.accounts.iter().find(|a| a.system_key.as_deref() == Some(key)).map(|a| a.id)
    }
    pub fn account_by_number(&self, number: &str) -> Option<Id> {
        self.accounts.iter().find(|a| a.number == number).map(|a| a.id)
    }

    pub(crate) fn now(&self) -> i64 {
        self.clock.unwrap_or_else(now_ts)
    }

    /// Fix the clock to a date (used by demo seeding and tests).
    pub fn set_clock_date(&mut self, d: Date) {
        self.clock = Some(d.days() * 86_400 + 15 * 3600);
    }
    pub fn release_clock(&mut self) {
        self.clock = None;
    }

    // ───────────── permissions ─────────────

    pub fn can(&self, actor: &str, p: &str) -> bool {
        self.user(actor).map(|u| u.role.has(p)).unwrap_or(false)
    }

    pub(crate) fn require(&self, actor: &str, p: &'static str) -> R<()> {
        #[cfg(test)]
        super::sync::trace::step(self, actor);
        if self.can(actor, p) { Ok(()) } else { Err(AcctError::Forbidden(p.to_string())) }
    }

    /// Change a user's role (audited; needs accounting.permissions.manage).
    pub fn set_user_role(&mut self, actor: &str, user: &str, role: Role) -> R<()> {
        self.require(actor, perm::PERMISSIONS_MANAGE)?;
        if actor == user {
            return Err(AcctError::Validation("You can't change your own role.".into()));
        }
        let idx = self.users.iter().position(|u| u.id == user).ok_or(AcctError::NotFound("User".into()))?;
        let before = self.users[idx].role.name().to_string();
        self.users[idx].role = role;
        self.log(actor, "permission.change", "user", user, &before, role.name(), "", None);
        Ok(())
    }

    pub fn set_delegate(&mut self, actor: &str, delegate: Option<String>) -> R<()> {
        let idx = self.users.iter().position(|u| u.id == actor).ok_or(AcctError::NotFound("User".into()))?;
        let before = format!("{:?}", self.users[idx].delegate_to);
        self.users[idx].delegate_to = delegate.clone();
        self.log(actor, "approval.delegate", "user", actor, &before, &format!("{delegate:?}"), "", None);
        Ok(())
    }

    // ───────────── audit trail ─────────────

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn log(
        &mut self,
        user: &str,
        action: &str,
        resource_type: &str,
        resource_id: &str,
        before: &str,
        after: &str,
        reason: &str,
        related: Option<Id>,
    ) {
        let prev_hash = self.audit.last().map(|e| e.hash).unwrap_or(0);
        let seq = self.audit.len() as u64 + 1;
        let ts = self.now();
        let mut ev = AuditEvent {
            seq,
            ts,
            user: user.into(),
            action: action.into(),
            resource_type: resource_type.into(),
            resource_id: resource_id.into(),
            ip: "desktop-session".into(),
            before: before.into(),
            after: after.into(),
            reason: reason.into(),
            related_txn: related,
            prev_hash,
            hash: 0,
        };
        ev.hash = Self::audit_hash(&ev);
        self.audit.push(ev);
        self.revision += 1;
    }

    fn audit_hash(e: &AuditEvent) -> u64 {
        let s = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}|{:?}|{}",
            e.seq, e.ts, e.user, e.action, e.resource_type, e.resource_id, e.before, e.after, e.reason, e.related_txn, e.prev_hash
        );
        fnv64(s.as_bytes())
    }

    /// Recompute the hash chain. Returns the first broken sequence number, if any.
    pub fn verify_audit_chain(&self) -> Result<usize, u64> {
        let mut prev = 0u64;
        for e in &self.audit {
            if e.prev_hash != prev || Self::audit_hash(e) != e.hash {
                return Err(e.seq);
            }
            prev = e.hash;
        }
        Ok(self.audit.len())
    }

    pub fn log_document_access(&mut self, actor: &str, doc: Id) -> R<()> {
        self.require(actor, perm::DOCUMENTS_READ)?;
        let name = self.documents.get(doc as usize - 1).map(|d| d.file_name.clone()).unwrap_or_default();
        self.log(actor, "document.access", "financial_document", &doc.to_string(), "", &name, "", None);
        Ok(())
    }

    /// Exports are restricted and audited.
    pub fn record_export(&mut self, actor: &str, what: &str, format: &str) -> R<()> {
        self.require(actor, perm::REPORTS_EXPORT)?;
        self.log(actor, "report.export", "report", what, "", format, "", None);
        Ok(())
    }

    pub(crate) fn notify(&mut self, to_role: Option<Role>, text: String) {
        let id = self.notifications.len() as Id + 1;
        let ts = self.now();
        self.notifications.push(Notification { id, ts, to_role, text, read: false });
    }

    pub fn mark_notifications_read(&mut self) {
        for n in &mut self.notifications {
            n.read = true;
        }
        self.revision += 1;
    }

    // ───────────── chart of accounts ─────────────

    #[allow(clippy::too_many_arguments)]
    pub fn create_account(
        &mut self,
        actor: &str,
        number: &str,
        name: &str,
        atype: AccountType,
        class: Class,
        subtype: &str,
        parent: Option<Id>,
        description: &str,
    ) -> R<Id> {
        self.require(actor, perm::ACCOUNTS_MANAGE)?;
        let number = number.trim();
        if number.is_empty() || name.trim().is_empty() {
            return Err(AcctError::Validation("Account number and name are required.".into()));
        }
        if self.accounts.iter().any(|a| a.number == number) {
            return Err(AcctError::Duplicate(format!("account number {number} already exists")));
        }
        let id = self.insert_account(number, name, atype, class, subtype, parent, None);
        self.accounts[id as usize - 1].description = description.into();
        self.log(actor, "account.create", "chart_of_accounts", &id.to_string(), "", &format!("{number} {name}"), "", None);
        Ok(id)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn insert_account(
        &mut self,
        number: &str,
        name: &str,
        atype: AccountType,
        class: Class,
        subtype: &str,
        parent: Option<Id>,
        key: Option<&str>,
    ) -> Id {
        let id = self.accounts.len() as Id + 1;
        let normal = match (atype, class) {
            (_, Class::ContraRevenue) => Side::Debit,
            (AccountType::Asset, _) if subtype == "Accumulated depreciation" => Side::Credit,
            (AccountType::Equity, _) if subtype == "Distributions" => Side::Debit,
            (AccountType::Asset | AccountType::Expense, _) => Side::Debit,
            _ => Side::Credit,
        };
        let cash_flow = match atype {
            AccountType::Asset => {
                if subtype == "Cash" || subtype == "Bank" {
                    CashFlowClass::Cash
                } else if class == Class::NonCurrentAsset && subtype != "Accumulated depreciation" {
                    CashFlowClass::Investing
                } else {
                    CashFlowClass::Operating
                }
            }
            AccountType::Liability => {
                if class == Class::LongTermLiability || subtype == "Loan" {
                    CashFlowClass::Financing
                } else {
                    CashFlowClass::Operating
                }
            }
            AccountType::Equity => {
                if class == Class::RetainedEarnings { CashFlowClass::None } else { CashFlowClass::Financing }
            }
            _ => CashFlowClass::None,
        };
        let tax_treatment = match atype {
            AccountType::Revenue => "Taxable when sold to taxable customers",
            AccountType::Expense => "Deductible (confirm with CPA)",
            _ => "Not applicable",
        };
        self.accounts.push(Account {
            id,
            number: number.into(),
            name: name.into(),
            atype,
            subtype: subtype.into(),
            description: String::new(),
            parent,
            normal,
            active: true,
            tax_treatment: tax_treatment.into(),
            class,
            cash_flow,
            is_header: false,
            system_key: key.map(|k| k.to_string()),
        });
        self.revision += 1;
        id
    }

    pub fn update_account(&mut self, actor: &str, id: Id, name: &str, description: &str, tax_treatment: &str) -> R<()> {
        self.require(actor, perm::ACCOUNTS_MANAGE)?;
        let a = self.accounts.get_mut(id as usize - 1).ok_or(AcctError::NotFound("Account".into()))?;
        let before = format!("{} | {} | {}", a.name, a.description, a.tax_treatment);
        a.name = name.into();
        a.description = description.into();
        a.tax_treatment = tax_treatment.into();
        let after = format!("{name} | {description} | {tax_treatment}");
        self.log(actor, "account.update", "chart_of_accounts", &id.to_string(), &before, &after, "", None);
        Ok(())
    }

    pub fn account_is_used(&self, id: Id) -> bool {
        self.entries.iter().any(|e| e.lines.iter().any(|l| l.account == id))
    }

    /// Accounts are never deleted once used; they can only be deactivated.
    pub fn set_account_active(&mut self, actor: &str, id: Id, active: bool) -> R<()> {
        self.require(actor, perm::ACCOUNTS_MANAGE)?;
        if !active && self.account_has_balance(id) {
            return Err(AcctError::Validation(
                "This account still has a balance. Move the balance with a journal entry before archiving.".into(),
            ));
        }
        if !active && self.fin_accounts.iter().any(|f| f.gl_account == id) {
            return Err(AcctError::Validation("A bank/card account is linked to this ledger account.".into()));
        }
        let a = self.accounts.get_mut(id as usize - 1).ok_or(AcctError::NotFound("Account".into()))?;
        let before = if a.active { "active" } else { "archived" };
        a.active = active;
        let after = if active { "active" } else { "archived" };
        self.log(actor, "account.status", "chart_of_accounts", &id.to_string(), before, after, "", None);
        Ok(())
    }

    /// Deleting is only possible for accounts that were never used by any entry.
    pub fn delete_unused_account(&mut self, actor: &str, id: Id) -> R<()> {
        self.require(actor, perm::ACCOUNTS_MANAGE)?;
        if self.account_is_used(id) {
            return Err(AcctError::InvalidState(
                "Accounts used by transactions can never be deleted — archive it instead.".into(),
            ));
        }
        Err(AcctError::InvalidState(
            "Account ids are permanent references; unused accounts are archived rather than removed.".into(),
        ))
    }

    fn account_has_balance(&self, id: Id) -> bool {
        self.balance(id, None, None) != 0
    }

    // ───────────── accounting periods ─────────────

    pub fn create_fiscal_year(&mut self, actor: &str, year: i32) -> R<()> {
        self.require(actor, perm::PERIODS_CLOSE)?;
        if self.periods.iter().any(|p| p.fiscal_year == year) {
            return Err(AcctError::Duplicate(format!("fiscal year {year} already has periods")));
        }
        let start_m = self.settings.fiscal_year_start_month;
        let first = Date::new(if start_m == 1 { year } else { year - 1 }, start_m, 1);
        for i in 0..12 {
            let s = first.add_months(i);
            let id = self.periods.len() as Id + 1;
            self.periods.push(Period {
                id,
                name: s.month_label(),
                start: s,
                end: s.month_end(),
                fiscal_year: year,
                status: PeriodStatus::Open,
            });
        }
        self.log(actor, "period.create_year", "accounting_periods", &year.to_string(), "", "12 monthly periods", "", None);
        Ok(())
    }

    pub fn period_for(&self, d: Date) -> Option<&Period> {
        self.periods.iter().find(|p| p.start <= d && d <= p.end)
    }

    pub(crate) fn check_postable(&self, d: Date) -> R<Id> {
        let p = self.period_for(d).ok_or(AcctError::NoPeriod(d))?;
        match p.status {
            PeriodStatus::Open | PeriodStatus::Closing => Ok(p.id),
            _ => Err(AcctError::PeriodClosed(format!("{} ({})", p.name, p.status.name()))),
        }
    }

    pub fn set_period_status(&mut self, actor: &str, period: Id, to: PeriodStatus, reason: &str) -> R<()> {
        let idx = period as usize - 1;
        let p = self.periods.get(idx).ok_or(AcctError::NotFound("Period".into()))?.clone();
        let from = p.status;
        use PeriodStatus::*;
        match (from, to) {
            (Open, Closing) | (Closing, Closed) | (Open, Closed) => self.require(actor, perm::PERIODS_CLOSE)?,
            (Closed, Locked) => self.require(actor, perm::PERIODS_CLOSE)?,
            (Closing, Open) => self.require(actor, perm::PERIODS_CLOSE)?,
            (Closed, Open) | (Locked, Closed) | (Locked, Open) => {
                self.require(actor, perm::PERIODS_REOPEN)?;
                if reason.trim().len() < 5 {
                    return Err(AcctError::Validation("Reopening a period needs a written reason.".into()));
                }
            }
            _ => return Err(AcctError::InvalidState(format!("Can't move a period from {} to {}.", from.name(), to.name()))),
        }
        if matches!(to, Closed) {
            // Periods close in order: every earlier period must already be closed.
            if self.periods.iter().any(|q| q.end < p.start && matches!(q.status, Open | Closing)) {
                return Err(AcctError::InvalidState("Close earlier periods first.".into()));
            }
            let pending: Vec<String> = self
                .entries
                .iter()
                .filter(|e| {
                    p.start <= e.txn_date && e.txn_date <= p.end && matches!(e.status, JeStatus::PendingApproval | JeStatus::Approved)
                })
                .map(|e| e.number.clone())
                .collect();
            if !pending.is_empty() {
                return Err(AcctError::InvalidState(format!(
                    "Unposted entries in this period need posting or voiding first: {}",
                    pending.join(", ")
                )));
            }
        }
        if matches!(to, Open) && matches!(from, Closed | Locked) {
            if self.periods.iter().any(|q| q.start > p.end && q.status == Locked) {
                return Err(AcctError::InvalidState("A later period is locked; unlock it first.".into()));
            }
        }
        self.periods[idx].status = to;
        let ts = self.now();
        self.period_history.push(PeriodEvent { period, ts, user: actor.into(), from, to, reason: reason.into() });
        if matches!(to, Open) && matches!(from, Closed | Locked) {
            self.notify(Some(Role::SuperAdmin), format!("{} was reopened by {}: {}", p.name, self.user_name(actor), reason));
        }
        self.log(actor, "period.status", "accounting_period", &p.name, from.name(), to.name(), reason, None);
        Ok(())
    }

    // ───────────── journal: validation & posting ─────────────

    pub(crate) fn validate_lines(&self, lines: &[Line]) -> R<()> {
        if lines.len() < 2 {
            return Err(AcctError::TooFewLines);
        }
        for (i, l) in lines.iter().enumerate() {
            if l.debit < 0 || l.credit < 0 {
                return Err(AcctError::InvalidLine(format!("line {} has a negative amount", i + 1)));
            }
            if (l.debit == 0) == (l.credit == 0) {
                return Err(AcctError::InvalidLine(format!("line {} needs either a debit or a credit", i + 1)));
            }
            let a = self.account(l.account).ok_or_else(|| AcctError::InvalidLine(format!("line {} has no account", i + 1)))?;
            if !a.active {
                return Err(AcctError::InvalidLine(format!("account {} is archived", a.number)));
            }
            if a.is_header {
                return Err(AcctError::InvalidLine(format!("{} {} is a summary account and can't take postings", a.number, a.name)));
            }
        }
        let d: i128 = lines.iter().map(|l| l.debit as i128).sum();
        let c: i128 = lines.iter().map(|l| l.credit as i128).sum();
        if d != c {
            return Err(AcctError::Unbalanced { debits: d as i64, credits: c as i64 });
        }
        Ok(())
    }

    fn next_je_number(&mut self) -> String {
        self.counters.je += 1;
        format!("{}{:06}", self.settings.je_prefix, self.counters.je)
    }

    /// Validate and post a system-generated entry in one atomic step.
    /// Nothing is written unless every check passes.
    pub(crate) fn post_system(&mut self, actor: &str, e: NewEntry) -> R<Id> {
        self.validate_lines(&e.lines)?;
        let period = self.check_postable(e.date)?;
        let id = self.entries.len() as Id + 1;
        let number = self.next_je_number();
        let ts = self.now();
        let today = Date::from_days(ts.div_euclid(86_400));
        let total = e.lines.iter().map(|l| l.debit).sum::<Minor>();
        let src = e.source.clone();
        self.entries.push(JournalEntry {
            id,
            number: number.clone(),
            txn_date: e.date,
            posting_date: Some(today),
            period: Some(period),
            description: e.description,
            source: e.source,
            currency: self.settings.base_currency.clone(),
            exchange_rate_ppm: 1_000_000,
            created_by: actor.into(),
            approved_by: None,
            created_at: ts,
            posted_at: Some(ts),
            status: JeStatus::Posted,
            attachments: e.attachments,
            lines: e.lines,
            reversal_of: None,
            reversed_by: None,
            notes: vec![],
        });
        self.log(
            actor,
            "journal.post",
            "journal_entry",
            &number,
            "",
            &format!("Posted {} ({}, {})", usd(total), src.kind(), src.record_id()),
            "",
            Some(id),
        );
        Ok(id)
    }

    /// Manual entry: create as Draft.
    pub fn create_draft(&mut self, actor: &str, e: NewEntry) -> R<Id> {
        self.require(actor, perm::JOURNAL_CREATE)?;
        if e.description.trim().is_empty() {
            return Err(AcctError::Validation("Add a description.".into()));
        }
        let id = self.entries.len() as Id + 1;
        let number = self.next_je_number();
        let ts = self.now();
        let period = self.period_for(e.date).map(|p| p.id);
        self.entries.push(JournalEntry {
            id,
            number: number.clone(),
            txn_date: e.date,
            posting_date: None,
            period,
            description: e.description,
            source: e.source,
            currency: self.settings.base_currency.clone(),
            exchange_rate_ppm: 1_000_000,
            created_by: actor.into(),
            approved_by: None,
            created_at: ts,
            posted_at: None,
            status: JeStatus::Draft,
            attachments: e.attachments,
            lines: e.lines,
            reversal_of: None,
            reversed_by: None,
            notes: vec![],
        });
        self.log(actor, "journal.create", "journal_entry", &number, "", "Draft created", "", Some(id));
        Ok(id)
    }

    /// Drafts may be edited; nothing else can.
    pub fn update_draft(&mut self, actor: &str, id: Id, e: NewEntry) -> R<()> {
        self.require(actor, perm::JOURNAL_CREATE)?;
        let period = self.period_for(e.date).map(|p| p.id);
        let je = self.entries.get_mut(id as usize - 1).ok_or(AcctError::NotFound("Journal entry".into()))?;
        if je.status != JeStatus::Draft {
            return Err(AcctError::InvalidState(format!(
                "{} is {} — only drafts can be edited. Posted entries are corrected by reversal.",
                je.number,
                je.status.name()
            )));
        }
        let before = format!("{} lines, {}", je.lines.len(), je.description);
        je.txn_date = e.date;
        je.period = period;
        je.description = e.description;
        je.lines = e.lines;
        je.attachments = e.attachments;
        let after = format!("{} lines, {}", je.lines.len(), je.description);
        let num = je.number.clone();
        self.log(actor, "journal.update_draft", "journal_entry", &num, &before, &after, "", Some(id));
        Ok(())
    }

    pub fn attach_to_entry(&mut self, actor: &str, id: Id, doc: Id) -> R<()> {
        self.require(actor, perm::DOCUMENTS_MANAGE)?;
        let je = self.entries.get_mut(id as usize - 1).ok_or(AcctError::NotFound("Journal entry".into()))?;
        // Attaching supporting documentation is allowed on posted entries: it adds evidence,
        // it does not change any amount, account or date.
        if !je.attachments.contains(&doc) {
            je.attachments.push(doc);
        }
        let num = je.number.clone();
        if let Some(d) = self.documents.get_mut(doc as usize - 1) {
            d.transaction = Some(id);
        }
        self.log(actor, "journal.attach", "journal_entry", &num, "", &format!("document #{doc}"), "", Some(id));
        Ok(())
    }

    fn entry_mut_checked(&mut self, id: Id) -> R<&mut JournalEntry> {
        self.entries.get_mut((id as usize).wrapping_sub(1)).ok_or(AcctError::NotFound("Journal entry".into()))
    }

    /// Draft -> Pending Approval (above threshold) or Approved.
    pub fn submit_entry(&mut self, actor: &str, id: Id) -> R<JeStatus> {
        self.require(actor, perm::JOURNAL_CREATE)?;
        let threshold = self.settings.je_approval_threshold;
        let need_docs = self.settings.require_docs_for_manual_je;
        let lines = self.entry(id).ok_or(AcctError::NotFound("Journal entry".into()))?.lines.clone();
        self.validate_lines(&lines)?;
        let je = self.entry_mut_checked(id)?;
        if je.status != JeStatus::Draft {
            return Err(AcctError::InvalidState("Only drafts can be submitted.".into()));
        }
        if need_docs && je.attachments.is_empty() && je.source == Source::Manual {
            return Err(AcctError::Validation("Manual journal entries need supporting documentation attached.".into()));
        }
        let total = je.total_debits();
        je.status = if total >= threshold { JeStatus::PendingApproval } else { JeStatus::Approved };
        let st = je.status;
        let num = je.number.clone();
        if st == JeStatus::PendingApproval {
            self.notify(Some(Role::FinanceAdmin), format!("{num} ({}) is waiting for approval", usd(total)));
        }
        self.log(actor, "journal.submit", "journal_entry", &num, "Draft", st.name(), "", Some(id));
        Ok(st)
    }

    pub fn approve_entry(&mut self, actor: &str, id: Id) -> R<()> {
        self.require(actor, perm::JOURNAL_APPROVE)?;
        let sod = self.settings.separation_of_duties;
        let je = self.entry_mut_checked(id)?;
        if je.status != JeStatus::PendingApproval {
            return Err(AcctError::InvalidState(format!("{} is not waiting for approval.", je.number)));
        }
        if sod && je.created_by == actor {
            return Err(AcctError::SelfApproval);
        }
        je.status = JeStatus::Approved;
        je.approved_by = Some(actor.into());
        let num = je.number.clone();
        self.log(actor, "journal.approve", "journal_entry", &num, "Pending Approval", "Approved", "", Some(id));
        Ok(())
    }

    pub fn reject_entry(&mut self, actor: &str, id: Id, reason: &str) -> R<()> {
        self.require(actor, perm::JOURNAL_APPROVE)?;
        if reason.trim().is_empty() {
            return Err(AcctError::Validation("Explain why the entry is rejected.".into()));
        }
        let je = self.entry_mut_checked(id)?;
        if je.status != JeStatus::PendingApproval {
            return Err(AcctError::InvalidState("Only entries waiting for approval can be rejected.".into()));
        }
        je.status = JeStatus::Draft;
        je.notes.push(format!("Rejected: {reason}"));
        let num = je.number.clone();
        self.log(actor, "journal.reject", "journal_entry", &num, "Pending Approval", "Draft", reason, Some(id));
        Ok(())
    }

    /// Approved -> Posted. Atomic: validation happens before any change.
    pub fn post_entry(&mut self, actor: &str, id: Id) -> R<()> {
        self.require(actor, perm::JOURNAL_POST)?;
        let je = self.entry(id).ok_or(AcctError::NotFound("Journal entry".into()))?.clone();
        if je.status != JeStatus::Approved {
            return Err(AcctError::InvalidState(format!(
                "{} is {}; only approved entries can be posted.",
                je.number,
                je.status.name()
            )));
        }
        self.validate_lines(&je.lines)?;
        let period = self.check_postable(je.txn_date)?;
        let ts = self.now();
        let today = Date::from_days(ts.div_euclid(86_400));
        let e = self.entry_mut_checked(id)?;
        e.status = JeStatus::Posted;
        e.period = Some(period);
        e.posted_at = Some(ts);
        e.posting_date = Some(today);
        let total = e.total_debits();
        self.log(actor, "journal.post", "journal_entry", &je.number, "Approved", &format!("Posted {}", usd(total)), "", Some(id));
        Ok(())
    }

    /// Void is only for entries that never reached the ledger.
    pub fn void_entry(&mut self, actor: &str, id: Id, reason: &str) -> R<()> {
        self.require(actor, perm::JOURNAL_CREATE)?;
        let je = self.entry_mut_checked(id)?;
        if !matches!(je.status, JeStatus::Draft | JeStatus::PendingApproval | JeStatus::Approved) {
            return Err(AcctError::InvalidState(
                "Posted entries can't be voided or deleted — reverse them instead.".into(),
            ));
        }
        let before = je.status.name().to_string();
        je.status = JeStatus::Void;
        let num = je.number.clone();
        self.log(actor, "journal.void", "journal_entry", &num, &before, "Void", reason, Some(id));
        Ok(())
    }

    /// Create and post a mirror entry; mark the original Reversed. The original's lines never change.
    pub fn reverse_entry(&mut self, actor: &str, id: Id, date: Date, reason: &str) -> R<Id> {
        self.require(actor, perm::JOURNAL_REVERSE)?;
        if reason.trim().is_empty() {
            return Err(AcctError::Validation("A reversal needs a reason.".into()));
        }
        self.reverse_internal(actor, id, date, reason)
    }

    pub(crate) fn reverse_internal(&mut self, actor: &str, id: Id, date: Date, reason: &str) -> R<Id> {
        let orig = self.entry(id).ok_or(AcctError::NotFound("Journal entry".into()))?.clone();
        if orig.status != JeStatus::Posted {
            return Err(AcctError::InvalidState(format!("{} is {}; only posted entries can be reversed.", orig.number, orig.status.name())));
        }
        if date < orig.txn_date {
            return Err(AcctError::Validation("The reversal date can't be before the original entry.".into()));
        }
        let lines = orig
            .lines
            .iter()
            .map(|l| Line { account: l.account, debit: l.credit, credit: l.debit, memo: l.memo.clone(), department: l.department.clone() })
            .collect();
        let rid = self.post_system(
            actor,
            NewEntry {
                date,
                description: format!("Reversal of {}: {}", orig.number, reason),
                source: Source::Reversal(id),
                lines,
                attachments: vec![],
            },
        )?;
        self.entries[rid as usize - 1].reversal_of = Some(id);
        let o = &mut self.entries[id as usize - 1];
        o.status = JeStatus::Reversed;
        o.reversed_by = Some(rid);
        self.log(actor, "journal.reverse", "journal_entry", &orig.number, "Posted", "Reversed", reason, Some(rid));
        Ok(rid)
    }

    // ───────────── recurring entries ─────────────

    pub fn add_recurring(&mut self, actor: &str, name: &str, every_months: u32, next: Date, lines: Vec<Line>) -> R<Id> {
        self.require(actor, perm::JOURNAL_CREATE)?;
        self.validate_lines(&lines)?;
        let id = self.recurring.len() as Id + 1;
        self.recurring.push(RecurringEntry {
            id,
            name: name.into(),
            every_months: every_months.max(1),
            next_date: next,
            end_date: None,
            lines,
            active: true,
            generated: vec![],
        });
        self.log(actor, "recurring.create", "recurring_journal_entry", &id.to_string(), "", name, "", None);
        Ok(id)
    }

    /// Generates *drafts* for every due occurrence (never posts automatically).
    pub fn generate_recurring(&mut self, actor: &str, through: Date) -> R<usize> {
        self.require(actor, perm::JOURNAL_CREATE)?;
        let mut made = 0;
        for i in 0..self.recurring.len() {
            loop {
                let r = self.recurring[i].clone();
                if !r.active || r.next_date > through || r.end_date.is_some_and(|e| r.next_date > e) {
                    break;
                }
                let id = self.create_draft(
                    actor,
                    NewEntry {
                        date: r.next_date,
                        description: format!("{} ({})", r.name, r.next_date.month_label()),
                        source: Source::Recurring(r.id),
                        lines: r.lines.clone(),
                        attachments: vec![],
                    },
                )?;
                let rr = &mut self.recurring[i];
                rr.generated.push(id);
                rr.next_date = rr.next_date.add_months(rr.every_months as i32);
                made += 1;
            }
        }
        Ok(made)
    }

    // ───────────── balances (all derived from posted lines) ─────────────

    /// Posted ledger lines with their entry.
    pub fn ledger_lines(&self) -> impl Iterator<Item = (&JournalEntry, usize, &Line)> {
        self.entries
            .iter()
            .filter(|e| e.status.in_ledger())
            .flat_map(|e| e.lines.iter().enumerate().map(move |(i, l)| (e, i, l)))
    }

    /// Debit-positive balance over [from, to] (inclusive), by transaction date.
    pub fn balance(&self, account: Id, from: Option<Date>, to: Option<Date>) -> Minor {
        self.ledger_lines()
            .filter(|(e, _, l)| {
                l.account == account && from.is_none_or(|f| e.txn_date >= f) && to.is_none_or(|t| e.txn_date <= t)
            })
            .map(|(_, _, l)| l.signed())
            .sum()
    }

    /// Balance in the account's normal direction.
    pub fn natural_balance(&self, account: Id, from: Option<Date>, to: Option<Date>) -> Minor {
        let b = self.balance(account, from, to);
        match self.account(account).map(|a| a.normal) {
            Some(Side::Credit) => -b,
            _ => b,
        }
    }

    /// Book balance of a cash-type GL account as of a date.
    pub fn book_balance(&self, gl: Id, as_of: Date) -> Minor {
        self.balance(gl, None, Some(as_of))
    }

    pub fn fiscal_year_start(&self, d: Date) -> Date {
        let m = self.settings.fiscal_year_start_month;
        let candidate = Date::new(d.y, m, 1);
        if candidate <= d { candidate } else { Date::new(d.y - 1, m, 1) }
    }

    // ───────────── settings ─────────────

    pub fn update_settings(&mut self, actor: &str, s: Settings, reason: &str) -> R<()> {
        self.require(actor, perm::SETTINGS_MANAGE)?;
        if !(1..=12).contains(&s.fiscal_year_start_month) {
            return Err(AcctError::Validation("Fiscal year start month must be 1–12.".into()));
        }
        if s.fiscal_year_start_month != self.settings.fiscal_year_start_month && !self.entries.is_empty() {
            return Err(AcctError::Validation(
                "The fiscal year can't change once entries exist; ask your CPA about a short-period change.".into(),
            ));
        }
        let before = serde_json::to_string(&self.settings).unwrap_or_default();
        let after = serde_json::to_string(&s).unwrap_or_default();
        self.settings = s;
        self.log(actor, "settings.update", "accounting_settings", "company", &before, &after, reason, None);
        Ok(())
    }

    pub fn update_company(&mut self, actor: &str, c: CompanyProfile) -> R<()> {
        self.require(actor, perm::SETTINGS_MANAGE)?;
        let before = format!("{} / {}", self.company.legal_name, self.company.entity_type);
        let after = format!("{} / {}", c.legal_name, c.entity_type);
        self.company = c;
        self.log(actor, "settings.company", "accounting_companies", "company", &before, &after, "", None);
        Ok(())
    }

    /// Integrity check of the whole ledger (run on load and on demand).
    pub fn integrity_report(&self) -> Vec<String> {
        let mut problems = vec![];
        for e in &self.entries {
            if e.status.in_ledger() {
                if !e.is_balanced() {
                    problems.push(format!("{} does not balance", e.number));
                }
                if e.lines.len() < 2 {
                    problems.push(format!("{} has fewer than two lines", e.number));
                }
            }
        }
        let tb: Minor = self.ledger_lines().map(|(_, _, l)| l.signed()).sum();
        if tb != 0 {
            problems.push(format!("Ledger debits and credits differ by {}", usd(tb)));
        }
        if let Err(seq) = self.verify_audit_chain() {
            problems.push(format!("Audit log hash chain breaks at event {seq}"));
        }
        problems
    }

    pub fn add_review_request(&mut self, actor: &str, subject: &str, detail: &str, related: Option<Id>) -> R<Id> {
        self.require(actor, perm::REVIEW_REQUEST)?;
        if subject.trim().is_empty() {
            return Err(AcctError::Validation("Add a subject.".into()));
        }
        let id = self.reviews.len() as Id + 1;
        let ts = self.now();
        self.reviews.push(ReviewRequest {
            id,
            ts,
            by: actor.into(),
            subject: subject.into(),
            detail: detail.into(),
            related_txn: related,
            status: "Open".into(),
            response: String::new(),
        });
        self.notify(Some(Role::FinanceAdmin), format!("Adjustment request from {}: {}", self.user_name(actor), subject));
        self.log(actor, "review.request", "review_request", &id.to_string(), "", subject, "", related);
        Ok(id)
    }

    pub fn respond_review(&mut self, actor: &str, id: Id, response: &str) -> R<()> {
        self.require(actor, perm::JOURNAL_CREATE)?;
        let r = self.reviews.get_mut(id as usize - 1).ok_or(AcctError::NotFound("Request".into()))?;
        r.status = "Addressed".into();
        r.response = response.into();
        self.log(actor, "review.respond", "review_request", &id.to_string(), "Open", "Addressed", response, None);
        Ok(())
    }
}
