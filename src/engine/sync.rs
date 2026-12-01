//! Rules the web server applies before it accepts a new copy of the books from a browser.
//!
//! The browser runs the same engine as the desktop app, so every change is already
//! validated, permission-checked and audited there. The server re-checks what it can
//! verify independently, so a tampered or buggy client can't quietly rewrite history:
//!
//! * the books parse and pass the integrity checks (no new problems introduced);
//! * the audit log is append-only (the old log is an exact prefix) and its hash chain is intact;
//! * posted journal entries are unchanged apart from being marked reversed;
//! * when people sign in, every new audit event belongs to the signed-in person, every part
//!   of the books that changed must be one their role may change (the same permissions the
//!   engine checks for each action), newly posted entries need the posting permission for
//!   their source, and only someone allowed to manage permissions may change users and roles.

use super::books::Books;
use super::model::*;

fn same<T: serde::Serialize>(a: &T, b: &T) -> bool {
    serde_json::to_string(a).ok() == serde_json::to_string(b).ok()
}

impl Books {
    /// Check that `new` is an acceptable successor of `self`, saved by `user`
    /// (`None` when the server runs without sign-in).
    pub fn validate_update(&self, new: &Books, user: Option<&str>) -> Result<(), String> {
        // Integrity: allow pre-existing problems, refuse new ones.
        let before = self.integrity_report();
        let after = new.integrity_report();
        if let Some(p) = after.iter().find(|p| !before.contains(p)) {
            return Err(format!("The books failed an integrity check: {p}"));
        }
        if new.verify_audit_chain().is_err() {
            return Err("The audit trail's hash chain is broken.".into());
        }
        // Append-only audit trail.
        if new.audit.len() < self.audit.len() {
            return Err("Audit records can't be removed.".into());
        }
        for (a, b) in self.audit.iter().zip(&new.audit) {
            if a.seq != b.seq || a.hash != b.hash {
                return Err(format!("Audit record {} was changed; the audit trail is append-only.", a.seq));
            }
        }
        // Posted entries are immutable (only the reversal link and status may change).
        for old in self.entries.iter().filter(|e| e.status.in_ledger()) {
            let Some(cur) = new.entries.iter().find(|e| e.id == old.id) else {
                return Err(format!("Posted entry {} was removed.", old.number));
            };
            let unchanged = cur.txn_date == old.txn_date
                && cur.posting_date == old.posting_date
                && cur.period == old.period
                && same(&cur.lines, &old.lines)
                && same(&cur.source, &old.source)
                && cur.created_by == old.created_by;
            let status_ok = cur.status == old.status || (old.status == JeStatus::Posted && cur.status == JeStatus::Reversed);
            if !unchanged || !status_ok {
                return Err(format!("Posted entry {} can't be edited; corrections are made by reversal.", old.number));
            }
        }
        if new.entries.len() < self.entries.len() {
            return Err("Journal entries can't be deleted.".into());
        }
        let Some(user) = user else { return Ok(()) };
        // Signed-in mode: the person must exist and may only act as themselves.
        if user == "system" || self.user(user).is_none() {
            return Err(format!("'{user}' is not a user in these books."));
        }
        if let Some(e) = new.audit[self.audit.len()..].iter().find(|e| e.user != user) {
            return Err(format!("Audit record {} claims to be by '{}', but you are signed in as '{user}'.", e.seq, e.user));
        }
        if !same(&self.users, &new.users) && !self.can(user, perm::PERMISSIONS_MANAGE) {
            // Delegation changes to one's own record are allowed.
            let others_changed = self.users.iter().zip(&new.users).any(|(a, b)| a.id != user && !same(a, b)) || self.users.len() != new.users.len();
            let own_role_changed = self.users.iter().zip(&new.users).any(|(a, b)| a.id == user && a.role != b.role);
            if others_changed || own_role_changed {
                return Err("Only someone who manages permissions can change users or roles.".into());
            }
        }
        self.check_permissions(new, user)
    }

    /// Role checks for a change made by `user`: every changed collection needs one of the
    /// permissions the engine requires for the actions that touch it, and every entry that
    /// newly reaches the ledger needs the posting permission for its source.
    pub fn check_permissions(&self, new: &Books, user: &str) -> Result<(), String> {
        use perm::*;
        let can_any = |ps: &[&str]| ps.iter().any(|p| self.can(user, p));
        macro_rules! guard {
            ($field:ident, $what:expr, [$($p:expr),+ $(,)?]) => {
                if !same(&self.$field, &new.$field) && !can_any(&[$($p),+]) {
                    return Err(format!("Your role can't change {}.", $what));
                }
            };
        }
        guard!(company, "the company profile", [SETTINGS_MANAGE]);
        guard!(settings, "accounting settings", [SETTINGS_MANAGE]);
        guard!(accounts, "the chart of accounts", [ACCOUNTS_MANAGE, BANKING_MANAGE]);
        guard!(periods, "accounting periods", [PERIODS_CLOSE, PERIODS_REOPEN]);
        guard!(period_history, "accounting periods", [PERIODS_CLOSE, PERIODS_REOPEN]);
        guard!(entries, "journal entries", [
            JOURNAL_CREATE, JOURNAL_APPROVE, JOURNAL_POST, JOURNAL_REVERSE, INVOICES_MANAGE, BILLS_MANAGE,
            BILLS_APPROVE, EXPENSES_CREATE, EXPENSES_APPROVE, BANKING_MANAGE, BANKING_RECONCILE, ASSETS_MANAGE,
            TAX_MANAGE, EVENTS_PROCESS, PERIODS_CLOSE, DOCUMENTS_MANAGE,
        ]);
        guard!(recurring, "recurring entries", [JOURNAL_CREATE, BILLS_MANAGE]);
        guard!(customers, "customers", [INVOICES_MANAGE, EVENTS_PROCESS]);
        guard!(invoices, "invoices", [INVOICES_MANAGE, JOURNAL_APPROVE, EVENTS_PROCESS, DOCUMENTS_MANAGE]);
        guard!(customer_payments, "customer payments", [INVOICES_MANAGE, BANKING_MANAGE]);
        guard!(credit_notes, "credit notes", [INVOICES_MANAGE]);
        guard!(vendors, "vendors", [BILLS_MANAGE, BILLS_APPROVE, EXPENSES_CREATE]);
        guard!(bills, "bills", [BILLS_MANAGE, BILLS_APPROVE, BANKING_MANAGE, DOCUMENTS_MANAGE]);
        guard!(vendor_payments, "vendor payments", [BILLS_MANAGE, BANKING_MANAGE]);
        guard!(vendor_credits, "vendor credits", [BILLS_MANAGE]);
        guard!(expenses, "expenses", [EXPENSES_CREATE, EXPENSES_APPROVE, BILLS_MANAGE, DOCUMENTS_MANAGE]);
        guard!(fin_accounts, "bank and card accounts", [BANKING_MANAGE, BANKING_RECONCILE]);
        guard!(bank_txns, "bank transactions", [BANKING_MANAGE, BANKING_RECONCILE]);
        guard!(import_batches, "bank imports", [BANKING_MANAGE]);
        guard!(reconciliations, "reconciliations", [BANKING_RECONCILE]);
        guard!(events, "source events", [EVENTS_PROCESS]);
        guard!(deferred, "revenue schedules", [EVENTS_PROCESS, JOURNAL_POST]);
        guard!(connectors, "integrations", [SETTINGS_MANAGE, EVENTS_PROCESS]);
        guard!(assets, "fixed assets", [ASSETS_MANAGE]);
        guard!(jurisdictions, "tax jurisdictions", [TAX_MANAGE]);
        guard!(tax_rates, "tax rates", [TAX_MANAGE]);
        guard!(tax_txns, "tax records", [
            TAX_MANAGE, INVOICES_MANAGE, BILLS_MANAGE, BILLS_APPROVE, EXPENSES_CREATE, EXPENSES_APPROVE, EVENTS_PROCESS,
        ]);
        guard!(budgets, "budgets", [BUDGETS_MANAGE]);
        guard!(scenarios, "forecast scenarios", [BUDGETS_MANAGE]);
        guard!(documents, "documents", [DOCUMENTS_MANAGE, BILLS_MANAGE, INVOICES_MANAGE, EXPENSES_CREATE]);
        guard!(reviews, "CPA review requests", [REVIEW_REQUEST, JOURNAL_CREATE]);
        // Notifications (reading/dismissing) and number counters change as a side effect of
        // ordinary work, so anyone signed in may change them.

        for e in new.entries.iter().filter(|e| e.status.in_ledger()) {
            let was_in_ledger = self.entries.iter().any(|o| o.id == e.id && o.status.in_ledger());
            if was_in_ledger {
                continue;
            }
            let needs: &[&str] = match &e.source {
                Source::Manual | Source::OpeningBalance | Source::Recurring(_) => &[JOURNAL_POST],
                Source::Reversal(_) => &[JOURNAL_REVERSE],
                Source::Invoice(_) | Source::CustomerPayment(_) | Source::CreditNote(_) => &[INVOICES_MANAGE],
                Source::InvoiceWriteOff(_) => &[JOURNAL_APPROVE],
                Source::Bill(_) => &[BILLS_APPROVE],
                Source::VendorPayment(_) | Source::VendorCredit(_) | Source::Reimbursement(_) => &[BILLS_MANAGE],
                Source::Expense(_) => &[EXPENSES_CREATE, EXPENSES_APPROVE],
                Source::BankTransaction(_) | Source::Transfer | Source::Deposit => &[BANKING_MANAGE],
                Source::ReconciliationAdjustment(_) => &[BANKING_RECONCILE],
                Source::SourceEvent(_) => &[EVENTS_PROCESS],
                Source::RevenueRecognition(_) => &[JOURNAL_POST, EVENTS_PROCESS],
                Source::Depreciation(_) | Source::AssetDisposal(_) => &[ASSETS_MANAGE],
                Source::TaxPayment(_) => &[TAX_MANAGE],
                Source::YearEndClose(_) => &[PERIODS_CLOSE],
            };
            if !can_any(needs) {
                return Err(format!("Your role can't post {} entries ({}).", e.source.kind().to_lowercase(), e.number));
            }
        }
        Ok(())
    }
}

/// Test-only tracer: while enabled, every engine permission check compares the books with the
/// previous check and verifies the difference with `check_permissions` for the previous actor.
#[cfg(test)]
pub(crate) mod trace {
    use super::Books;
    use std::cell::RefCell;
    thread_local! {
        static STATE: RefCell<Option<(Books, String)>> = const { RefCell::new(None) };
        pub static ON: RefCell<bool> = const { RefCell::new(false) };
        pub static FAILS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }
    pub fn step(b: &Books, actor: &str) {
        if !ON.with(|o| *o.borrow()) {
            return;
        }
        STATE.with(|st| {
            let mut st = st.borrow_mut();
            if let Some((prev, who)) = st.take() {
                if who != "system" && b.user(&who).is_some() {
                    if let Err(e) = prev.check_permissions(b, &who) {
                        FAILS.with(|f| f.borrow_mut().push(format!("{who}: {e}")));
                    }
                }
            }
            *st = Some((b.clone(), actor.to_string()));
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::seed;
    use crate::engine::{Date, Line, NewEntry, Source};

    #[test]
    fn accepts_a_normal_change_and_refuses_tampering() {
        let old = seed::demo_company();
        let mut new = old.clone();
        // A normal manual entry by sam is fine when sam is signed in.
        let cash = new.sys("cash_checking");
        let office = new.sys("office");
        let e = NewEntry { date: Date::new(2026, 11, 30), description: "Test".into(), source: Source::Manual, lines: vec![Line::dr(office, 1_000, ""), Line::cr(cash, 1_000, "")], attachments: vec![] };
        new.create_draft("sam", e).unwrap();
        assert!(old.validate_update(&new, Some("sam")).is_ok());
        // ...but not when someone else is signed in.
        assert!(old.validate_update(&new, Some("riley")).is_err());
        // ...and it's fine without sign-in.
        assert!(old.validate_update(&new, None).is_ok());

        // Editing a posted entry is refused.
        let mut bad = old.clone();
        let idx = bad.entries.iter().position(|e| e.status.in_ledger()).unwrap();
        bad.entries[idx].lines[0].memo.push_str(" edited");
        assert!(old.validate_update(&bad, None).is_err());

        // Dropping audit history is refused.
        let mut bad = old.clone();
        bad.audit.pop();
        assert!(old.validate_update(&bad, None).is_err());

        // Changing someone's role without permission is refused.
        let mut bad = old.clone();
        let i = bad.users.iter().position(|u| u.id == "riley").unwrap();
        bad.users[i].role = crate::engine::Role::SuperAdmin;
        assert!(old.validate_update(&bad, Some("riley")).is_err());

        // Read-only roles can't change financial records, even with honest audit events.
        let mut bad = old.clone();
        bad.invoices[0].memo.push_str(" edited");
        assert!(old.validate_update(&bad, Some("taylor")).is_err());
        assert!(old.validate_update(&bad, Some("riley")).is_ok());
        // An AR clerk can't slip in a posted manual entry.
        let mut bad = old.clone();
        let mut forged = bad.entries.iter().find(|e| e.status.in_ledger() && e.source == Source::Manual).unwrap().clone();
        forged.id = bad.entries.iter().map(|e| e.id).max().unwrap() + 1;
        forged.number = "JE-FORGED".into();
        bad.entries.push(forged);
        assert!(old.validate_update(&bad, Some("riley")).is_err());
    }

    /// Building the demo company performs hundreds of real actions by different people.
    /// Every one of them must pass the server's role checks.
    #[test]
    fn every_demo_action_passes_the_server_role_checks() {
        super::trace::ON.with(|o| *o.borrow_mut() = true);
        let b = seed::demo_company();
        super::trace::step(&b, "system");
        super::trace::ON.with(|o| *o.borrow_mut() = false);
        let fails = super::trace::FAILS.with(|f| f.borrow().clone());
        assert!(fails.is_empty(), "{} refused steps, first: {:?}", fails.len(), &fails[..fails.len().min(10)]);
    }
}
