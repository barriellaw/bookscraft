//! The Accounting & Finance navigation (blueprint §2). Every item is listed; items that
//! belong to later phases open a page saying so.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Rep {
    Pnl,
    BalanceSheet,
    CashFlow,
    TrialBalance,
    GeneralLedger,
    AccountTxns,
    JournalRegister,
    ArAging,
    ApAging,
    Revenue,
    Expense,
    Processor,
    FixedAssets,
    Depreciation,
    TaxLiability,
    BudgetVsActual,
    MonthlySummary,
    AnnualSummary,
    Equity,
    Ratios,
    Form1099,
    CustomerStatement,
    VendorStatement,
}

impl Rep {
    pub fn title(self) -> &'static str {
        match self {
            Rep::Pnl => "Profit & Loss",
            Rep::BalanceSheet => "Balance Sheet",
            Rep::CashFlow => "Cash Flow Statement",
            Rep::TrialBalance => "Trial Balance",
            Rep::GeneralLedger => "General Ledger",
            Rep::AccountTxns => "Account Transactions",
            Rep::JournalRegister => "Journal Entry Register",
            Rep::ArAging => "Accounts Receivable Aging",
            Rep::ApAging => "Accounts Payable Aging",
            Rep::Revenue => "Revenue by Source",
            Rep::Expense => "Expenses by Category",
            Rep::Processor => "Payment Processor Reconciliation",
            Rep::FixedAssets => "Fixed Asset Register",
            Rep::Depreciation => "Depreciation Schedule",
            Rep::TaxLiability => "Tax Liability Report",
            Rep::BudgetVsActual => "Budget vs. Actual",
            Rep::MonthlySummary => "Monthly Financial Summary",
            Rep::AnnualSummary => "Annual Financial Summary",
            Rep::Equity => "Retained Earnings & Equity",
            Rep::Ratios => "Financial Ratios",
            Rep::Form1099 => "1099 Vendor Tracking",
            Rep::CustomerStatement => "Customer Statement",
            Rep::VendorStatement => "Vendor Statement",
        }
    }
    pub const ALL: [Rep; 23] = [
        Rep::Pnl, Rep::BalanceSheet, Rep::CashFlow, Rep::TrialBalance, Rep::GeneralLedger, Rep::AccountTxns, Rep::JournalRegister,
        Rep::ArAging, Rep::ApAging, Rep::Revenue, Rep::Expense, Rep::Processor, Rep::FixedAssets, Rep::Depreciation,
        Rep::TaxLiability, Rep::BudgetVsActual, Rep::MonthlySummary, Rep::AnnualSummary, Rep::Equity, Rep::Ratios,
        Rep::Form1099, Rep::CustomerStatement, Rep::VendorStatement,
    ];
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum JeF { All, Drafts, Pending, Posted, Reversed }
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum InvF { All, Draft, Outstanding, Overdue }
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum BillF { All, Outstanding, Overdue, Recurring }
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum ExpF { All, Claims, Travel }
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum FinF { Bank, Card, Cash }
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum EvF { All, Subscription, Shop, Refunds, Chargebacks }
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum AssetF { Register, Intangible, Disposal }
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum DocF { All, Receipts, VendorInvoices, CustomerInvoices, BankStatements, Tax, Contracts, Attachments, Archive }
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum SetF { Company, Fiscal, Numbering, Workflows, Integrations, Permissions, Notifications, Data, Review }

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Planned {
    RecurringInvoices,
    PurchaseRequests,
    PurchaseOrders,
    GoodsReceived,
    VendorContracts,
    ProcurementApprovals,
    PayrollTax,
}

impl Planned {
    pub fn info(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Planned::RecurringInvoices => ("Recurring Invoices", "Phase 2 follow-up", "Invoice templates that create draft invoices on a schedule. Today: recurring journal entries and recurring bills are supported; customer subscriptions are handled by the subscription integration."),
            Planned::PurchaseRequests => ("Purchase Requests", "Phase 5 — Purchasing & Procurement", "Employees request purchases; approvers convert them to purchase orders. Today: use bills with approval workflows."),
            Planned::PurchaseOrders => ("Purchase Orders", "Phase 5 — Purchasing & Procurement", "POs with three-way matching (PO ↔ receipt ↔ bill). POs are commitments and will never post to the ledger until billed."),
            Planned::GoodsReceived => ("Goods and Services Received", "Phase 5 — Purchasing & Procurement", "Receiving records that unlock bill matching against purchase orders."),
            Planned::VendorContracts => ("Vendor Contracts", "Phase 5 — Purchasing & Procurement", "Contract terms, renewal dates and commitments per vendor. Today: store contracts under Documents → Contracts."),
            Planned::ProcurementApprovals => ("Procurement Approvals", "Phase 5 — Purchasing & Procurement", "Multi-level approval chains for purchase requests. Bill and expense approvals already work under Approvals."),
            Planned::PayrollTax => ("Payroll Tax Records", "Future payroll integration", "Payroll tax liabilities and filings from a payroll provider. Today payroll posts as a monthly summary entry."),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Page {
    Dashboard,
    Health,
    CashPosition,
    Alerts,
    Activity,
    Recent,
    Report(Rep),
    AccountKey(&'static str),
    Journal(JeF),
    Accounts,
    Periods,
    Opening,
    Recurring,
    YearEnd,
    FinAccounts(FinF),
    BankTxns,
    BankFeeds,
    Reconcile,
    Transfers,
    Deposits,
    Events(EvF),
    Deferred,
    Invoices(InvF),
    Customers,
    CustPayments,
    CreditNotes,
    Collections,
    Vendors,
    Bills(BillF),
    VendorPayments,
    VendorCredits,
    Schedule,
    Expenses(ExpF),
    Categories,
    Approvals,
    Assets(AssetF),
    Liabilities,
    TaxOverview,
    TaxRates,
    TaxPayments,
    TaxExport,
    Budgets,
    Forecasts,
    CustomReports,
    Documents(DocF),
    Settings(SetF),
    Audit,
    Planned(Planned),
}

pub struct Section {
    pub title: &'static str,
    pub items: &'static [(&'static str, Page)],
}

pub const NAV: &[Section] = &[
    Section { title: "Overview", items: &[
        ("Financial Dashboard", Page::Dashboard),
        ("Financial Health", Page::Health),
        ("Cash Position", Page::CashPosition),
        ("Revenue Overview", Page::Report(Rep::Revenue)),
        ("Expense Overview", Page::Report(Rep::Expense)),
        ("Profitability", Page::Report(Rep::Pnl)),
        ("Outstanding Receivables", Page::Invoices(InvF::Outstanding)),
        ("Outstanding Payables", Page::Bills(BillF::Outstanding)),
        ("Upcoming Payments", Page::Schedule),
        ("Recent Transactions", Page::Recent),
        ("Financial Alerts", Page::Alerts),
        ("Accounting Activity", Page::Activity),
    ]},
    Section { title: "General Accounting", items: &[
        ("General Ledger", Page::Report(Rep::GeneralLedger)),
        ("Journal Entries", Page::Journal(JeF::All)),
        ("Chart of Accounts", Page::Accounts),
        ("Trial Balance", Page::Report(Rep::TrialBalance)),
        ("Accounting Periods", Page::Periods),
        ("Opening Balances", Page::Opening),
        ("Recurring Journal Entries", Page::Recurring),
        ("Account Reconciliation", Page::Reconcile),
        ("Suspense Accounts", Page::AccountKey("suspense")),
        ("Closing Entries", Page::YearEnd),
        ("Year-End Closing", Page::YearEnd),
    ]},
    Section { title: "Banking & Cash", items: &[
        ("Bank Accounts", Page::FinAccounts(FinF::Bank)),
        ("Credit Card Accounts", Page::FinAccounts(FinF::Card)),
        ("Cash Accounts", Page::FinAccounts(FinF::Cash)),
        ("Bank Transactions", Page::BankTxns),
        ("Bank Feeds & Imports", Page::BankFeeds),
        ("Bank Reconciliation", Page::Reconcile),
        ("Transfers", Page::Transfers),
        ("Deposit Management", Page::Deposits),
        ("Undeposited Funds", Page::Deposits),
        ("Cash Flow", Page::Report(Rep::CashFlow)),
        ("Bank Statements", Page::Documents(DocF::BankStatements)),
    ]},
    Section { title: "Income & Revenue", items: &[
        ("Revenue Overview", Page::Report(Rep::Revenue)),
        ("Sales Transactions", Page::Events(EvF::All)),
        ("Subscription Revenue", Page::Events(EvF::Subscription)),
        ("Product Sales", Page::Events(EvF::Shop)),
        ("Refunds", Page::Events(EvF::Refunds)),
        ("Discounts", Page::AccountKey("discounts")),
        ("Chargebacks", Page::Events(EvF::Chargebacks)),
        ("Deferred Revenue", Page::Deferred),
        ("Revenue Recognition", Page::Deferred),
        ("Other Income", Page::AccountKey("interest_income")),
        ("Credit Notes", Page::CreditNotes),
    ]},
    Section { title: "Expenses", items: &[
        ("Expense Overview", Page::Report(Rep::Expense)),
        ("All Expenses", Page::Expenses(ExpF::All)),
        ("Expense Categories", Page::Categories),
        ("Expense Claims", Page::Expenses(ExpF::Claims)),
        ("Employee Reimbursements", Page::Expenses(ExpF::Claims)),
        ("Recurring Expenses", Page::Bills(BillF::Recurring)),
        ("Receipts", Page::Documents(DocF::Receipts)),
        ("Mileage and Travel", Page::Expenses(ExpF::Travel)),
        ("Prepaid Expenses", Page::AccountKey("prepaid")),
        ("Expense Approvals", Page::Approvals),
    ]},
    Section { title: "Accounts Receivable", items: &[
        ("Customer Accounts", Page::Customers),
        ("Invoices", Page::Invoices(InvF::All)),
        ("Recurring Invoices", Page::Planned(Planned::RecurringInvoices)),
        ("Draft Invoices", Page::Invoices(InvF::Draft)),
        ("Outstanding Invoices", Page::Invoices(InvF::Outstanding)),
        ("Overdue Invoices", Page::Invoices(InvF::Overdue)),
        ("Customer Payments", Page::CustPayments),
        ("Payment Allocations", Page::CustPayments),
        ("Credit Notes", Page::CreditNotes),
        ("Customer Statements", Page::Report(Rep::CustomerStatement)),
        ("Collections", Page::Collections),
    ]},
    Section { title: "Accounts Payable", items: &[
        ("Vendors", Page::Vendors),
        ("Bills", Page::Bills(BillF::All)),
        ("Recurring Bills", Page::Bills(BillF::Recurring)),
        ("Outstanding Bills", Page::Bills(BillF::Outstanding)),
        ("Overdue Bills", Page::Bills(BillF::Overdue)),
        ("Payment Scheduling", Page::Schedule),
        ("Vendor Payments", Page::VendorPayments),
        ("Vendor Credits", Page::VendorCredits),
        ("Purchase Orders", Page::Planned(Planned::PurchaseOrders)),
        ("Vendor Statements", Page::Report(Rep::VendorStatement)),
        ("Payment Approvals", Page::Approvals),
    ]},
    Section { title: "Purchasing & Procurement", items: &[
        ("Purchase Requests", Page::Planned(Planned::PurchaseRequests)),
        ("Purchase Orders", Page::Planned(Planned::PurchaseOrders)),
        ("Goods and Services Received", Page::Planned(Planned::GoodsReceived)),
        ("Vendor Contracts", Page::Planned(Planned::VendorContracts)),
        ("Procurement Approvals", Page::Planned(Planned::ProcurementApprovals)),
        ("Purchase History", Page::VendorPayments),
    ]},
    Section { title: "Assets & Liabilities", items: &[
        ("Fixed Assets", Page::Assets(AssetF::Register)),
        ("Asset Register", Page::Report(Rep::FixedAssets)),
        ("Depreciation Schedules", Page::Report(Rep::Depreciation)),
        ("Accumulated Depreciation", Page::AccountKey("accum_dep")),
        ("Intangible Assets", Page::Assets(AssetF::Intangible)),
        ("Loans and Liabilities", Page::Liabilities),
        ("Prepaid Assets", Page::AccountKey("prepaid")),
        ("Accrued Liabilities", Page::AccountKey("accrued")),
        ("Asset Disposal", Page::Assets(AssetF::Disposal)),
    ]},
    Section { title: "Tax Center", items: &[
        ("Tax Overview", Page::TaxOverview),
        ("Sales Tax", Page::Report(Rep::TaxLiability)),
        ("State Tax Records", Page::TaxRates),
        ("Federal Tax Records", Page::Documents(DocF::Tax)),
        ("Payroll Tax Records", Page::Planned(Planned::PayrollTax)),
        ("Tax Categories & Rates", Page::TaxRates),
        ("Tax Liabilities", Page::Report(Rep::TaxLiability)),
        ("Tax Payments", Page::TaxPayments),
        ("Tax Reports", Page::Report(Rep::TaxLiability)),
        ("Tax Documents", Page::Documents(DocF::Tax)),
        ("1099 Vendor Tracking", Page::Report(Rep::Form1099)),
        ("Tax Preparation Exports", Page::TaxExport),
    ]},
    Section { title: "Budgeting & Forecasting", items: &[
        ("Annual Budgets", Page::Budgets),
        ("Monthly Budgets", Page::Budgets),
        ("Department Budgets", Page::Budgets),
        ("Expense Budgets", Page::Budgets),
        ("Revenue Forecasts", Page::Forecasts),
        ("Cash Flow Forecasts", Page::Forecasts),
        ("Budget vs. Actual", Page::Report(Rep::BudgetVsActual)),
        ("Financial Scenarios", Page::Forecasts),
        ("Forecast Assumptions", Page::Forecasts),
    ]},
    Section { title: "Financial Reports", items: &[
        ("Profit & Loss", Page::Report(Rep::Pnl)),
        ("Balance Sheet", Page::Report(Rep::BalanceSheet)),
        ("Cash Flow Statement", Page::Report(Rep::CashFlow)),
        ("Trial Balance", Page::Report(Rep::TrialBalance)),
        ("General Ledger", Page::Report(Rep::GeneralLedger)),
        ("Account Transactions", Page::Report(Rep::AccountTxns)),
        ("Journal Entry Register", Page::Report(Rep::JournalRegister)),
        ("AR Aging", Page::Report(Rep::ArAging)),
        ("AP Aging", Page::Report(Rep::ApAging)),
        ("Revenue Report", Page::Report(Rep::Revenue)),
        ("Expense Report", Page::Report(Rep::Expense)),
        ("Processor Reconciliation", Page::Report(Rep::Processor)),
        ("Tax Reports", Page::Report(Rep::TaxLiability)),
        ("Fixed Asset Report", Page::Report(Rep::FixedAssets)),
        ("Budget vs. Actual", Page::Report(Rep::BudgetVsActual)),
        ("Monthly Summary", Page::Report(Rep::MonthlySummary)),
        ("Annual Summary", Page::Report(Rep::AnnualSummary)),
        ("Retained Earnings", Page::Report(Rep::Equity)),
        ("Equity Report", Page::Report(Rep::Equity)),
        ("Financial Ratios", Page::Report(Rep::Ratios)),
        ("Custom & Saved Reports", Page::CustomReports),
    ]},
    Section { title: "Documents & Records", items: &[
        ("Financial Documents", Page::Documents(DocF::All)),
        ("Receipts", Page::Documents(DocF::Receipts)),
        ("Vendor Invoices", Page::Documents(DocF::VendorInvoices)),
        ("Customer Invoices", Page::Documents(DocF::CustomerInvoices)),
        ("Bank Statements", Page::Documents(DocF::BankStatements)),
        ("Tax Documents", Page::Documents(DocF::Tax)),
        ("Contracts", Page::Documents(DocF::Contracts)),
        ("Financial Attachments", Page::Documents(DocF::Attachments)),
        ("Document Archive", Page::Documents(DocF::Archive)),
    ]},
    Section { title: "Accounting Settings", items: &[
        ("Company Accounting Profile", Page::Settings(SetF::Company)),
        ("Fiscal Year", Page::Settings(SetF::Fiscal)),
        ("Accounting Method", Page::Settings(SetF::Fiscal)),
        ("Base Currency", Page::Settings(SetF::Fiscal)),
        ("Chart of Accounts Settings", Page::Accounts),
        ("Tax Settings", Page::TaxRates),
        ("Invoice Settings", Page::Settings(SetF::Numbering)),
        ("Payment Settings", Page::Settings(SetF::Integrations)),
        ("Bank Integration Settings", Page::Settings(SetF::Integrations)),
        ("Numbering Sequences", Page::Settings(SetF::Numbering)),
        ("Approval Workflows", Page::Settings(SetF::Workflows)),
        ("Accounting Permissions", Page::Settings(SetF::Permissions)),
        ("Financial Notifications", Page::Settings(SetF::Notifications)),
        ("Audit Log", Page::Audit),
        ("CPA Review", Page::Settings(SetF::Review)),
        ("Backups & Data", Page::Settings(SetF::Data)),
    ]},
];

pub fn page_title(p: Page) -> String {
    for s in NAV {
        for (label, page) in s.items {
            if *page == p {
                return label.to_string();
            }
        }
    }
    match p {
        Page::Report(r) => r.title().into(),
        Page::Planned(pl) => pl.info().0.into(),
        _ => "Accounting".into(),
    }
}

pub fn section_of(p: Page) -> Option<usize> {
    NAV.iter().position(|s| s.items.iter().any(|(_, x)| *x == p))
}
