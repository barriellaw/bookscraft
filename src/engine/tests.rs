//! Accounting engine tests — the acceptance criteria from the blueprint's phases 1–5.

use super::banking::{parse_csv_statement, parse_ofx_statement};
use super::books::{AcctError, Books};
use super::date::Date;
use super::model::*;
use super::money::Minor;
use super::operations::{BillDraft, ExpenseDraft, InvoiceDraft};
use super::planning::NewAsset;
use super::reports::Drill;
use super::revenue::make_event;
use super::seed::{blank_company, demo_company};

fn d(m: u32, day: u32) -> Date {
    Date::new(2026, m, day)
}

fn books() -> Books {
    let mut b = blank_company(2026);
    b.set_clock_date(d(1, 1));
    b
}

fn entry(b: &Books, lines: Vec<Line>, date: Date) -> NewEntry {
    let _ = b;
    NewEntry { date, description: "Test".into(), source: Source::Manual, lines, attachments: vec![] }
}

/// Create, submit, approve (if needed) and post a manual entry.
fn post_manual(b: &mut Books, lines: Vec<Line>, date: Date) -> Result<Id, AcctError> {
    let id = b.create_draft("sam", entry(b, lines, date))?;
    if b.submit_entry("sam", id)? == JeStatus::PendingApproval {
        b.approve_entry("jordan", id)?;
    }
    b.post_entry("sam", id)?;
    Ok(id)
}

// ───────────── Phase 1: foundation ─────────────

#[test]
fn balanced_entry_posts_and_unbalanced_is_rejected() {
    let mut b = books();
    let (cash, rev) = (b.sys("clearing"), b.sys("rev_subscription"));
    // The blueprint's $100 subscription example.
    let id = post_manual(&mut b, vec![Line::dr(cash, 10_000, ""), Line::cr(rev, 10_000, "")], d(1, 5)).unwrap();
    assert_eq!(b.entry(id).unwrap().status, JeStatus::Posted);
    let bad = b.create_draft("sam", entry(&b, vec![Line::dr(cash, 10_000, ""), Line::cr(rev, 9_999, "")], d(1, 5))).unwrap();
    assert!(matches!(b.submit_entry("sam", bad), Err(AcctError::Unbalanced { debits: 10_000, credits: 9_999 })));
    assert_eq!(b.entry(bad).unwrap().status, JeStatus::Draft);
    // Fewer than two lines.
    let one = b.create_draft("sam", entry(&b, vec![Line::dr(cash, 1, "")], d(1, 5))).unwrap();
    assert_eq!(b.submit_entry("sam", one), Err(AcctError::TooFewLines));
    // A line with both sides, or negative amounts.
    let both = vec![Line { account: cash, debit: 5, credit: 5, memo: String::new(), department: String::new() }, Line::cr(rev, 0, "")];
    assert!(b.validate_lines(&both).is_err());
}

#[test]
fn multi_line_entries_and_header_accounts() {
    let mut b = books();
    let lines = vec![
        Line::dr(b.sys("cash_checking"), 9_700, ""),
        Line::dr(b.sys("processing_fees"), 300, ""),
        Line::cr(b.sys("rev_subscription"), 6_000, ""),
        Line::cr(b.sys("rev_product"), 4_000, ""),
    ];
    post_manual(&mut b, lines, d(2, 1)).unwrap();
    let header = b.account_by_number("1000").unwrap();
    let r = b.validate_lines(&[Line::dr(header, 1, ""), Line::cr(b.sys("rev_other"), 1, "")]);
    assert!(matches!(r, Err(AcctError::InvalidLine(_))));
}

#[test]
fn posted_entries_are_immutable_and_reversal_restores_balances() {
    let mut b = books();
    let (cash, exp) = (b.sys("cash_checking"), b.sys("cloud"));
    let id = post_manual(&mut b, vec![Line::dr(exp, 50_000, ""), Line::cr(cash, 50_000, "")], d(3, 1)).unwrap();
    // No edit path for posted entries.
    let edit = b.update_draft("sam", id, entry(&b, vec![Line::dr(exp, 1, ""), Line::cr(cash, 1, "")], d(3, 1)));
    assert!(matches!(edit, Err(AcctError::InvalidState(_))));
    assert!(matches!(b.void_entry("sam", id, "oops"), Err(AcctError::InvalidState(_))));
    let before = b.entry(id).unwrap().lines.clone();
    let rid = b.reverse_entry("jordan", id, d(3, 2), "Wrong vendor").unwrap();
    assert_eq!(b.entry(id).unwrap().lines, before, "original lines never change");
    assert_eq!(b.entry(id).unwrap().status, JeStatus::Reversed);
    assert_eq!(b.entry(id).unwrap().reversed_by, Some(rid));
    assert_eq!(b.entry(rid).unwrap().reversal_of, Some(id));
    assert_eq!(b.balance(exp, None, None), 0);
    assert_eq!(b.balance(cash, None, None), 0);
    // Can't reverse twice.
    assert!(b.reverse_entry("jordan", id, d(3, 2), "again").is_err());
}

#[test]
fn trial_balance_balances_and_reports_agree_with_ledger() {
    let b = demo_company();
    let tb = b.report_trial_balance(d(11, 30));
    assert!(tb.checks.iter().all(|c| c.1), "{:?}", tb.checks);
    let bs = b.report_balance_sheet(d(11, 30), Some(d(6, 30)));
    assert!(bs.checks.iter().all(|c| c.1), "A = L + E: {:?}", bs.checks);
    let cf = b.report_cash_flow(d(1, 1), d(11, 30));
    assert!(cf.checks.iter().all(|c| c.1), "cash flow: {:?}", cf.checks);
    let eq = b.report_equity(d(1, 1), d(11, 30));
    assert!(eq.checks.iter().all(|c| c.1), "equity: {:?}", eq.checks);
    assert!(b.integrity_report().is_empty(), "{:?}", b.integrity_report());
    // P&L net income equals the change in undistributed earnings on the balance sheet.
    let p = b.pnl(d(1, 1), d(11, 30), Basis::Accrual);
    let earnings: Minor = b.accounts().iter().filter(|a| matches!(a.atype, AccountType::Revenue | AccountType::Expense)).map(|a| -b.balance(a.id, None, Some(d(11, 30)))).sum();
    assert_eq!(p.net_income, earnings);
    // Every drill-down on the P&L points to a real account.
    for r in b.report_pnl(d(1, 1), d(11, 30), Basis::Accrual, None).rows {
        if let Drill::Account(a) = r.drill {
            assert!(b.account(a).is_some());
        }
    }
}

#[test]
fn closed_and_locked_periods_reject_postings_until_authorized_reopen() {
    let mut b = books();
    let (cash, rev) = (b.sys("cash_checking"), b.sys("rev_other"));
    b.set_period_status("jordan", 1, PeriodStatus::Closed, "January done").unwrap();
    let r = post_manual(&mut b, vec![Line::dr(cash, 100, ""), Line::cr(rev, 100, "")], d(1, 15));
    assert!(matches!(r, Err(AcctError::PeriodClosed(_))));
    // Closing out of order is refused.
    assert!(b.set_period_status("jordan", 3, PeriodStatus::Closed, "x").is_err());
    // Finance admin may not reopen; super admin may, with a reason.
    assert!(matches!(b.set_period_status("jordan", 1, PeriodStatus::Open, "need fix"), Err(AcctError::Forbidden(_))));
    assert!(b.set_period_status("alex", 1, PeriodStatus::Open, "").is_err());
    b.set_period_status("alex", 1, PeriodStatus::Open, "Late vendor invoice").unwrap();
    post_manual(&mut b, vec![Line::dr(cash, 100, ""), Line::cr(rev, 100, "")], d(1, 15)).unwrap();
    // The earlier attempt left an approved-but-unposted entry; closing requires clearing it.
    assert!(b.set_period_status("jordan", 1, PeriodStatus::Closed, "again").is_err());
    b.void_entry("sam", 1, "Posted again after reopen").unwrap();
    b.set_period_status("jordan", 1, PeriodStatus::Closed, "again").unwrap();
    b.set_period_status("jordan", 1, PeriodStatus::Locked, "locked").unwrap();
    assert!(post_manual(&mut b, vec![Line::dr(cash, 1, ""), Line::cr(rev, 1, "")], d(1, 20)).is_err());
    assert_eq!(b.period_history().len(), 4);
    // No period at all.
    assert!(matches!(post_manual(&mut b, vec![Line::dr(cash, 1, ""), Line::cr(rev, 1, "")], Date::new(2030, 1, 1)), Err(AcctError::NoPeriod(_))));
}

#[test]
fn approvals_enforce_thresholds_and_separation_of_duties() {
    let mut b = books();
    let (cash, exp) = (b.sys("cash_checking"), b.sys("payroll"));
    let id = b.create_draft("sam", entry(&b, vec![Line::dr(exp, 2_000_000, ""), Line::cr(cash, 2_000_000, "")], d(2, 1))).unwrap();
    assert_eq!(b.submit_entry("sam", id).unwrap(), JeStatus::PendingApproval);
    // Posting before approval is refused.
    assert!(b.post_entry("sam", id).is_err());
    // Accountant can't approve; the creator can't approve their own.
    assert!(matches!(b.approve_entry("sam", id), Err(AcctError::Forbidden(_))));
    let own = b.create_draft("jordan", entry(&b, vec![Line::dr(exp, 2_000_000, ""), Line::cr(cash, 2_000_000, "")], d(2, 1))).unwrap();
    b.submit_entry("jordan", own).unwrap();
    assert_eq!(b.approve_entry("jordan", own), Err(AcctError::SelfApproval));
    b.approve_entry("jordan", id).unwrap();
    b.post_entry("sam", id).unwrap();
    // Auditor is read-only.
    assert!(matches!(b.create_draft("taylor", entry(&b, vec![], d(2, 1))), Err(AcctError::Forbidden(_))));
}

#[test]
fn audit_log_is_hash_chained_and_tamper_evident() {
    let mut b = demo_company();
    assert!(b.verify_audit_chain().is_ok());
    assert!(b.audit_log().iter().any(|e| e.action == "journal.reverse"));
    assert!(b.audit_log().iter().any(|e| e.action == "period.status"));
    assert!(b.audit_log().iter().any(|e| e.action == "bank.reconcile"));
    // Timestamps run forward.
    assert!(b.audit_log().windows(2).all(|w| w[0].ts <= w[1].ts));
    // Tamper with a record and the chain breaks there.
    b.audit[10].after = "edited".into();
    assert_eq!(b.verify_audit_chain(), Err(11));
}

#[test]
fn accounts_used_by_postings_cannot_be_deleted() {
    let mut b = books();
    let (cash, rev) = (b.sys("cash_checking"), b.sys("rev_other"));
    post_manual(&mut b, vec![Line::dr(cash, 100, ""), Line::cr(rev, 100, "")], d(1, 2)).unwrap();
    assert!(b.delete_unused_account("alex", rev).is_err());
    // Can't archive while it has a balance.
    assert!(b.set_account_active("alex", rev, false).is_err());
    let id = b.create_account("jordan", "6995", "Team events", AccountType::Expense, Class::OperatingExpense, "Operating", None, "").unwrap();
    b.set_account_active("jordan", id, false).unwrap();
    assert!(b.validate_lines(&[Line::dr(id, 1, ""), Line::cr(cash, 1, "")]).is_err(), "archived accounts take no postings");
    assert!(b.create_account("jordan", "6995", "dup", AccountType::Expense, Class::OperatingExpense, "", None, "").is_err());
}

#[test]
fn concurrent_posting_is_serialized_and_numbers_are_unique() {
    use std::sync::{Arc, Mutex};
    let b = Arc::new(Mutex::new(books()));
    let mut handles = vec![];
    for t in 0..8 {
        let b = Arc::clone(&b);
        handles.push(std::thread::spawn(move || {
            for i in 0..25 {
                let mut g = b.lock().unwrap();
                let (cash, rev) = (g.sys("cash_checking"), g.sys("rev_other"));
                let e = NewEntry { date: d(4, 1 + (i % 28) as u32), description: format!("t{t}-{i}"), source: Source::Manual, lines: vec![Line::dr(cash, 100 + i, ""), Line::cr(rev, 100 + i, "")], attachments: vec![] };
                g.post_system("sam", e).unwrap();
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    let g = b.lock().unwrap();
    let mut nums: Vec<&str> = g.entries().iter().map(|e| e.number.as_str()).collect();
    nums.sort();
    nums.dedup();
    assert_eq!(nums.len(), 200);
    assert!(g.report_trial_balance(d(12, 31)).checks[0].1);
}

// ───────────── Phase 2: operational bookkeeping ─────────────

#[test]
fn invoice_partial_payment_and_aging() {
    let mut b = books();
    let c = b.add_customer("riley", "Acme", "", 30, false).unwrap();
    let rate = {
        let j = b.add_jurisdiction("alex", "Test State", "State").unwrap();
        b.add_tax_rate("alex", j, "Sales", 62_500, d(1, 1), "").unwrap()
    };
    let inv = b
        .create_invoice("riley", InvoiceDraft { customer: c, issue_date: d(3, 1), terms_days: 30, lines: vec![InvoiceLine { description: "Ads".into(), qty: 2, unit_price: 50_000, account: b.sys("rev_other"), taxable: true }], discount: 10_000, tax_rate: Some(rate), memo: String::new() })
        .unwrap();
    assert_eq!(b.finalize_invoice("riley", inv).unwrap(), InvoiceStatus::Sent);
    let i = b.invoices()[0].clone();
    assert_eq!(i.tax, 5_625); // 6.25% of 90,000 cents
    assert_eq!(i.total(), 95_625);
    // Accounting records: Dr AR total, Dr discounts, Cr revenue, Cr tax.
    let je = b.entry(i.je.unwrap()).unwrap();
    assert!(je.is_balanced());
    assert_eq!(b.balance(b.sys("ar"), None, None), 95_625);
    assert_eq!(-b.balance(b.sys("sales_tax"), None, None), 5_625);
    // Partial payment.
    b.record_customer_payment("riley", c, d(3, 15), 40_000, b.sys("cash_checking"), "ACH", vec![(inv, 40_000)]).unwrap();
    assert_eq!(b.invoice_status(&b.invoices()[0], d(3, 20)), InvoiceStatus::PartiallyPaid);
    assert_eq!(b.invoice_status(&b.invoices()[0], d(4, 15)), InvoiceStatus::Overdue);
    // Over-allocation is refused.
    assert!(b.record_customer_payment("riley", c, d(3, 16), 99_999, b.sys("cash_checking"), "x", vec![(inv, 99_999)]).is_err());
    let aging = b.report_ar_aging(d(4, 15));
    assert!(aging.checks[0].1, "{:?}", aging.checks);
    b.issue_credit_note("riley", inv, d(4, 16), 5_625, "goodwill").unwrap();
    b.record_customer_payment("riley", c, d(4, 20), 50_000, b.sys("cash_checking"), "ACH", vec![(inv, 50_000)]).unwrap();
    assert_eq!(b.invoice_status(&b.invoices()[0], d(4, 21)), InvoiceStatus::Paid);
    assert_eq!(b.balance(b.sys("ar"), None, None), 0);
}

#[test]
fn bill_needs_approval_then_posts_and_pays() {
    let mut b = books();
    let cloud = b.sys("cloud");
    let v = b.add_vendor("casey", "Cloud Co", "", "", false, 30, cloud).unwrap();
    let bill = b.create_bill("casey", BillDraft { vendor: v, vendor_ref: "A-1".into(), bill_date: d(5, 1), terms_days: None, lines: vec![BillLine { description: "Hosting".into(), account: cloud, amount: 50_000 }], recurring_monthly: false }).unwrap();
    // Can't pay before approval.
    assert!(b.pay_bill("sam", bill, d(5, 2), 50_000, b.sys("cash_checking")).is_err());
    b.submit_bill("casey", bill).unwrap();
    assert!(b.approve_bill("casey", bill).is_err());
    let je = b.approve_bill("jordan", bill).unwrap();
    // The blueprint's $500 hosting example.
    let e = b.entry(je).unwrap();
    assert_eq!(e.lines[0].account, cloud);
    assert_eq!(e.lines[0].debit, 50_000);
    assert_eq!(e.lines[1].account, b.sys("ap"));
    assert_eq!(e.lines[1].credit, 50_000);
    b.pay_bill("sam", bill, d(5, 10), 20_000, b.sys("cash_checking")).unwrap();
    assert_eq!(b.bill_status(&b.bills()[0], d(5, 11)), BillStatus::PartiallyPaid);
    b.pay_bill("sam", bill, d(5, 20), 30_000, b.sys("cash_checking")).unwrap();
    assert_eq!(b.bill_status(&b.bills()[0], d(5, 21)), BillStatus::Paid);
    assert_eq!(b.balance(b.sys("ap"), None, None), 0);
    assert_eq!(b.balance(b.sys("cash_checking"), None, None), -50_000);
    // Duplicate vendor reference.
    assert!(matches!(b.create_bill("casey", BillDraft { vendor: v, vendor_ref: "A-1".into(), bill_date: d(5, 1), terms_days: None, lines: vec![BillLine { description: "x".into(), account: cloud, amount: 1 }], recurring_monthly: false }), Err(AcctError::Duplicate(_))));
    assert!(b.report_ap_aging(d(5, 21)).checks[0].1);
}

#[test]
fn expenses_detect_duplicates_and_reimburse_employees() {
    let mut b = books();
    let draft = ExpenseDraft { date: d(6, 1), vendor_name: "Cafe".into(), category: b.sys("travel"), amount: 4_200, tax: 0, paid_from: None, employee: Some("sam".into()), department: String::new(), project: String::new(), description: "Lunch".into(), receipt: None, mileage_miles: None };
    let id = b.submit_expense("sam", draft.clone(), false).unwrap();
    assert!(matches!(b.submit_expense("sam", draft.clone(), false), Err(AcctError::Duplicate(_))));
    // Employee can't approve their own claim.
    assert!(b.approve_expense("sam", id).is_err());
    b.approve_expense("jordan", id).unwrap();
    assert_eq!(-b.balance(b.sys("reimb_payable"), None, None), 4_200);
    b.reimburse_expense("casey", id, d(6, 5), b.sys("cash_checking")).unwrap();
    assert_eq!(b.balance(b.sys("reimb_payable"), None, None), 0);
    assert_eq!(b.expenses()[0].status, ExpenseStatus::Reimbursed);
}

// ───────────── Phase 3: banking ─────────────

#[test]
fn duplicate_imports_are_skipped_and_matching_never_double_posts() {
    let mut b = books();
    let chk = b.sys("cash_checking");
    let f = b.add_fin_account("alex", "Bank", "Checking", FinKind::Checking, "1234", chk).unwrap();
    assert!(b.add_fin_account("alex", "Bank", "Bad", FinKind::Checking, "123456789", chk).is_err(), "full numbers refused");
    let rev = b.sys("rev_other");
    let je = post_manual(&mut b, vec![Line::dr(chk, 12_345, ""), Line::cr(rev, 12_345, "")], d(7, 1)).unwrap();
    let csv = "Date,Description,Amount\n2026-07-02,DEPOSIT,123.45\n2026-07-03,FEE,-5.00\n";
    let (lines, errs) = parse_csv_statement(csv);
    let r1 = b.import_statement("sam", f, "CSV", "a.csv", lines.clone(), errs.clone()).unwrap();
    let r2 = b.import_statement("sam", f, "CSV", "a.csv", lines, errs).unwrap();
    assert_eq!((r1.imported, r1.skipped_duplicates), (2, 0));
    assert_eq!((r2.imported, r2.skipped_duplicates), (0, 2));
    let entries_before = b.entries().len();
    let dep = b.bank_txns()[0].id;
    assert_eq!(b.match_suggestions(dep), vec![je]);
    b.match_bank_txn("sam", dep, je).unwrap();
    assert_eq!(b.entries().len(), entries_before, "matching posts nothing new");
    // Same entry can't be matched twice.
    assert!(b.categorize_bank_txn("sam", dep, vec![(rev, 12_345)], "").is_err());
    let fee = b.bank_txns()[1].id;
    b.categorize_bank_txn("sam", fee, vec![(b.sys("bank_fees"), 300), (b.sys("other_opex"), 200)], "split").unwrap();
    assert_eq!(b.balance(chk, None, None), 12_345 - 500);
    // OFX parsing.
    let ofx = "<OFX><STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20260705120000<TRNAMT>-19.99<FITID>X1<NAME>SaaS</STMTTRN></OFX>";
    let (l, e) = parse_ofx_statement(ofx);
    assert!(e.is_empty());
    assert_eq!(l[0].amount, -1999);
    assert_eq!(l[0].date, d(7, 5));
}

#[test]
fn reconciliation_needs_zero_difference_or_explained_adjustment() {
    let mut b = books();
    let chk = b.sys("cash_checking");
    let f = b.add_fin_account("alex", "Bank", "Checking", FinKind::Checking, "1234", chk).unwrap();
    let rev = b.sys("rev_other");
    let a = post_manual(&mut b, vec![Line::dr(chk, 100_000, ""), Line::cr(rev, 100_000, "")], d(8, 1)).unwrap();
    let cloud = b.sys("cloud");
    post_manual(&mut b, vec![Line::dr(cloud, 30_000, ""), Line::cr(chk, 30_000, "")], d(8, 20)).unwrap();
    let open = b.uncleared_book_lines(f, d(8, 31));
    assert_eq!(open.len(), 2);
    // Only the deposit cleared; bank shows 1,000.00 — but statement says 999.00.
    let err = b.complete_reconciliation("sam", f, d(8, 31), 99_900, vec![(a, 0)], None);
    assert!(err.is_err());
    // Explained adjustment needs approval rights (accountant lacks them).
    assert!(b.complete_reconciliation("sam", f, d(8, 31), 99_900, vec![(a, 0)], Some("Bank fee not recorded".into())).is_err());
    let rid = b.complete_reconciliation("jordan", f, d(8, 31), 99_900, vec![(a, 0)], Some("Bank fee not recorded".into())).unwrap();
    let rec = &b.reconciliations()[rid as usize - 1];
    assert!(rec.adjustment_je.is_some());
    // The outstanding payment carries forward; the cleared deposit doesn't.
    let next = b.uncleared_book_lines(f, d(9, 30));
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].amount, -30_000);
    b.complete_reconciliation("sam", f, d(9, 30), 69_900, vec![(next[0].je, next[0].line)], None).unwrap();
    assert_eq!(b.reconciliations().len(), 2);
}

// ───────────── Phase 4: BooksCraft integrations ─────────────

#[test]
fn processor_flow_clears_to_zero_and_keeps_gross_separate() {
    let mut b = books();
    let ev = |id: &str, k: EventKind| make_event("Stripe", id, d(9, 1), k);
    b.process_event("system", make_event("BooksCraft Subscriptions", "pay1", d(9, 1), EventKind::SubscriptionPaymentSucceeded { plan: Plan::Monthly, amount: 10_000, service_start: d(9, 1), customer_ref: "c1".into() })).unwrap();
    b.process_event("system", ev("fee1", EventKind::PaymentFeeRecorded { amount: 300, reference: "f".into() })).unwrap();
    b.process_event("system", ev("po1", EventKind::PayoutCompleted { amount: 9_700, payout_ref: "po".into() })).unwrap();
    assert_eq!(b.balance(b.sys("clearing"), None, None), 0, "clearing returns to zero");
    assert_eq!(-b.balance(b.sys("rev_subscription"), None, None), 10_000, "gross revenue, not net payout");
    assert_eq!(b.balance(b.sys("processing_fees"), None, None), 300);
    assert_eq!(b.balance(b.sys("cash_checking"), None, None), 9_700);
    let r = b.report_processor_reconciliation(d(9, 1), d(9, 30));
    assert!(r.checks[0].1);
}

#[test]
fn duplicate_events_never_duplicate_entries_and_bad_signatures_are_rejected() {
    let mut b = books();
    let e = make_event("BooksCraft Shop", "order-77", d(9, 3), EventKind::ShopOrderCompleted { gross: 10_000, discount: 1_000, tax: 563, shipping: 495, order_ref: "o77".into() });
    let first = b.process_event("system", e.clone()).unwrap();
    let n = b.entries().len();
    let again = b.process_event("system", e.clone()).unwrap();
    assert!(again.duplicate);
    assert_eq!(again.entries, first.entries);
    assert_eq!(b.entries().len(), n);
    assert_eq!(b.events()[0].duplicate_deliveries, 1);
    let mut forged = e.clone();
    forged.id = "order-78".into();
    assert!(matches!(b.process_event("system", forged), Err(AcctError::Unauthenticated(_))));
    // Principal/agent not confirmed => no revenue booked; event goes to failed queue.
    let mut s = b.settings().clone();
    s.shop_principal = false;
    b.update_settings("alex", s, "test").unwrap();
    let e2 = make_event("BooksCraft Shop", "order-79", d(9, 4), EventKind::ShopOrderCompleted { gross: 10_000, discount: 0, tax: 0, shipping: 0, order_ref: "o79".into() });
    for _ in 0..3 {
        assert!(b.process_event("system", e2.clone()).is_err());
    }
    assert_eq!(b.events().iter().find(|r| r.event.id == "order-79").unwrap().status, EventStatus::DeadLetter);
}

#[test]
fn annual_subscription_is_deferred_and_recognized_exactly() {
    let mut b = books();
    // The blueprint's $74.99 annual example.
    b.process_event("system", make_event("BooksCraft Subscriptions", "ann1", d(1, 10), EventKind::SubscriptionPaymentSucceeded { plan: Plan::Annual, amount: 7_499, service_start: d(1, 10), customer_ref: "cus".into() })).unwrap();
    assert_eq!(-b.balance(b.sys("deferred_rev"), None, None), 7_499);
    assert_eq!(b.balance(b.sys("rev_subscription"), None, None), 0);
    let sched = &b.deferred()[0];
    assert_eq!(sched.lines.iter().map(|l| l.1).sum::<Minor>(), 7_499);
    b.run_revenue_recognition("sam", d(6, 30)).unwrap();
    assert_eq!(-b.balance(b.sys("rev_subscription"), None, None), 624 * 6);
    // Running again recognizes nothing new.
    assert_eq!(b.run_revenue_recognition("sam", d(6, 30)).unwrap(), 0);
    b.set_clock_date(Date::new(2027, 1, 5));
    b.create_fiscal_year("alex", 2027).unwrap();
    b.run_revenue_recognition("sam", Date::new(2027, 1, 31)).unwrap();
    assert_eq!(-b.balance(b.sys("rev_subscription"), None, None), 7_499);
    assert_eq!(b.balance(b.sys("deferred_rev"), None, None), 0);
}

#[test]
fn refunds_of_annual_plans_come_out_of_deferred_revenue_first() {
    let mut b = books();
    b.process_event("system", make_event("BooksCraft Subscriptions", "ann", d(1, 10), EventKind::SubscriptionPaymentSucceeded { plan: Plan::Annual, amount: 12_000, service_start: d(1, 1), customer_ref: "cus9".into() })).unwrap();
    b.run_revenue_recognition("sam", d(3, 31)).unwrap(); // 3,000 recognized
    b.process_event("system", make_event("BooksCraft Subscriptions", "ref", d(4, 2), EventKind::SubscriptionRefunded { amount: 12_000, customer_ref: "cus9".into() })).unwrap();
    assert_eq!(b.balance(b.sys("deferred_rev"), None, None), 0);
    assert_eq!(b.balance(b.sys("refunds"), None, None), 3_000);
    assert_eq!(b.run_revenue_recognition("sam", d(12, 31)).unwrap(), 0);
}

#[test]
fn chargeback_hits_contra_revenue_and_fees() {
    let mut b = books();
    b.process_event("system", make_event("Stripe", "cb1", d(5, 5), EventKind::ChargebackCreated { amount: 7_499, fee: 1_500, reference: "d".into() })).unwrap();
    assert_eq!(b.balance(b.sys("chargebacks"), None, None), 7_499);
    assert_eq!(b.balance(b.sys("processing_fees"), None, None), 1_500);
    assert_eq!(b.balance(b.sys("clearing"), None, None), -8_999);
}

// ───────────── Phase 5: assets, tax, budgets ─────────────

#[test]
fn depreciation_schedules_reconcile_to_asset_balances() {
    let mut b = books();
    let chk = b.sys("cash_checking");
    for (i, method) in [DepMethod::StraightLine, DepMethod::DecliningBalance(200), DepMethod::UnitsOfProduction(10_000, 300)].into_iter().enumerate() {
        let id = b.add_asset("sam", NewAsset { tag: format!("T{i}"), name: "Kit".into(), category: "Equipment".into(), acquired: d(1, 10), cost: 1_000_000, salvage: 100_000, life_months: 36, method, tax_method: TaxDepMethod::Macrs5YearHalfYear, intangible: false, paid_from: Some(chk) }).unwrap();
        let a = b.assets()[id as usize - 1].clone();
        let sched = b.book_schedule(&a);
        assert_eq!(sched.iter().map(|r| r.depreciation).sum::<Minor>(), 900_000, "{method:?} depreciates exactly cost - salvage");
        assert_eq!(sched.last().unwrap().net_book_value, 100_000);
        let tax: Minor = b.tax_schedule(&a).iter().map(|x| x.1).sum();
        assert_eq!(tax, 1_000_000, "MACRS recovers full cost (separate from book)");
    }
    b.run_depreciation("sam", d(6, 30)).unwrap();
    let r = b.report_fixed_assets(d(6, 30));
    assert!(r.checks[0].1, "{:?}", r.checks);
    // Disposal: catches up depreciation and removes the asset.
    b.dispose_asset("sam", 1, d(8, 15), 700_000, chk).unwrap();
    assert!(b.report_fixed_assets(d(8, 31)).checks[0].1);
    assert!(b.report_trial_balance(d(8, 31)).checks[0].1);
}

#[test]
fn tax_rates_are_versioned_and_tax_is_traceable() {
    let mut b = books();
    let j = b.add_jurisdiction("alex", "S", "State").unwrap();
    let v1 = b.add_tax_rate("alex", j, "Sales", 60_000, d(1, 1), "").unwrap();
    let v2 = b.add_tax_rate("alex", j, "Sales", 62_500, d(7, 1), "").unwrap();
    assert_eq!(b.tax_rates()[v1 as usize - 1].effective_to, Some(d(6, 30)));
    assert_eq!(b.tax_rates()[v2 as usize - 1].version, 2);
    let c = b.add_customer("riley", "C", "", 30, false).unwrap();
    let inv = b.create_invoice("riley", InvoiceDraft { customer: c, issue_date: d(7, 2), terms_days: 30, lines: vec![InvoiceLine { description: "x".into(), qty: 1, unit_price: 100_000, account: b.sys("rev_other"), taxable: true }], discount: 0, tax_rate: Some(v2), memo: String::new() }).unwrap();
    b.finalize_invoice("riley", inv).unwrap();
    let t = b.tax_txns().last().unwrap();
    assert_eq!((t.tax, t.je.is_some(), t.direction), (6_250, true, TaxDirection::CollectedFromCustomer));
    b.pay_sales_tax("sam", j, d(8, 1), 6_250, b.sys("cash_checking"), "Q3").unwrap();
    assert_eq!(b.balance(b.sys("sales_tax"), None, None), 0);
}

#[test]
fn budgets_and_forecasts_never_touch_the_ledger() {
    let b0 = demo_company();
    let mut b = b0.clone();
    let n = b.entries().len();
    let tb = b.report_trial_balance(d(11, 30));
    b.create_budget("morgan", "Plan B", 2026, "", super::planning::BudgetSource::Manual).unwrap();
    b.set_budget_cell("morgan", 2, b0.sys("marketing"), 3, 1_000_000).unwrap();
    b.add_scenario("morgan", "Wild", 100_000, 0, 0, "").unwrap();
    assert_eq!(b.entries().len(), n);
    assert_eq!(b.report_trial_balance(d(11, 30)).rows.len(), tb.rows.len());
    let bva = b.report_budget_vs_actual(1, d(11, 30));
    assert!(!bva.rows.is_empty());
}

#[test]
fn permissions_are_enforced_per_role() {
    let mut b = books();
    assert!(b.can("taylor", perm::LEDGER_READ));
    assert!(!b.can("taylor", perm::JOURNAL_CREATE));
    assert!(!b.can("riley", perm::BILLS_MANAGE));
    assert!(!b.can("casey", perm::INVOICES_MANAGE));
    assert!(matches!(b.update_settings("jordan", b.settings().clone(), "x"), Err(AcctError::Forbidden(_))));
    assert!(b.set_user_role("jordan", "sam", Role::FinanceAdmin).is_err());
    b.set_user_role("alex", "sam", Role::Analyst).unwrap();
    assert!(!b.can("sam", perm::JOURNAL_CREATE));
    assert!(b.audit_log().iter().any(|e| e.action == "permission.change"));
    assert!(b.set_user_role("alex", "alex", Role::Auditor).is_err());
}

#[test]
fn year_end_close_moves_earnings_to_retained_earnings() {
    let mut b = books();
    let (cash, rev, exp) = (b.sys("cash_checking"), b.sys("rev_other"), b.sys("cloud"));
    post_manual(&mut b, vec![Line::dr(cash, 500_000, ""), Line::cr(rev, 500_000, "")], d(3, 1)).unwrap();
    post_manual(&mut b, vec![Line::dr(exp, 200_000, ""), Line::cr(cash, 200_000, "")], d(4, 1)).unwrap();
    assert!(b.year_end_close("jordan", 2026).is_err(), "months still open");
    for p in 1..=11 {
        b.set_period_status("jordan", p, PeriodStatus::Closed, "close").unwrap();
    }
    b.year_end_close("jordan", 2026).unwrap();
    assert_eq!(-b.balance(b.sys("retained"), None, None), 300_000);
    assert_eq!(b.balance(rev, None, None), 0);
    // The P&L still shows the year's results (closing entries are excluded).
    assert_eq!(b.pnl(d(1, 1), d(12, 31), Basis::Accrual).net_income, 300_000);
    assert!(b.report_balance_sheet(d(12, 31), None).checks[0].1);
    assert!(b.year_end_close("jordan", 2026).is_err());
}

#[test]
fn full_flow_from_source_event_to_financial_statements() {
    let b = demo_company();
    // Every processed event links to posted entries that appear in the ledger.
    for r in b.events().iter().filter(|r| r.status == EventStatus::Processed) {
        for je in &r.journal_entries {
            let e = b.entry(*je).unwrap();
            assert_eq!(e.source, Source::SourceEvent(r.event.id.clone()));
            assert!(e.status.in_ledger());
        }
    }
    // The seeded duplicate delivery did not double-post.
    let dupes = b.events().iter().find(|r| r.event.id == "evt_annual_cus_8841").unwrap();
    assert_eq!(dupes.duplicate_deliveries, 1);
    assert_eq!(b.entries().iter().filter(|e| e.source == Source::SourceEvent("evt_annual_cus_8841".into())).count(), 1);
    // Revenue by source is reportable separately and matches the P&L.
    let p = b.pnl(d(1, 1), d(11, 30), Basis::Accrual);
    let sub = -b.balance(b.sys("rev_subscription"), Some(d(1, 1)), Some(d(11, 30)));
    let prod = -b.balance(b.sys("rev_product"), Some(d(1, 1)), Some(d(11, 30)));
    assert!(sub > 0 && prod > 0);
    assert!(p.revenue >= sub + prod);
    // Dashboard figures come from the ledger.
    let dash = b.dashboard(d(1, 1), d(11, 30));
    assert_eq!(dash.pnl, p);
    assert_eq!(dash.cash, b.cash_balance(d(11, 30)));
    let (a, l, e) = b.balance_totals(d(11, 30));
    assert_eq!(a, l + e);
    // Cash-basis P&L differs from accrual (deferred revenue, unpaid bills).
    assert_ne!(b.pnl(d(1, 1), d(11, 30), Basis::Cash), p);
    // All aging and register checks pass on the demo books.
    for r in [b.report_ar_aging(d(11, 30)), b.report_ap_aging(d(11, 30)), b.report_fixed_assets(d(11, 30)), b.report_processor_reconciliation(d(1, 1), d(11, 30))] {
        assert!(r.checks.iter().all(|c| c.1), "{}: {:?}", r.title, r.checks);
    }
}

#[test]
fn demo_books_survive_save_and_load() {
    let b = demo_company();
    let dir = std::env::temp_dir().join(format!("bookscraft-test-{}", std::process::id()));
    super::storage::save(&b, &dir).unwrap();
    let back = super::storage::load(&dir).unwrap().unwrap();
    assert_eq!(back.entries().len(), b.entries().len());
    assert!(back.integrity_report().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}
