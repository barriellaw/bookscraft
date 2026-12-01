//! Data model for the accounting domain. Every record carries an id and timestamps;
//! relations are by id (normalized), mirroring the database tables in the blueprint.

use super::date::Date;
use super::money::Minor;
use serde::{Deserialize, Serialize};

pub type Id = u32;

// ───────────────────────────── Security ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Role {
    SuperAdmin,
    FinanceAdmin,
    Accountant,
    ApClerk,
    ArClerk,
    Analyst,
    Auditor,
}

pub mod perm {
    pub const DASHBOARD_READ: &str = "accounting.dashboard.read";
    pub const LEDGER_READ: &str = "accounting.ledger.read";
    pub const JOURNAL_CREATE: &str = "accounting.journal.create";
    pub const JOURNAL_APPROVE: &str = "accounting.journal.approve";
    pub const JOURNAL_POST: &str = "accounting.journal.post";
    pub const JOURNAL_REVERSE: &str = "accounting.journal.reverse";
    pub const ACCOUNTS_MANAGE: &str = "accounting.accounts.manage";
    pub const EXPENSES_CREATE: &str = "accounting.expenses.create";
    pub const EXPENSES_APPROVE: &str = "accounting.expenses.approve";
    pub const INVOICES_MANAGE: &str = "accounting.invoices.manage";
    pub const BILLS_MANAGE: &str = "accounting.bills.manage";
    pub const BILLS_APPROVE: &str = "accounting.bills.approve";
    pub const BANKING_MANAGE: &str = "accounting.banking.manage";
    pub const BANKING_RECONCILE: &str = "accounting.banking.reconcile";
    pub const PERIODS_CLOSE: &str = "accounting.periods.close";
    pub const PERIODS_REOPEN: &str = "accounting.periods.reopen";
    pub const REPORTS_READ: &str = "accounting.reports.read";
    pub const REPORTS_EXPORT: &str = "accounting.reports.export";
    pub const SETTINGS_MANAGE: &str = "accounting.settings.manage";
    pub const AUDIT_READ: &str = "accounting.audit.read";
    pub const DOCUMENTS_READ: &str = "accounting.documents.read";
    pub const DOCUMENTS_MANAGE: &str = "accounting.documents.manage";
    pub const ASSETS_MANAGE: &str = "accounting.assets.manage";
    pub const TAX_MANAGE: &str = "accounting.tax.manage";
    pub const BUDGETS_MANAGE: &str = "accounting.budgets.manage";
    pub const EVENTS_PROCESS: &str = "accounting.events.process";
    pub const PERMISSIONS_MANAGE: &str = "accounting.permissions.manage";
    pub const REVIEW_REQUEST: &str = "accounting.review.request";

    pub const ALL: &[&str] = &[
        DASHBOARD_READ, LEDGER_READ, JOURNAL_CREATE, JOURNAL_APPROVE, JOURNAL_POST, JOURNAL_REVERSE, ACCOUNTS_MANAGE,
        EXPENSES_CREATE, EXPENSES_APPROVE, INVOICES_MANAGE, BILLS_MANAGE, BILLS_APPROVE, BANKING_MANAGE,
        BANKING_RECONCILE, PERIODS_CLOSE, PERIODS_REOPEN, REPORTS_READ, REPORTS_EXPORT, SETTINGS_MANAGE, AUDIT_READ,
        DOCUMENTS_READ, DOCUMENTS_MANAGE, ASSETS_MANAGE, TAX_MANAGE, BUDGETS_MANAGE, EVENTS_PROCESS,
        PERMISSIONS_MANAGE, REVIEW_REQUEST,
    ];
}

impl Role {
    pub const ALL: [Role; 7] =
        [Role::SuperAdmin, Role::FinanceAdmin, Role::Accountant, Role::ApClerk, Role::ArClerk, Role::Analyst, Role::Auditor];

    pub fn name(self) -> &'static str {
        match self {
            Role::SuperAdmin => "Super Administrator",
            Role::FinanceAdmin => "Finance Administrator",
            Role::Accountant => "Accountant",
            Role::ApClerk => "Accounts Payable Clerk",
            Role::ArClerk => "Accounts Receivable Clerk",
            Role::Analyst => "Financial Analyst",
            Role::Auditor => "Auditor / CPA (read-only)",
        }
    }

    pub fn permissions(self) -> Vec<&'static str> {
        use perm::*;
        match self {
            Role::SuperAdmin => ALL.to_vec(),
            Role::FinanceAdmin => ALL
                .iter()
                .copied()
                .filter(|p| ![PERIODS_REOPEN, SETTINGS_MANAGE, PERMISSIONS_MANAGE, REVIEW_REQUEST].contains(p))
                .collect(),
            Role::Accountant => vec![
                DASHBOARD_READ, LEDGER_READ, JOURNAL_CREATE, JOURNAL_POST, EXPENSES_CREATE, INVOICES_MANAGE,
                BILLS_MANAGE, BANKING_MANAGE, BANKING_RECONCILE, REPORTS_READ, REPORTS_EXPORT, DOCUMENTS_READ,
                DOCUMENTS_MANAGE, ASSETS_MANAGE, EVENTS_PROCESS, TAX_MANAGE,
            ],
            Role::ApClerk => vec![DASHBOARD_READ, BILLS_MANAGE, EXPENSES_CREATE, DOCUMENTS_READ, DOCUMENTS_MANAGE],
            Role::ArClerk => vec![DASHBOARD_READ, INVOICES_MANAGE, DOCUMENTS_READ, DOCUMENTS_MANAGE],
            Role::Analyst => vec![DASHBOARD_READ, LEDGER_READ, REPORTS_READ, REPORTS_EXPORT, BUDGETS_MANAGE, DOCUMENTS_READ],
            Role::Auditor => vec![
                DASHBOARD_READ, LEDGER_READ, REPORTS_READ, REPORTS_EXPORT, AUDIT_READ, DOCUMENTS_READ, REVIEW_REQUEST,
            ],
        }
    }

    pub fn has(self, p: &str) -> bool {
        self.permissions().contains(&p)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub name: String,
    pub role: Role,
    pub delegate_to: Option<String>,
}

// ───────────────────────────── Chart of accounts ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AccountType {
    Asset,
    Liability,
    Equity,
    Revenue,
    Expense,
}

impl AccountType {
    pub const ALL: [AccountType; 5] =
        [AccountType::Asset, AccountType::Liability, AccountType::Equity, AccountType::Revenue, AccountType::Expense];
    pub fn name(self) -> &'static str {
        match self {
            AccountType::Asset => "Assets",
            AccountType::Liability => "Liabilities",
            AccountType::Equity => "Equity",
            AccountType::Revenue => "Revenue",
            AccountType::Expense => "Expenses",
        }
    }
    pub fn is_balance_sheet(self) -> bool {
        matches!(self, AccountType::Asset | AccountType::Liability | AccountType::Equity)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    Debit,
    Credit,
}

/// Where an account appears on the financial statements.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Class {
    CurrentAsset,
    NonCurrentAsset,
    CurrentLiability,
    LongTermLiability,
    Equity,
    RetainedEarnings,
    Revenue,
    ContraRevenue,
    OtherIncome,
    CostOfSales,
    OperatingExpense,
    OtherExpense,
}

impl Class {
    pub fn name(self) -> &'static str {
        match self {
            Class::CurrentAsset => "Current asset",
            Class::NonCurrentAsset => "Non-current asset",
            Class::CurrentLiability => "Current liability",
            Class::LongTermLiability => "Long-term liability",
            Class::Equity => "Equity",
            Class::RetainedEarnings => "Retained earnings",
            Class::Revenue => "Revenue",
            Class::ContraRevenue => "Contra-revenue",
            Class::OtherIncome => "Other income",
            Class::CostOfSales => "Cost of sales",
            Class::OperatingExpense => "Operating expense",
            Class::OtherExpense => "Other expense",
        }
    }
}

/// Cash-flow statement grouping for balance-sheet accounts (indirect method).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CashFlowClass {
    Cash,
    Operating,
    Investing,
    Financing,
    None,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Account {
    pub id: Id,
    pub number: String,
    pub name: String,
    pub atype: AccountType,
    pub subtype: String,
    pub description: String,
    pub parent: Option<Id>,
    pub normal: Side,
    pub active: bool,
    pub tax_treatment: String,
    pub class: Class,
    pub cash_flow: CashFlowClass,
    pub is_header: bool,
    pub system_key: Option<String>,
}

// ───────────────────────────── Periods ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PeriodStatus {
    Open,
    Closing,
    Closed,
    Locked,
}

impl PeriodStatus {
    pub fn name(self) -> &'static str {
        match self {
            PeriodStatus::Open => "Open",
            PeriodStatus::Closing => "Closing",
            PeriodStatus::Closed => "Closed",
            PeriodStatus::Locked => "Locked",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Period {
    pub id: Id,
    pub name: String,
    pub start: Date,
    pub end: Date,
    pub fiscal_year: i32,
    pub status: PeriodStatus,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PeriodEvent {
    pub period: Id,
    pub ts: i64,
    pub user: String,
    pub from: PeriodStatus,
    pub to: PeriodStatus,
    pub reason: String,
}

// ───────────────────────────── Journal ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JeStatus {
    Draft,
    PendingApproval,
    Approved,
    Posted,
    Reversed,
    Void,
}

impl JeStatus {
    pub fn name(self) -> &'static str {
        match self {
            JeStatus::Draft => "Draft",
            JeStatus::PendingApproval => "Pending Approval",
            JeStatus::Approved => "Approved",
            JeStatus::Posted => "Posted",
            JeStatus::Reversed => "Reversed",
            JeStatus::Void => "Void",
        }
    }
    /// Counts in the general ledger.
    pub fn in_ledger(self) -> bool {
        matches!(self, JeStatus::Posted | JeStatus::Reversed)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    Manual,
    OpeningBalance,
    Invoice(Id),
    CustomerPayment(Id),
    CreditNote(Id),
    InvoiceWriteOff(Id),
    Bill(Id),
    VendorPayment(Id),
    VendorCredit(Id),
    Expense(Id),
    Reimbursement(Id),
    BankTransaction(Id),
    Transfer,
    Deposit,
    ReconciliationAdjustment(Id),
    SourceEvent(String),
    RevenueRecognition(Id),
    Depreciation(Id),
    AssetDisposal(Id),
    TaxPayment(Id),
    Reversal(Id),
    Recurring(Id),
    YearEndClose(i32),
}

impl Source {
    pub fn kind(&self) -> &'static str {
        match self {
            Source::Manual => "Manual entry",
            Source::OpeningBalance => "Opening balance",
            Source::Invoice(_) => "Invoice",
            Source::CustomerPayment(_) => "Customer payment",
            Source::CreditNote(_) => "Credit note",
            Source::InvoiceWriteOff(_) => "Invoice write-off",
            Source::Bill(_) => "Vendor bill",
            Source::VendorPayment(_) => "Vendor payment",
            Source::VendorCredit(_) => "Vendor credit",
            Source::Expense(_) => "Expense",
            Source::Reimbursement(_) => "Reimbursement",
            Source::BankTransaction(_) => "Bank transaction",
            Source::Transfer => "Transfer",
            Source::Deposit => "Bank deposit",
            Source::ReconciliationAdjustment(_) => "Reconciliation adjustment",
            Source::SourceEvent(_) => "Integration event",
            Source::RevenueRecognition(_) => "Revenue recognition",
            Source::Depreciation(_) => "Depreciation",
            Source::AssetDisposal(_) => "Asset disposal",
            Source::TaxPayment(_) => "Tax payment",
            Source::Reversal(_) => "Reversal",
            Source::Recurring(_) => "Recurring entry",
            Source::YearEndClose(_) => "Year-end closing",
        }
    }
    pub fn record_id(&self) -> String {
        match self {
            Source::Manual | Source::OpeningBalance | Source::Transfer | Source::Deposit => "-".into(),
            Source::SourceEvent(s) => s.clone(),
            Source::YearEndClose(y) => format!("FY{y}"),
            Source::Invoice(i)
            | Source::CustomerPayment(i)
            | Source::CreditNote(i)
            | Source::InvoiceWriteOff(i)
            | Source::Bill(i)
            | Source::VendorPayment(i)
            | Source::VendorCredit(i)
            | Source::Expense(i)
            | Source::Reimbursement(i)
            | Source::BankTransaction(i)
            | Source::ReconciliationAdjustment(i)
            | Source::RevenueRecognition(i)
            | Source::Depreciation(i)
            | Source::AssetDisposal(i)
            | Source::TaxPayment(i)
            | Source::Reversal(i)
            | Source::Recurring(i) => format!("#{i}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub account: Id,
    pub debit: Minor,
    pub credit: Minor,
    pub memo: String,
    pub department: String,
}

impl Line {
    pub fn dr(account: Id, amount: Minor, memo: &str) -> Self {
        Line { account, debit: amount, credit: 0, memo: memo.into(), department: String::new() }
    }
    pub fn cr(account: Id, amount: Minor, memo: &str) -> Self {
        Line { account, debit: 0, credit: amount, memo: memo.into(), department: String::new() }
    }
    pub fn signed(&self) -> Minor {
        self.debit - self.credit
    }
}

/// Input for creating an entry.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NewEntry {
    pub date: Date,
    pub description: String,
    pub source: Source,
    pub lines: Vec<Line>,
    pub attachments: Vec<Id>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JournalEntry {
    pub id: Id,
    pub number: String,
    pub txn_date: Date,
    pub posting_date: Option<Date>,
    pub period: Option<Id>,
    pub description: String,
    pub source: Source,
    pub currency: String,
    /// Exchange rate to base currency in ppm (1_000_000 = 1.0).
    pub exchange_rate_ppm: i64,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub created_at: i64,
    pub posted_at: Option<i64>,
    pub status: JeStatus,
    pub attachments: Vec<Id>,
    pub lines: Vec<Line>,
    pub reversal_of: Option<Id>,
    pub reversed_by: Option<Id>,
    pub notes: Vec<String>,
}

impl JournalEntry {
    pub fn total_debits(&self) -> Minor {
        self.lines.iter().map(|l| l.debit).sum()
    }
    pub fn total_credits(&self) -> Minor {
        self.lines.iter().map(|l| l.credit).sum()
    }
    pub fn is_balanced(&self) -> bool {
        self.total_debits() == self.total_credits()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecurringEntry {
    pub id: Id,
    pub name: String,
    pub every_months: u32,
    pub next_date: Date,
    pub end_date: Option<Date>,
    pub lines: Vec<Line>,
    pub active: bool,
    pub generated: Vec<Id>,
}

// ───────────────────────────── Audit ─────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuditEvent {
    pub seq: u64,
    pub ts: i64,
    pub user: String,
    pub action: String,
    pub resource_type: String,
    pub resource_id: String,
    pub ip: String,
    pub before: String,
    pub after: String,
    pub reason: String,
    pub related_txn: Option<Id>,
    pub prev_hash: u64,
    pub hash: u64,
}

// ───────────────────────────── Receivables ─────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Customer {
    pub id: Id,
    pub name: String,
    pub email: String,
    pub terms_days: i64,
    pub tax_exempt: bool,
    pub active: bool,
    pub notes: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InvoiceStatus {
    Draft,
    PendingApproval,
    Sent,
    PartiallyPaid,
    Paid,
    Overdue,
    Cancelled,
    WrittenOff,
}

impl InvoiceStatus {
    pub fn name(self) -> &'static str {
        match self {
            InvoiceStatus::Draft => "Draft",
            InvoiceStatus::PendingApproval => "Pending Approval",
            InvoiceStatus::Sent => "Sent",
            InvoiceStatus::PartiallyPaid => "Partially Paid",
            InvoiceStatus::Paid => "Paid",
            InvoiceStatus::Overdue => "Overdue",
            InvoiceStatus::Cancelled => "Cancelled",
            InvoiceStatus::WrittenOff => "Written Off",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InvoiceLine {
    pub description: String,
    pub qty: i64,
    pub unit_price: Minor,
    pub account: Id,
    pub taxable: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Invoice {
    pub id: Id,
    pub number: String,
    pub customer: Id,
    pub issue_date: Date,
    pub due_date: Date,
    pub lines: Vec<InvoiceLine>,
    pub discount: Minor,
    pub tax_rate: Option<Id>,
    pub tax: Minor,
    pub memo: String,
    pub status: InvoiceStatus,
    pub je: Option<Id>,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub attachments: Vec<Id>,
    pub written_off: Minor,
}

impl Invoice {
    pub fn subtotal(&self) -> Minor {
        self.lines.iter().map(|l| l.qty * l.unit_price).sum()
    }
    pub fn total(&self) -> Minor {
        self.subtotal() - self.discount + self.tax
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustomerPayment {
    pub id: Id,
    pub customer: Id,
    pub date: Date,
    pub amount: Minor,
    pub deposit_account: Id,
    pub reference: String,
    pub allocations: Vec<(Id, Minor)>,
    pub je: Id,
    pub deposited_je: Option<Id>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreditNote {
    pub id: Id,
    pub number: String,
    pub customer: Id,
    pub invoice: Option<Id>,
    pub date: Date,
    pub amount: Minor,
    pub reason: String,
    pub je: Id,
}

// ───────────────────────────── Payables ─────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Vendor {
    pub id: Id,
    pub name: String,
    pub email: String,
    pub tax_id_masked: String,
    pub is_1099: bool,
    pub terms_days: i64,
    pub default_account: Id,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BillStatus {
    Draft,
    PendingApproval,
    Approved,
    PartiallyPaid,
    Paid,
    Overdue,
    Cancelled,
}

impl BillStatus {
    pub fn name(self) -> &'static str {
        match self {
            BillStatus::Draft => "Draft",
            BillStatus::PendingApproval => "Pending Approval",
            BillStatus::Approved => "Approved",
            BillStatus::PartiallyPaid => "Partially Paid",
            BillStatus::Paid => "Paid",
            BillStatus::Overdue => "Overdue",
            BillStatus::Cancelled => "Cancelled",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BillLine {
    pub description: String,
    pub account: Id,
    pub amount: Minor,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bill {
    pub id: Id,
    pub number: String,
    pub vendor_ref: String,
    pub vendor: Id,
    pub bill_date: Date,
    pub due_date: Date,
    pub lines: Vec<BillLine>,
    pub status: BillStatus,
    pub je: Option<Id>,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub scheduled_payment: Option<Date>,
    pub attachments: Vec<Id>,
    pub recurring_monthly: bool,
}

impl Bill {
    pub fn total(&self) -> Minor {
        self.lines.iter().map(|l| l.amount).sum()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VendorPayment {
    pub id: Id,
    pub vendor: Id,
    pub bill: Id,
    pub date: Date,
    pub amount: Minor,
    pub from_account: Id,
    pub je: Id,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VendorCredit {
    pub id: Id,
    pub vendor: Id,
    pub bill: Option<Id>,
    pub date: Date,
    pub amount: Minor,
    pub account: Id,
    pub reason: String,
    pub je: Id,
}

// ───────────────────────────── Expenses ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExpenseStatus {
    Draft,
    PendingApproval,
    Approved,
    Rejected,
    Reimbursed,
}

impl ExpenseStatus {
    pub fn name(self) -> &'static str {
        match self {
            ExpenseStatus::Draft => "Draft",
            ExpenseStatus::PendingApproval => "Pending Approval",
            ExpenseStatus::Approved => "Approved (posted)",
            ExpenseStatus::Rejected => "Rejected",
            ExpenseStatus::Reimbursed => "Reimbursed",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Expense {
    pub id: Id,
    pub date: Date,
    pub vendor_name: String,
    pub category: Id,
    pub amount: Minor,
    pub tax: Minor,
    /// GL account the money left from (card, bank) or None for employee-paid (reimbursable).
    pub paid_from: Option<Id>,
    pub employee: Option<String>,
    pub department: String,
    pub project: String,
    pub description: String,
    pub receipt: Option<Id>,
    pub status: ExpenseStatus,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub rejection_reason: String,
    pub je: Option<Id>,
    pub reimbursement_je: Option<Id>,
    pub duplicate_of: Option<Id>,
    pub mileage_miles: Option<i64>,
}

// ───────────────────────────── Banking ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FinKind {
    Checking,
    Savings,
    CreditCard,
    Processor,
    Cash,
    Other,
}

impl FinKind {
    pub fn name(self) -> &'static str {
        match self {
            FinKind::Checking => "Checking",
            FinKind::Savings => "Savings",
            FinKind::CreditCard => "Business credit card",
            FinKind::Processor => "Payment processor",
            FinKind::Cash => "Cash",
            FinKind::Other => "Other",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FinancialAccount {
    pub id: Id,
    pub institution: String,
    pub display_name: String,
    pub kind: FinKind,
    pub currency: String,
    pub masked_number: String,
    pub gl_account: Id,
    pub last_reconciled: Option<Date>,
    pub last_reconciled_balance: Minor,
    pub feed_connected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BankTxnStatus {
    Unreviewed,
    Matched(Id),
    Categorized(Id),
    Transfer(Id),
    Excluded(String),
}

impl BankTxnStatus {
    pub fn name(&self) -> String {
        match self {
            BankTxnStatus::Unreviewed => "Unreviewed".into(),
            BankTxnStatus::Matched(_) => "Matched".into(),
            BankTxnStatus::Categorized(_) => "Categorized".into(),
            BankTxnStatus::Transfer(_) => "Transfer".into(),
            BankTxnStatus::Excluded(r) => format!("Excluded ({r})"),
        }
    }
    pub fn je(&self) -> Option<Id> {
        match self {
            BankTxnStatus::Matched(j) | BankTxnStatus::Categorized(j) | BankTxnStatus::Transfer(j) => Some(*j),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BankTransaction {
    pub id: Id,
    pub fin_account: Id,
    pub date: Date,
    pub description: String,
    /// Positive = money in, negative = money out.
    pub amount: Minor,
    pub fitid: String,
    pub fingerprint: u64,
    pub batch: Id,
    pub status: BankTxnStatus,
    pub possible_duplicate: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImportBatch {
    pub id: Id,
    pub fin_account: Id,
    pub format: String,
    pub file_name: String,
    pub ts: i64,
    pub user: String,
    pub imported: usize,
    pub skipped_duplicates: usize,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reconciliation {
    pub id: Id,
    pub fin_account: Id,
    pub statement_date: Date,
    pub statement_balance: Minor,
    pub opening_balance: Minor,
    pub cleared: Vec<(Id, usize)>,
    pub cleared_deposits: Minor,
    pub cleared_payments: Minor,
    pub adjustment_je: Option<Id>,
    pub adjustment_reason: String,
    pub completed_by: String,
    pub completed_at: i64,
}

// ───────────────────────────── Revenue & integrations ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Plan {
    Monthly,
    Annual,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventKind {
    SubscriptionPaymentSucceeded { plan: Plan, amount: Minor, service_start: Date, customer_ref: String },
    SubscriptionRenewed { plan: Plan, amount: Minor, service_start: Date, customer_ref: String },
    SubscriptionCancelled { customer_ref: String },
    SubscriptionRefunded { amount: Minor, customer_ref: String },
    ShopOrderCompleted { gross: Minor, discount: Minor, tax: Minor, shipping: Minor, order_ref: String },
    ShopOrderRefunded { amount: Minor, order_ref: String },
    ChargebackCreated { amount: Minor, fee: Minor, reference: String },
    PaymentFeeRecorded { amount: Minor, reference: String },
    PayoutCompleted { amount: Minor, payout_ref: String },
}

impl EventKind {
    pub fn type_name(&self) -> &'static str {
        match self {
            EventKind::SubscriptionPaymentSucceeded { .. } => "subscription.payment_succeeded",
            EventKind::SubscriptionRenewed { .. } => "subscription.renewed",
            EventKind::SubscriptionCancelled { .. } => "subscription.cancelled",
            EventKind::SubscriptionRefunded { .. } => "subscription.refunded",
            EventKind::ShopOrderCompleted { .. } => "shop.order.completed",
            EventKind::ShopOrderRefunded { .. } => "shop.order.refunded",
            EventKind::ChargebackCreated { .. } => "payment.chargeback_created",
            EventKind::PaymentFeeRecorded { .. } => "payment.fee_recorded",
            EventKind::PayoutCompleted { .. } => "payment.payout_completed",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceEvent {
    pub id: String,
    pub connector: String,
    pub date: Date,
    pub kind: EventKind,
    pub signature: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventStatus {
    Processed,
    Failed,
    DeadLetter,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EventRecord {
    pub event: SourceEvent,
    pub status: EventStatus,
    pub attempts: u32,
    pub received_at: i64,
    pub processed_at: Option<i64>,
    pub journal_entries: Vec<Id>,
    pub error: String,
    pub duplicate_deliveries: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeferredSchedule {
    pub id: Id,
    pub source_event: String,
    pub customer_ref: String,
    pub total: Minor,
    pub start: Date,
    /// (month end date, amount, posted entry)
    pub lines: Vec<(Date, Minor, Option<Id>)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Connector {
    pub name: String,
    pub kind: String,
    pub status: String,
    pub secret_fingerprint: String,
}

// ───────────────────────────── Assets ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DepMethod {
    StraightLine,
    /// Declining balance with the given multiple of the straight-line rate, in percent (200 = double).
    DecliningBalance(u32),
    /// Units of production: (total expected units, expected units per month)
    UnitsOfProduction(i64, i64),
}

impl DepMethod {
    pub fn name(&self) -> String {
        match self {
            DepMethod::StraightLine => "Straight-line".into(),
            DepMethod::DecliningBalance(p) => format!("Declining balance ({}%)", p),
            DepMethod::UnitsOfProduction(t, _) => format!("Units of production ({t} units)"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaxDepMethod {
    SameAsBook,
    Macrs5YearHalfYear,
    Macrs7YearHalfYear,
    Section179,
}

impl TaxDepMethod {
    pub fn name(self) -> &'static str {
        match self {
            TaxDepMethod::SameAsBook => "Same as book (explicitly chosen)",
            TaxDepMethod::Macrs5YearHalfYear => "MACRS 5-year, half-year",
            TaxDepMethod::Macrs7YearHalfYear => "MACRS 7-year, half-year",
            TaxDepMethod::Section179 => "Section 179 expensing",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FixedAsset {
    pub id: Id,
    pub tag: String,
    pub name: String,
    pub category: String,
    pub acquired: Date,
    pub cost: Minor,
    pub salvage: Minor,
    pub life_months: u32,
    pub method: DepMethod,
    pub tax_method: TaxDepMethod,
    pub asset_account: Id,
    pub accum_account: Id,
    pub expense_account: Id,
    pub intangible: bool,
    /// (month end, amount, entry)
    pub posted: Vec<(Date, Minor, Id)>,
    pub disposed: Option<(Date, Minor, Id)>,
}

// ───────────────────────────── Tax ─────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaxJurisdiction {
    pub id: Id,
    pub name: String,
    pub level: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaxRate {
    pub id: Id,
    pub jurisdiction: Id,
    pub name: String,
    pub rate_ppm: i64,
    pub effective_from: Date,
    pub effective_to: Option<Date>,
    pub version: u32,
    pub note: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaxDirection {
    CollectedFromCustomer,
    PaidToVendor,
    RemittedToAuthority,
    Exempt,
    NonTaxable,
}

impl TaxDirection {
    pub fn name(self) -> &'static str {
        match self {
            TaxDirection::CollectedFromCustomer => "Collected from customer",
            TaxDirection::PaidToVendor => "Paid to vendor",
            TaxDirection::RemittedToAuthority => "Remitted to authority",
            TaxDirection::Exempt => "Exempt sale",
            TaxDirection::NonTaxable => "Non-taxable",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaxTransaction {
    pub id: Id,
    pub date: Date,
    pub direction: TaxDirection,
    pub jurisdiction: Option<Id>,
    pub rate: Option<Id>,
    pub taxable_amount: Minor,
    pub tax: Minor,
    pub source: String,
    pub je: Option<Id>,
}

// ───────────────────────────── Planning ─────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BudgetLine {
    pub account: Id,
    pub months: [Minor; 12],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Budget {
    pub id: Id,
    pub name: String,
    pub fiscal_year: i32,
    pub department: String,
    pub created_from: String,
    pub created_by: String,
    pub lines: Vec<BudgetLine>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scenario {
    pub id: Id,
    pub name: String,
    /// Monthly growth in ppm of percent (e.g. 50_000 = 5%/month).
    pub revenue_growth_ppm: i64,
    pub expense_growth_ppm: i64,
    pub one_time_cash: Minor,
    pub notes: String,
}

// ───────────────────────────── Documents & controls ─────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FinancialDocument {
    pub id: Id,
    pub file_name: String,
    pub file_type: String,
    pub uploaded: i64,
    pub uploaded_by: String,
    pub vendor: Option<Id>,
    pub customer: Option<Id>,
    pub transaction: Option<Id>,
    pub category: String,
    pub notes: String,
    pub retention: String,
    pub stored_as: String,
    pub size: u64,
    pub fingerprint: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Notification {
    pub id: Id,
    pub ts: i64,
    pub to_role: Option<Role>,
    pub text: String,
    pub read: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReviewRequest {
    pub id: Id,
    pub ts: i64,
    pub by: String,
    pub subject: String,
    pub detail: String,
    pub related_txn: Option<Id>,
    pub status: String,
    pub response: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CompanyProfile {
    pub legal_name: String,
    pub entity_type: String,
    pub ein_masked: String,
    pub state_of_incorporation: String,
    pub address: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Basis {
    Accrual,
    Cash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BurnMethod {
    Last3MonthsAverage,
    Last6MonthsAverage,
    LastMonth,
}

impl BurnMethod {
    pub fn name(self) -> &'static str {
        match self {
            BurnMethod::Last3MonthsAverage => "Average net burn, last 3 full months",
            BurnMethod::Last6MonthsAverage => "Average net burn, last 6 full months",
            BurnMethod::LastMonth => "Net burn, last full month",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    pub base_currency: String,
    pub fiscal_year_start_month: u32,
    pub accounting_method: Basis,
    pub je_approval_threshold: Minor,
    pub require_docs_for_manual_je: bool,
    pub expense_approval_threshold: Minor,
    pub invoice_approval_threshold: Minor,
    pub separation_of_duties: bool,
    pub default_invoice_terms: i64,
    pub invoice_prefix: String,
    pub bill_prefix: String,
    pub je_prefix: String,
    pub credit_note_prefix: String,
    pub form_1099_threshold: Minor,
    pub burn_method: BurnMethod,
    pub shop_principal: bool,
    pub notify_pending_approvals: bool,
    pub notify_overdue: bool,
    pub audit_retention_years: u32,
    pub document_retention_years: u32,
    pub mileage_rate_ppm_cents: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Counters {
    pub je: u32,
    pub invoice: u32,
    pub bill: u32,
    pub credit_note: u32,
}
