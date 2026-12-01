//! accounting_core: the engine modules. UI code never lives here.
//!
//! Module map (mirrors the blueprint's backend modules):
//! * `books`      — accounting_core, accounting_ledger, accounting_periods, accounting_audit
//! * `operations` — accounting_receivables, accounting_payables, accounting_expenses
//! * `banking`    — accounting_banking
//! * `revenue`    — accounting_revenue, accounting_integrations
//! * `planning`   — accounting_assets, accounting_tax, budgets/forecasts, documents
//! * `reports`    — accounting_reporting
//! * `export`, `storage`, `seed`, `closing`

pub mod banking;
pub mod books;
pub mod closing;
pub mod date;
pub mod export;
pub mod model;
pub mod money;
pub mod operations;
pub mod planning;
pub mod reports;
pub mod revenue;
pub mod seed;
pub mod storage;
pub mod sync;

#[cfg(test)]
mod tests;

pub use books::{AcctError, Books};
pub use date::Date;
pub use model::*;
pub use money::*;
