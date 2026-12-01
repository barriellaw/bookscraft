//! Default chart of accounts and demo company activity for FY2026.
//!
//! Every demo figure is created by calling the same engine operations the UI uses
//! (events, invoices, bills, expenses, imports, reconciliations) — no balance is set by hand.

use super::banking::parse_csv_statement;
use super::books::Books;
use super::date::Date;
use super::model::*;
use super::operations::{BillDraft, ExpenseDraft, InvoiceDraft};
use super::planning::{BudgetSource, NewAsset};
use super::revenue::make_event;

const SYS: &str = "system";

fn d(m: u32, day: u32) -> Date {
    Date::new(2026, m, day.min(Date::days_in_month(2026, m)))
}

/// The default chart of accounts (to be confirmed by the company's CPA).
pub fn default_chart(b: &mut Books) {
    use AccountType as T;
    use Class as C;
    let mut add = |n: &str, name: &str, t: AccountType, c: Class, sub: &str, key: &str, desc: &str| {
        let id = b.insert_account(n, name, t, c, sub, None, if key.is_empty() { None } else { Some(key) });
        b.accounts[id as usize - 1].description = desc.into();
        id
    };
    let cash_hdr = add("1000", "Cash and Cash Equivalents", T::Asset, C::CurrentAsset, "Cash", "", "Summary account for all cash and bank accounts.");
    let checking = add("1010", "Operating Checking", T::Asset, C::CurrentAsset, "Bank", "cash_checking", "Primary operating bank account.");
    let savings = add("1020", "Reserve Savings", T::Asset, C::CurrentAsset, "Bank", "cash_savings", "Interest-bearing reserve account.");
    let petty = add("1030", "Petty Cash", T::Asset, C::CurrentAsset, "Cash", "petty_cash", "Cash on hand.");
    let undep = add("1040", "Undeposited Funds", T::Asset, C::CurrentAsset, "Cash", "undeposited", "Payments received but not yet deposited.");
    add("1100", "Accounts Receivable", T::Asset, C::CurrentAsset, "Receivable", "ar", "Amounts owed by customers on invoices.");
    add("1150", "Payment Processor Clearing", T::Asset, C::CurrentAsset, "Clearing", "clearing", "Gross processor activity waiting for payout. Returns to zero when settled.");
    add("1200", "Prepaid Expenses", T::Asset, C::CurrentAsset, "Prepaid", "prepaid", "Costs paid in advance (e.g. annual insurance).");
    add("1250", "Inventory", T::Asset, C::CurrentAsset, "Inventory", "inventory", "Goods held for sale (if BooksCraft holds stock).");
    add("1500", "Equipment", T::Asset, C::NonCurrentAsset, "Fixed asset", "equipment", "Studio and office equipment.");
    add("1510", "Computer Hardware", T::Asset, C::NonCurrentAsset, "Fixed asset", "hardware", "Laptops, servers and devices.");
    add("1550", "Accumulated Depreciation", T::Asset, C::NonCurrentAsset, "Accumulated depreciation", "accum_dep", "Contra-asset for tangible assets.");
    add("1600", "Intangible Assets", T::Asset, C::NonCurrentAsset, "Intangible", "intangibles", "Trademarks, domains, capitalized software.");
    add("1650", "Accumulated Amortization", T::Asset, C::NonCurrentAsset, "Accumulated depreciation", "accum_amort", "Contra-asset for intangibles.");
    add("1900", "Other Assets", T::Asset, C::NonCurrentAsset, "Other", "other_assets", "Deposits and other long-term assets.");
    add("1999", "Suspense", T::Asset, C::CurrentAsset, "Suspense", "suspense", "Temporary holding for unidentified items. Must be cleared before closing.");
    add("2000", "Accounts Payable", T::Liability, C::CurrentLiability, "Payable", "ap", "Approved vendor bills not yet paid.");
    add("2050", "Business Credit Card Payable", T::Liability, C::CurrentLiability, "Credit card", "cc_payable", "Company card balance.");
    add("2100", "Accrued Expenses", T::Liability, C::CurrentLiability, "Accrued", "accrued", "Expenses incurred but not yet billed.");
    add("2150", "Employee Reimbursements Payable", T::Liability, C::CurrentLiability, "Accrued", "reimb_payable", "Approved out-of-pocket expenses owed to employees.");
    add("2200", "Deferred Revenue", T::Liability, C::CurrentLiability, "Deferred revenue", "deferred_rev", "Subscription payments not yet earned.");
    add("2300", "Sales Tax Payable", T::Liability, C::CurrentLiability, "Tax", "sales_tax", "Sales tax collected and owed to tax authorities.");
    add("2400", "Payroll Liabilities", T::Liability, C::CurrentLiability, "Payroll", "payroll_liab", "Payroll taxes and withholdings (future payroll integration).");
    add("2500", "Loans Payable", T::Liability, C::LongTermLiability, "Loan", "loans", "Equipment and term loans.");
    add("2900", "Other Liabilities", T::Liability, C::CurrentLiability, "Other", "other_liab", "Other obligations.");
    add("3000", "Common Stock", T::Equity, C::Equity, "Stock", "common_stock", "Par value of issued shares.");
    add("3100", "Additional Paid-In Capital", T::Equity, C::Equity, "Capital", "apic", "Shareholder contributions above par. Contributions are equity, never revenue.");
    add("3200", "Retained Earnings", T::Equity, C::RetainedEarnings, "Retained earnings", "retained", "Accumulated earnings (deficit) of prior years.");
    let cye = add("3300", "Current Year Earnings", T::Equity, C::RetainedEarnings, "Computed", "cye", "Computed from this year's revenue and expenses. Not postable.");
    add("3400", "Distributions (Dividends)", T::Equity, C::Equity, "Distributions", "distributions", "Dividends declared to shareholders, where applicable.");
    add("4000", "Subscription Revenue", T::Revenue, C::Revenue, "Subscriptions", "rev_subscription", "BooksCraft subscription plans (monthly and recognized annual).");
    add("4100", "Product Sales Revenue", T::Revenue, C::Revenue, "Shop", "rev_product", "BooksCraft Shop gross merchandise sales (principal basis).");
    add("4130", "Shipping Revenue", T::Revenue, C::Revenue, "Shop", "rev_shipping", "Shipping charged to Shop customers.");
    add("4200", "Other Sales Revenue", T::Revenue, C::Revenue, "Partnerships", "rev_other", "Brand partnerships and other invoiced sales.");
    add("4900", "Refunds and Returns", T::Revenue, C::ContraRevenue, "Contra-revenue", "refunds", "Customer refunds and credit notes.");
    add("4910", "Discounts", T::Revenue, C::ContraRevenue, "Contra-revenue", "discounts", "Discounts and promotions given.");
    add("4920", "Chargebacks", T::Revenue, C::ContraRevenue, "Contra-revenue", "chargebacks", "Disputed payments lost.");
    add("4950", "Other Income", T::Revenue, C::OtherIncome, "Other income", "other_income", "Non-operating income.");
    add("4960", "Interest Income", T::Revenue, C::OtherIncome, "Other income", "interest_income", "Bank interest.");
    add("4970", "Gain on Asset Disposal", T::Revenue, C::OtherIncome, "Other income", "gain_disposal", "Proceeds above net book value.");
    add("5000", "Merchant & Supplier Costs", T::Expense, C::CostOfSales, "Cost of sales", "cogs", "Cost of Shop goods sold.");
    add("5050", "Shipping Expense", T::Expense, C::CostOfSales, "Cost of sales", "shipping_exp", "Fulfilment and postage.");
    add("6000", "Software and Hosting", T::Expense, C::OperatingExpense, "Operating", "software", "SaaS tools and hosting services.");
    add("6010", "Cloud Infrastructure", T::Expense, C::OperatingExpense, "Operating", "cloud", "Compute, storage and bandwidth.");
    add("6020", "Payment Processing Fees", T::Expense, C::OperatingExpense, "Operating", "processing_fees", "Processor fees, including chargeback fees.");
    add("6100", "Advertising and Marketing", T::Expense, C::OperatingExpense, "Operating", "marketing", "Ads, campaigns and promotion.");
    add("6200", "Professional Services", T::Expense, C::OperatingExpense, "Operating", "professional", "Consultants and advisors.");
    add("6210", "Legal Expenses", T::Expense, C::OperatingExpense, "Operating", "legal", "Legal counsel and filings.");
    add("6220", "Accounting Services", T::Expense, C::OperatingExpense, "Operating", "accounting_fees", "Bookkeeping, CPA and audit fees.");
    add("6300", "Insurance", T::Expense, C::OperatingExpense, "Operating", "insurance", "Business insurance.");
    add("6400", "Payroll", T::Expense, C::OperatingExpense, "Operating", "payroll", "Salaries and wages.");
    add("6410", "Contractor Expenses", T::Expense, C::OperatingExpense, "Operating", "contractors", "Independent contractors (1099).");
    add("6500", "Office Expenses", T::Expense, C::OperatingExpense, "Operating", "office", "Supplies and small equipment.");
    add("6600", "Travel", T::Expense, C::OperatingExpense, "Operating", "travel", "Travel, lodging and mileage.");
    add("6700", "Research and Development", T::Expense, C::OperatingExpense, "Operating", "rnd", "Product research.");
    add("6800", "Depreciation", T::Expense, C::OperatingExpense, "Operating", "depreciation", "Book depreciation of fixed assets.");
    add("6810", "Amortization", T::Expense, C::OperatingExpense, "Operating", "amortization", "Amortization of intangibles.");
    add("6900", "Bank Fees", T::Expense, C::OperatingExpense, "Operating", "bank_fees", "Bank charges and reconciliation adjustments.");
    add("6950", "Bad Debt Expense", T::Expense, C::OperatingExpense, "Operating", "bad_debt", "Invoices written off.");
    add("6990", "Other Operating Expenses", T::Expense, C::OperatingExpense, "Operating", "other_opex", "Everything else.");
    add("7000", "Interest Expense", T::Expense, C::OtherExpense, "Other expense", "interest_exp", "Loan interest.");
    add("7100", "Loss on Asset Disposal", T::Expense, C::OtherExpense, "Other expense", "loss_disposal", "Net book value above proceeds.");
    add("7200", "Income Tax Expense", T::Expense, C::OtherExpense, "Other expense", "income_tax", "Corporate income tax provision.");
    for c in [checking, savings, petty, undep] {
        b.accounts[c as usize - 1].parent = Some(cash_hdr);
    }
    b.accounts[cash_hdr as usize - 1].is_header = true;
    b.accounts[cye as usize - 1].is_header = true;
    b.accounts[cash_hdr as usize - 1].cash_flow = CashFlowClass::None;
}

/// A fresh company: chart of accounts, FY periods and nothing else.
pub fn blank_company(year: i32) -> Books {
    let mut b = Books::empty();
    default_chart(&mut b);
    b.create_fiscal_year(SYS, year).expect("periods");
    b
}

fn ok<T>(r: Result<T, super::books::AcctError>, what: &str) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("demo seed failed at {what}: {e}"),
    }
}

/// Demo company with a realistic FY2026 through November.
pub fn demo_company() -> Books {
    let mut b = Books::empty();
    default_chart(&mut b);
    tick(&mut b, Date::new(2025, 12, 15));
    b.create_fiscal_year(SYS, 2026).expect("periods");
    let bk = &mut b;
    tick(bk, d(1, 1));

    // ── banking & tax setup ──
    let checking_gl = bk.sys("cash_checking");
    let card_gl = bk.sys("cc_payable");
    let f_check = ok(bk.add_fin_account("alex", "First Harbor Bank", "Operating Checking", FinKind::Checking, "4821", checking_gl), "fin");
    let f_save = ok(bk.add_fin_account("alex", "First Harbor Bank", "Reserve Savings", FinKind::Savings, "9930", bk.sys("cash_savings")), "fin");
    let f_card = ok(bk.add_fin_account("alex", "Meridian Card Services", "Business Card", FinKind::CreditCard, "1007", card_gl), "fin");
    ok(bk.add_fin_account("alex", "Stripe", "Stripe balance (clearing)", FinKind::Processor, "", bk.sys("clearing")), "fin");
    ok(bk.add_fin_account("alex", "Office", "Petty cash box", FinKind::Cash, "", bk.sys("petty_cash")), "fin");
    bk.fin_accounts[f_check as usize - 1].feed_connected = true;
    let j_state = ok(bk.add_jurisdiction("alex", "Sample State (configure real nexus)", "State"), "jur");
    ok(bk.add_jurisdiction("alex", "Federal (IRS) — records only", "Federal"), "jur");
    ok(bk.add_tax_rate("alex", j_state, "State sales tax", 60_000, d(1, 1), "Sample rate for demonstration — replace with your real rates."), "rate");
    tick(bk, d(1, 2));

    // ── customers & vendors ──
    let c_maple = ok(bk.add_customer("riley", "Maple & Thread Boutique", "ap@maplethread.example", 30, false), "cust");
    let c_urban = ok(bk.add_customer("riley", "Urban Closet Co.", "billing@urbancloset.example", 30, false), "cust");
    let c_stitch = ok(bk.add_customer("riley", "Stitchworks Studio", "hello@stitchworks.example", 15, true), "cust");
    let c_north = ok(bk.add_customer("riley", "Northline Apparel", "finance@northline.example", 45, false), "cust");
    let v_cloud = ok(bk.add_vendor("casey", "Northwind Cloud", "billing@northwind.example", "**-***2291", false, 30, bk.sys("cloud")), "v");
    let v_legal = ok(bk.add_vendor("casey", "Brightline Legal LLP", "ar@brightline.example", "**-***7720", true, 30, bk.sys("legal")), "v");
    let v_cpa = ok(bk.add_vendor("casey", "Ledgerline CPA Group", "office@ledgerline.example", "**-***1184", true, 15, bk.sys("accounting_fees")), "v");
    let v_pixel = ok(bk.add_vendor("casey", "Pixelforge Studio", "jo@pixelforge.example", "***-**-6612", true, 15, bk.sys("contractors")), "v");
    let v_ins = ok(bk.add_vendor("casey", "Harborview Insurance", "policy@harborview.example", "**-***0055", false, 10, bk.sys("prepaid")), "v");
    let v_parcel = ok(bk.add_vendor("casey", "Parcelpoint Logistics", "ar@parcelpoint.example", "**-***3348", false, 20, bk.sys("cogs")), "v");
    ok(bk.add_vendor("casey", "Paperclip Office Supply", "orders@paperclip.example", "", false, 30, bk.sys("office")), "v");

    // ── opening balances (Jan 1), through the full approval workflow ──
    let opening = ok(
        bk.create_draft(
            "sam",
            NewEntry {
                date: d(1, 1),
                description: "Opening balances FY2026 (per prior-year closing, CPA to confirm)".into(),
                source: Source::OpeningBalance,
                lines: vec![
                    Line::dr(checking_gl, 19_700_000, "Opening cash"),
                    Line::dr(bk.sys("cash_savings"), 5_000_000, "Opening reserve"),
                    Line::dr(bk.sys("retained"), 3_400_000, "Accumulated deficit from prior years"),
                    Line::cr(bk.sys("common_stock"), 100_000, "10,000,000 shares at $0.0001 par"),
                    Line::cr(bk.sys("apic"), 28_000_000, "Seed financing above par"),
                ],
                attachments: vec![],
            },
        ),
        "opening",
    );
    ok(bk.submit_entry("sam", opening), "submit opening");
    ok(bk.approve_entry("alex", opening), "approve opening");
    ok(bk.post_entry("sam", opening), "post opening");

    let ctx = Ctx { checking_gl, card_gl, f_check, f_save, f_card, v_ins, v_legal, v_cpa, v_pixel, c_maple, c_urban, c_stitch, c_north };

    // ── month by month ──
    for m in 1..=11u32 {
        let mi = m as i64;
        tick(bk, d(m, 2));
        // Pay last month's cloud bill.
        if m >= 2 {
            let prev = bk.bills.iter().find(|x| x.vendor == v_cloud && x.bill_date == d(m - 1, 3)).map(|x| (x.id, x.total())).unwrap();
            ok(bk.pay_bill("sam", prev.0, d(m, 2), prev.1, checking_gl), "pay cloud");
        }
        // Cloud hosting bill (approved by a different person than the creator).
        tick(bk, d(m, 3));
        let cloud = 48_000 + 4_000 * mi + (mi % 3) * 1_150;
        let cb = ok(bk.create_bill("casey", BillDraft { vendor: v_cloud, vendor_ref: format!("NWC-2026-{m:02}"), bill_date: d(m, 3), terms_days: None, lines: vec![BillLine { description: format!("Hosting & storage {}", d(m, 1).month_label()), account: bk.sys("cloud"), amount: cloud }], recurring_monthly: true }), "cloud bill");
        ok(bk.submit_bill("casey", cb), "s");
        ok(bk.approve_bill("jordan", cb), "a");


        // Card spend: software & ads (small ones post at once, larger ones need approval).
        tick(bk, d(m, 8));
        ok(bk.submit_expense("casey", ExpenseDraft { date: d(m, 8), vendor_name: "Figment Design Suite".into(), category: bk.sys("software"), amount: 18_900, tax: 0, paid_from: Some(card_gl), employee: None, department: "Product".into(), project: String::new(), description: "Design & email tools".into(), receipt: None, mileage_miles: None }, false), "sw");
        tick(bk, d(m, 12));
        let ads = 35_000 + 5_000 * mi;
        let ad = ok(bk.submit_expense("casey", ExpenseDraft { date: d(m, 12), vendor_name: "Canvas Ads Network".into(), category: bk.sys("marketing"), amount: ads, tax: 0, paid_from: Some(card_gl), employee: None, department: "Marketing".into(), project: "Growth".into(), description: format!("Social campaigns {}", d(m, 1).month_label()), receipt: None, mileage_miles: None }, false), "ads");
        if bk.expenses[ad as usize - 1].status == ExpenseStatus::PendingApproval {
            ok(bk.approve_expense("jordan", ad), "approve ads");
        }
        month_extras(bk, m, &ctx);

        // Pay last month's fulfilment bill.
        if m >= 2 {
            tick(bk, d(m, 14));
            let prev = bk.bills.iter().find(|x| x.vendor == v_parcel && x.bill_date == d(m - 1, 25)).map(|x| (x.id, x.total())).unwrap();
            ok(bk.pay_bill("sam", prev.0, d(m, 14), prev.1, checking_gl), "pay parcel");
        }

        // Subscriptions (monthly batch), annual subscriptions (deferred), shop orders.
        tick(bk, d(m, 15));
        let monthly_count = 180 + 35 * mi;
        let monthly_amt = monthly_count * 799;
        ok(bk.process_event(SYS, make_event("BooksCraft Subscriptions", &format!("evt_sub_monthly_2026_{m:02}"), d(m, 15), EventKind::SubscriptionPaymentSucceeded { plan: Plan::Monthly, amount: monthly_amt, service_start: d(m, 1), customer_ref: format!("Monthly plan batch ({monthly_count} payments)") })), "sub event");
        tick(bk, d(m, 20));
        let annual_count = 4 + mi;
        let annual_amt = annual_count * 7_499;
        ok(bk.process_event(SYS, make_event("BooksCraft Subscriptions", &format!("evt_sub_annual_2026_{m:02}"), d(m, 20), EventKind::SubscriptionPaymentSucceeded { plan: Plan::Annual, amount: annual_amt, service_start: d(m, 1), customer_ref: format!("Annual plans {} ({annual_count})", d(m, 1).month_label()) })), "annual event");
        // Quarterly sales tax remittance (the return itself is filed by the tax preparer).
        if m == 4 || m == 7 || m == 10 {
            tick(bk, d(m, 20));
            let qend = d(m, 1).add_days(-1);
            let due = -bk.balance(bk.sys("sales_tax"), None, Some(qend));
            if due > 0 {
                ok(bk.pay_sales_tax("sam", j_state, d(m, 20), due, checking_gl, &format!("Q{} return (filed by tax preparer)", (m - 1) / 3)), "tax pay");
            }
        }
        if m == 7 {
            ok(bk.add_tax_rate("alex", j_state, "State sales tax", 62_500, d(7, 1), "Sample version 2 — rate change mid-year."), "rate v2");
        }
        tick(bk, d(m, 22));
        let orders = 30 + 5 * mi;
        let gross = (1_200 + 180 * mi) * 100;
        let discount = gross / 20;
        let rate = bk.tax_rates.iter().filter(|r| r.effective_to.is_none()).map(|r| r.rate_ppm).next().unwrap_or(0);
        let tax = super::money::apply_rate_ppm(gross - discount, rate);
        let shipping = orders * 495;
        ok(bk.process_event(SYS, make_event("BooksCraft Shop", &format!("evt_shop_2026_{m:02}"), d(m, 22), EventKind::ShopOrderCompleted { gross, discount, tax, shipping, order_ref: format!("Shop orders {} ({orders})", d(m, 1).month_label()) })), "shop");
        if m % 3 == 0 {
            tick(bk, d(m, 24));
            ok(bk.process_event(SYS, make_event("BooksCraft Shop", &format!("evt_shop_refund_2026_{m:02}"), d(m, 24), EventKind::ShopOrderRefunded { amount: 8_900 + 1_000 * mi, order_ref: format!("Returns {}", d(m, 1).month_label()) })), "refund");
        }
        // Merchant/supplier costs billed by the fulfilment partner.
        tick(bk, d(m, 25));
        let cogs = gross * 55 / 100;
        let ship = orders * 410;
        let pb = ok(bk.create_bill("casey", BillDraft { vendor: v_parcel, vendor_ref: format!("PP-{m:02}-2026"), bill_date: d(m, 25), terms_days: None, lines: vec![BillLine { description: "Merchandise cost".into(), account: bk.sys("cogs"), amount: cogs }, BillLine { description: "Fulfilment & postage".into(), account: bk.sys("shipping_exp"), amount: ship }], recurring_monthly: true }), "parcel");
        ok(bk.submit_bill("casey", pb), "s");
        ok(bk.approve_bill("jordan", pb), "a");
        // Pay the card in full from checking (except November, still open).
        if m <= 10 {
            tick(bk, d(m, 26));
            let card_bal = -bk.balance(card_gl, None, Some(d(m, 26)));
            if card_bal > 0 {
                ok(bk.transfer("sam", f_check, f_card, d(m, 26), card_bal, "Card payment"), "card pay");
            }
        }
        // Processing fees and payout.
        tick(bk, d(m, 27));
        let payments = monthly_count + annual_count + orders;
        let processed = monthly_amt + annual_amt + gross - discount + tax + shipping;
        let fee = processed * 29 / 1000 + payments * 30;
        ok(bk.process_event(SYS, make_event("Stripe", &format!("evt_fee_2026_{m:02}"), d(m, 27), EventKind::PaymentFeeRecorded { amount: fee, reference: format!("Stripe fees {}", d(m, 1).month_label()) })), "fee");
        if m == 9 {
            ok(bk.process_event(SYS, make_event("Stripe", "evt_dispute_2026_09_a", d(9, 27), EventKind::ChargebackCreated { amount: 7_499, fee: 1_500, reference: "Dispute dp_7731 (annual plan)".into() })), "cb");
        }
        tick(bk, d(m, 28));
        let clearing_now = bk.balance(bk.sys("clearing"), None, Some(d(m, 28)));
        let payout = if m == 11 { clearing_now * 70 / 100 } else { clearing_now };
        ok(bk.process_event(SYS, make_event("Stripe", &format!("evt_payout_2026_{m:02}"), d(m, 28), EventKind::PayoutCompleted { amount: payout, payout_ref: format!("po_2026{m:02}28") })), "payout");

        // Month-end routines.
        let me = d(m, 1).month_end();
        tick(bk, me);
        ok(bk.generate_recurring("sam", me), "recurring");
        let drafts: Vec<Id> = bk.entries.iter().filter(|e| e.status == JeStatus::Draft && matches!(e.source, Source::Recurring(_)) && e.txn_date <= me).map(|e| e.id).collect();
        for id in drafts {
            ok(bk.submit_entry("sam", id), "submit rec");
            if bk.entries[id as usize - 1].status == JeStatus::PendingApproval {
                ok(bk.approve_entry("jordan", id), "approve rec");
            }
            ok(bk.post_entry("sam", id), "post rec");
        }
        if m % 3 == 0 {
            let amt = 9_850 + 400 * mi;
            let (sav, inc) = (bk.sys("cash_savings"), bk.sys("interest_income"));
            ok(bk.post_system("system", NewEntry { date: me, description: "Savings interest (bank statement)".into(), source: Source::Manual, lines: vec![Line::dr(sav, amt, "Interest"), Line::cr(inc, amt, "Interest")], attachments: vec![] }), "interest");
        }
        if m <= 10 {
            ok(bk.run_revenue_recognition("sam", me), "rev rec");
            ok(bk.run_depreciation("sam", me), "dep");
        }
        // Close the previous month (first ten days of the next month in practice).
        if (2..=10).contains(&m) {
            tick(bk, d(m, 28));
            ok(bk.set_period_status("jordan", m - 1, PeriodStatus::Closed, "Month-end close complete"), "close");
        }
        if m == 8 {
            for p in 1..=6u32 {
                ok(bk.set_period_status("jordan", p, PeriodStatus::Locked, "First half reviewed by CPA"), "lock");
            }
        }
    }

    // ── November checking statement import (CSV), imported twice ──
    tick(bk, d(11, 30));
    ok(bk.set_period_status("jordan", 10, PeriodStatus::Closing, "October close in progress"), "closing");
    let nov_payout = bk.events.iter().find(|r| r.event.id == "evt_payout_2026_11").and_then(|r| r.journal_entries.first().copied()).map(|j| bk.entries[j as usize - 1].total_debits()).unwrap_or(0);
    let cloud_oct = bk.bills.iter().find(|x| x.vendor == v_cloud && x.bill_date == d(10, 3)).map(|x| x.total()).unwrap_or(0);
    let parcel_oct = bk.bills.iter().find(|x| x.vendor == v_parcel && x.bill_date == d(10, 25)).map(|x| x.total()).unwrap_or(0);
    let amt = |v: i64| super::money::fmt_amount(v, 2).replace(',', "");
    let csv = format!(
        "Date,Description,Amount,Reference\n2026-11-02,NORTHWIND CLOUD ACH,-{},NWC1102\n2026-11-10,HARBOR LENDER LOAN PMT,-700.00,HCL1110\n2026-11-14,PARCELPOINT LOGISTICS,-{},PPL1114\n2026-11-20,ACH PIXELFORGE STUDIO,-1000.00,PXF1120\n2026-11-28,STRIPE PAYOUT po_20261128,{},PO1128\n2026-11-30,PAYROLL PROVIDER DEBIT,-11000.00,PAY1130\n2026-11-29,MONTHLY SERVICE FEE,-15.00,FEE1129\n2026-11-30,INTEREST PAID,3.81,INT1130\n2026-11-24,MOBILE DEPOSIT UNKNOWN,45.00,DEP1124\n",
        amt(cloud_oct),
        amt(parcel_oct),
        amt(nov_payout)
    );
    let (lines, errs) = parse_csv_statement(&csv);
    ok(bk.import_statement("sam", f_check, "CSV", "first-harbor-nov-2026.csv", lines.clone(), errs.clone()), "import");
    ok(bk.import_statement("sam", f_check, "CSV", "first-harbor-nov-2026 (1).csv", lines, errs), "import again");
    let ids: Vec<Id> = bk.bank_txns.iter().map(|t| t.id).collect();
    for id in ids {
        if let Some(je) = bk.match_suggestions(id).first().copied() {
            ok(bk.match_bank_txn("sam", id, je), "match");
        }
    }
    if let Some(t) = bk.bank_txns.iter().find(|t| t.description.contains("UNKNOWN")).map(|t| t.id) {
        let susp = bk.sys("suspense");
        ok(bk.categorize_bank_txn("sam", t, vec![(susp, 4_500)], "Unidentified mobile deposit"), "suspense");
    }

    // ── documents (metadata only in the demo; no files) ──
    let nov_cloud_je = bk.bills.iter().find(|x| x.vendor_ref == "NWC-2026-11").and_then(|x| x.je);
    ok(bk.register_document("casey", "northwind-invoice-NWC-2026-11.pdf", 84_211, 0x11, "", "Vendor invoice", Some(v_cloud), None, nov_cloud_je, "Monthly hosting invoice"), "doc");
    ok(bk.register_document("sam", "first-harbor-statement-2026-10.pdf", 156_004, 0x12, "", "Bank statement", None, None, None, "October statement used for reconciliation"), "doc");
    ok(bk.register_document("riley", "maple-thread-check-2207.jpg", 402_118, 0x13, "", "Receipt", None, Some(c_maple), None, "Check image, waiting for deposit"), "doc");
    ok(bk.register_document("alex", "harborview-policy-2026.pdf", 230_877, 0x14, "", "Contract", Some(v_ins), None, None, "Annual policy schedule"), "doc");
    ok(bk.register_document("sam", "q3-sales-tax-workpapers.xlsx", 41_330, 0x15, "", "Tax document", None, None, None, "Workpapers handed to the tax preparer (not a filed return)"), "doc");

    // ── budget (re-forecast) & scenarios ──
    let bud = ok(bk.create_budget("morgan", "FY2026 Operating Budget", 2026, "Company", BudgetSource::Manual), "budget");
    let accts: Vec<(Id, AccountType, Class)> = bk.accounts.iter().filter(|a| matches!(a.atype, AccountType::Revenue | AccountType::Expense) && !a.is_header).map(|a| (a.id, a.atype, a.class)).collect();
    for (id, at, class) in accts {
        for mo in 0..11usize {
            let s = d(mo as u32 + 1, 1);
            let act = bk.natural_balance(id, Some(s), Some(s.month_end()));
            if act == 0 {
                continue;
            }
            let factor = if at == AccountType::Revenue && class == Class::Revenue { 108 } else { 94 };
            let target = act * factor / 100 / 1000 * 1000;
            ok(bk.set_budget_cell("morgan", bud, id, mo, target), "cell");
            if mo == 10 {
                ok(bk.set_budget_cell("morgan", bud, id, 11, target), "dec");
            }
        }
    }
    ok(bk.add_scenario("morgan", "Base case", 40_000, 20_000, 0, "Subscriptions keep current growth; costs grow slower."), "sc");
    ok(bk.add_scenario("morgan", "Conservative", 15_000, 10_000, 0, "Growth slows after the holiday season."), "sc");
    ok(bk.add_scenario("morgan", "Seed extension", 40_000, 35_000, 50_000_000, "Raise $500k in Q1; hire two engineers."), "sc");

    bk.notifications.iter_mut().for_each(|n| n.read = true);
    bk.release_clock();
    b
}

/// Seed clock only moves forward, so the audit trail stays in time order.
fn tick(b: &mut Books, date: Date) {
    let t = date.days() * 86_400 + 15 * 3600;
    let next = match b.clock {
        Some(c) if c >= t => c + 60,
        _ => t,
    };
    b.clock = Some(next);
}

struct Ctx {
    checking_gl: Id,
    card_gl: Id,
    f_check: Id,
    f_save: Id,
    f_card: Id,
    v_ins: Id,
    v_legal: Id,
    v_cpa: Id,
    v_pixel: Id,
    c_maple: Id,
    c_urban: Id,
    c_stitch: Id,
    c_north: Id,
}

fn invoice_for(bk: &mut Books, cust: Id, date: Date, desc: &str, qty: i64, price: i64, taxable: bool) -> Id {
    tick(bk, date);
    let rate = bk.tax_rates.iter().filter(|r| r.effective_from <= date && r.effective_to.is_none_or(|e| e >= date)).map(|r| r.id).next();
    let acct = bk.sys("rev_other");
    let terms = bk.customers[cust as usize - 1].terms_days;
    let id = ok(
        bk.create_invoice(
            "riley",
            InvoiceDraft {
                customer: cust,
                issue_date: date,
                terms_days: terms,
                lines: vec![InvoiceLine { description: desc.into(), qty, unit_price: price, account: acct, taxable }],
                discount: 0,
                tax_rate: if taxable { rate } else { None },
                memo: "Thank you for partnering with BooksCraft.".into(),
            },
        ),
        "inv",
    );
    ok(bk.finalize_invoice("riley", id), "finalize");
    id
}

fn invoice_at(bk: &Books, cust: Id, date: Date) -> Id {
    bk.invoices.iter().find(|i| i.customer == cust && i.issue_date == date).map(|i| i.id).expect("invoice")
}

fn bill_by_ref(bk: &Books, r: &str) -> Id {
    bk.bills.iter().find(|b| b.vendor_ref == r).map(|b| b.id).expect("bill")
}

fn simple_bill(bk: &mut Books, vendor: Id, r: &str, date: Date, desc: &str, key: &str, amount: i64) -> Id {
    tick(bk, date);
    let account = bk.sys(key);
    let id = ok(bk.create_bill("casey", BillDraft { vendor, vendor_ref: r.into(), bill_date: date, terms_days: None, lines: vec![BillLine { description: desc.into(), account, amount }], recurring_monthly: false }), "bill");
    ok(bk.submit_bill("casey", id), "submit bill");
    ok(bk.approve_bill("jordan", id), "approve bill");
    id
}

fn pay(bk: &mut Books, bill: Id, date: Date, amount: i64, from: Id) {
    tick(bk, date);
    ok(bk.pay_bill("sam", bill, date, amount, from), "pay bill");
}

/// One-off activity for a given month, in date order.
fn month_extras(bk: &mut Books, m: u32, c: &Ctx) {
    let chk = c.checking_gl;
    match m {
        1 => {
            tick(bk, d(1, 5));
            ok(bk.add_asset("sam", NewAsset { tag: "FA-001".into(), name: "Team laptops (6)".into(), category: "Computer hardware".into(), acquired: d(1, 5), cost: 1_200_000, salvage: 0, life_months: 36, method: DepMethod::StraightLine, tax_method: TaxDepMethod::Macrs5YearHalfYear, intangible: false, paid_from: Some(chk) }), "asset1");
            let (pay_exp, chk2) = (bk.sys("payroll"), chk);
            ok(bk.add_recurring("sam", "Payroll — monthly summary (until payroll integration)", 1, d(1, 30), vec![Line::dr(pay_exp, 1_100_000, "Salaries & employer taxes"), Line::cr(chk2, 1_100_000, "Payroll provider debit")]), "rec payroll");
        }
        2 => {
            tick(bk, d(2, 1));
            let prepaid = bk.sys("prepaid");
            let ins_bill = ok(bk.create_bill("casey", BillDraft { vendor: c.v_ins, vendor_ref: "POL-26-0441".into(), bill_date: d(2, 1), terms_days: Some(10), lines: vec![BillLine { description: "Annual business owner's policy (prepaid)".into(), account: prepaid, amount: 360_000 }], recurring_monthly: false }), "insbill");
            ok(bk.submit_bill("casey", ins_bill), "s");
            ok(bk.approve_bill("jordan", ins_bill), "a");
            let ins = bk.sys("insurance");
            ok(bk.add_recurring("sam", "Insurance amortization", 1, d(2, 28), vec![Line::dr(ins, 30_000, "Monthly share of annual policy"), Line::cr(prepaid, 30_000, "Prepaid insurance")]), "rec ins");
            let b = simple_bill(bk, c.v_pixel, "PXF-0226", d(2, 5), "Wardrobe photography & UI illustration", "contractors", 250_000);
            invoice_for(bk, c.c_maple, d(2, 10), "Featured brand placement — February", 1, 450_000, false);
            pay(bk, ins_bill, d(2, 10), 360_000, chk);
            pay(bk, b, d(2, 18), 250_000, chk);
        }
        3 => {
            tick(bk, d(3, 2));
            ok(bk.add_asset("sam", NewAsset { tag: "IA-001".into(), name: "Trademark & domain portfolio".into(), category: "Intangible".into(), acquired: d(3, 2), cost: 240_000, salvage: 0, life_months: 120, method: DepMethod::StraightLine, tax_method: TaxDepMethod::SameAsBook, intangible: true, paid_from: Some(chk) }), "asset2");
            let i1 = invoice_at(bk, c.c_maple, d(2, 10));
            tick(bk, d(3, 5));
            ok(bk.record_customer_payment("riley", c.c_maple, d(3, 5), 450_000, chk, "ACH 22019", vec![(i1, 450_000)]), "pay i1");
            tick(bk, d(3, 10));
            let loans = bk.sys("loans");
            let lid = ok(bk.create_draft("jordan", NewEntry { date: d(3, 10), description: "Equipment loan proceeds — Harbor Community Lender".into(), source: Source::Manual, lines: vec![Line::dr(chk, 2_000_000, "Loan proceeds"), Line::cr(loans, 2_000_000, "36-month term loan")], attachments: vec![] }), "loan");
            ok(bk.submit_entry("jordan", lid), "s");
            ok(bk.approve_entry("alex", lid), "a");
            ok(bk.post_entry("jordan", lid), "p");
            let int = bk.sys("interest_exp");
            ok(bk.add_recurring("sam", "Equipment loan payment", 1, d(4, 10), vec![Line::dr(loans, 60_000, "Principal"), Line::dr(int, 10_000, "Interest"), Line::cr(chk, 70_000, "Loan payment")]), "rec loan");
            simple_bill(bk, c.v_cpa, "LCG-Q1", d(3, 28), "Quarterly bookkeeping review Q1", "accounting_fees", 150_000);
        }
        4 => {
            simple_bill(bk, c.v_legal, "BL-04-77", d(4, 9), "Terms of service & privacy review", "legal", 180_000);
            let q = bill_by_ref(bk, "LCG-Q1");
            pay(bk, q, d(4, 10), 150_000, chk);
        }
        5 => {
            let l = bill_by_ref(bk, "BL-04-77");
            pay(bk, l, d(5, 2), 180_000, chk);
            let b = simple_bill(bk, c.v_pixel, "PXF-0526", d(5, 5), "Wardrobe photography & UI illustration", "contractors", 250_000);
            let i2 = invoice_for(bk, c.c_urban, d(5, 6), "Lookbook sponsorship", 4, 70_000, false);
            pay(bk, b, d(5, 18), 250_000, chk);
            tick(bk, d(5, 20));
            ok(bk.issue_credit_note("riley", i2, d(5, 20), 30_000, "One placement missed due to outage"), "cn");
        }
        6 => {
            let i2 = invoice_at(bk, c.c_urban, d(5, 6));
            tick(bk, d(6, 3));
            ok(bk.record_customer_payment("riley", c.c_urban, d(6, 3), 250_000, chk, "Check 1184", vec![(i2, 250_000)]), "pay i2");
            tick(bk, d(6, 12));
            let trav = ok(
                bk.submit_expense(
                    "sam",
                    ExpenseDraft { date: d(6, 11), vendor_name: "Coastline Hotels".into(), category: bk.sys("travel"), amount: 41_260, tax: 2_160, paid_from: None, employee: Some("sam".into()), department: "Finance".into(), project: "Investor meetings".into(), description: "Two nights, investor meetings".into(), receipt: None, mileage_miles: None },
                    false,
                ),
                "trav",
            );
            tick(bk, d(6, 13));
            ok(bk.approve_expense("jordan", trav), "approve trav");
            tick(bk, d(6, 20));
            ok(bk.reimburse_expense("sam", trav, d(6, 20), chk), "reimb");
            tick(bk, d(6, 15));
            ok(bk.add_asset("sam", NewAsset { tag: "FA-002".into(), name: "Photo studio lighting & camera kit".into(), category: "Equipment".into(), acquired: d(6, 15), cost: 640_000, salvage: 40_000, life_months: 60, method: DepMethod::DecliningBalance(200), tax_method: TaxDepMethod::Section179, intangible: false, paid_from: Some(c.card_gl) }), "asset3");
            simple_bill(bk, c.v_cpa, "LCG-Q2", d(6, 28), "Quarterly bookkeeping review Q2", "accounting_fees", 150_000);
            tick(bk, d(6, 30));
            let (rnd, sw) = (bk.sys("rnd"), bk.sys("software"));
            let wrong = ok(bk.create_draft("sam", NewEntry { date: d(6, 30), description: "Reclass Q2 tooling to R&D".into(), source: Source::Manual, lines: vec![Line::dr(rnd, 56_700, "Prototype tooling"), Line::cr(sw, 56_700, "Reclass")], attachments: vec![] }), "wrong");
            ok(bk.submit_entry("sam", wrong), "s");
            ok(bk.post_entry("sam", wrong), "p");
        }
        7 => {
            tick(bk, d(7, 2));
            let wrong = bk.entries.iter().find(|e| e.description == "Reclass Q2 tooling to R&D").map(|e| e.id).unwrap();
            ok(bk.reverse_entry("jordan", wrong, d(6, 30), "Posted to wrong amount — only design tools should move"), "reverse");
            let (rnd, sw) = (bk.sys("rnd"), bk.sys("software"));
            let right = ok(bk.create_draft("sam", NewEntry { date: d(6, 30), description: "Reclass Q2 design tooling to R&D (replacement)".into(), source: Source::Manual, lines: vec![Line::dr(rnd, 37_800, "Prototype design tools"), Line::cr(sw, 37_800, "Reclass")], attachments: vec![] }), "right");
            ok(bk.submit_entry("sam", right), "s");
            ok(bk.post_entry("sam", right), "p");
            invoice_for(bk, c.c_maple, d(7, 8), "Featured brand placement — July", 1, 450_000, false);
            let q = bill_by_ref(bk, "LCG-Q2");
            pay(bk, q, d(7, 10), 150_000, chk);
            tick(bk, d(7, 15));
            ok(bk.transfer("jordan", c.f_save, c.f_check, d(7, 15), 2_000_000, "Top up operating account"), "xfer");
        }
        8 => {
            let i3 = invoice_at(bk, c.c_maple, d(7, 8));
            tick(bk, d(8, 4));
            ok(bk.record_customer_payment("riley", c.c_maple, d(8, 4), 450_000, chk, "ACH 23511", vec![(i3, 450_000)]), "pay i3");
            let b = simple_bill(bk, c.v_pixel, "PXF-0826", d(8, 5), "Wardrobe photography & UI illustration", "contractors", 275_000);
            tick(bk, d(8, 14));
            ok(bk.process_event(SYS, make_event("BooksCraft Subscriptions", "evt_sub_refund_2026_08_cus_5521", d(8, 14), EventKind::SubscriptionRefunded { amount: 7_499, customer_ref: "Annual plans Aug 2026 (12)".into() })), "sub refund");
            pay(bk, b, d(8, 18), 275_000, chk);
        }
        9 => {
            invoice_for(bk, c.c_urban, d(9, 1), "Holiday capsule co-marketing", 1, 320_000, false);
            simple_bill(bk, c.v_legal, "BL-09-77", d(9, 9), "Trademark opposition response", "legal", 320_000);
            simple_bill(bk, c.v_cpa, "LCG-Q3", d(9, 28), "Quarterly bookkeeping review Q3", "accounting_fees", 150_000);
        }
        10 => {
            let q = bill_by_ref(bk, "LCG-Q3");
            pay(bk, q, d(10, 10), 150_000, chk);
            invoice_for(bk, c.c_maple, d(10, 15), "Styling event & placement bundle", 2, 300_000, true);
        }
        11 => {
            let b = simple_bill(bk, c.v_pixel, "PXF-1126", d(11, 5), "Wardrobe photography & UI illustration", "contractors", 275_000);
            // Reconcile October statements.
            tick(bk, d(11, 6));
            for fin in [c.f_check, c.f_save, c.f_card] {
                let when = d(10, 31);
                let lines = bk.uncleared_book_lines(fin, when);
                let cleared: Vec<(Id, usize)> = lines.iter().map(|l| (l.je, l.line)).collect();
                let gl_id = bk.fin_accounts[fin as usize - 1].gl_account;
                let bal = bk.balance(gl_id, None, Some(when));
                ok(bk.complete_reconciliation("sam", fin, when, bal, cleared, None), "recon");
            }
            let i5 = invoice_at(bk, c.c_maple, d(10, 15));
            tick(bk, d(11, 18));
            let uf = bk.sys("undeposited");
            ok(bk.record_customer_payment("riley", c.c_maple, d(11, 18), 300_000, uf, "Check 2207 (to deposit)", vec![(i5, 300_000)]), "pay i5");
            pay(bk, b, d(11, 20), 100_000, chk);
            ok(bk.schedule_bill_payment("casey", b, Some(d(12, 4))), "sched");
            invoice_for(bk, c.c_stitch, d(11, 20), "Creator collaboration fee", 1, 195_000, true);
            tick(bk, d(11, 21));
            let miles = 84;
            let travel = bk.sys("travel");
            ok(bk.submit_expense("riley", ExpenseDraft { date: d(11, 19), vendor_name: "Mileage — partner visits".into(), category: travel, amount: miles * 70, tax: 0, paid_from: None, employee: Some("riley".into()), department: "Partnerships".into(), project: "Holiday capsule".into(), description: format!("{miles} miles at $0.70"), receipt: None, mileage_miles: Some(miles) }, false), "mileage");
            tick(bk, d(11, 22));
            let sw = bk.sys("software");
            ok(bk.submit_expense("casey", ExpenseDraft { date: d(11, 8), vendor_name: "Figment Design Suite".into(), category: sw, amount: 18_900, tax: 0, paid_from: Some(c.card_gl), employee: None, department: "Product".into(), project: String::new(), description: "Design tools (same receipt uploaded twice?)".into(), receipt: None, mileage_miles: None }, true), "dup");
            tick(bk, d(11, 24));
            let fees = bk.sys("accounting_fees");
            let q4 = ok(bk.create_bill("casey", BillDraft { vendor: c.v_cpa, vendor_ref: "LCG-YE-PREP".into(), bill_date: d(11, 24), terms_days: None, lines: vec![BillLine { description: "Year-end planning & tax provision prep".into(), account: fees, amount: 225_000 }], recurring_monthly: false }), "cpa q4");
            ok(bk.submit_bill("casey", q4), "s");
            tick(bk, d(11, 25));
            ok(bk.add_review_request("taylor", "Confirm principal vs agent treatment for Shop orders", "Shop gross sales are booked as revenue (principal). Please document the policy memo before year-end.", None), "review");
            tick(bk, d(11, 26));
            let other = bk.sys("rev_other");
            let big = ok(bk.create_invoice("riley", InvoiceDraft { customer: c.c_north, issue_date: d(11, 26), terms_days: 45, lines: vec![InvoiceLine { description: "Annual brand partnership 2027".into(), qty: 1, unit_price: 3_000_000, account: other, taxable: false }], discount: 150_000, tax_rate: None, memo: "Includes 5% early-commitment discount.".into() }), "big");
            ok(bk.finalize_invoice("riley", big), "big final");
            tick(bk, d(11, 28));
            ok(bk.create_invoice("riley", InvoiceDraft { customer: c.c_north, issue_date: d(11, 28), terms_days: 45, lines: vec![InvoiceLine { description: "Pop-up event booth (draft)".into(), qty: 1, unit_price: 85_000, account: other, taxable: true }], discount: 0, tax_rate: Some(2), memo: String::new() }), "draft inv");
            // The blueprint's own example: one $74.99 annual subscription, deferred —
            // delivered twice by the integration; the second delivery must not post again.
            tick(bk, d(11, 29));
            for _ in 0..2 {
                ok(bk.process_event(SYS, make_event("BooksCraft Subscriptions", "evt_annual_cus_8841", d(11, 29), EventKind::SubscriptionPaymentSucceeded { plan: Plan::Annual, amount: 7_499, service_start: d(11, 29), customer_ref: "cus_8841 annual".into() })), "example");
            }
            let (con, acc, off, oth) = (bk.sys("contractors"), bk.sys("accrued"), bk.sys("office"), bk.sys("other_opex"));
            let accr = ok(bk.create_draft("sam", NewEntry { date: d(11, 30), description: "Accrue November contractor hours not yet billed".into(), source: Source::Manual, lines: vec![Line::dr(con, 1_250_000, "Estimate from timesheets"), Line::cr(acc, 1_250_000, "Accrual")], attachments: vec![] }), "accr");
            ok(bk.submit_entry("sam", accr), "submit accr");
            ok(bk.create_draft("sam", NewEntry { date: d(11, 30), description: "Office snacks reclass (draft — check receipts)".into(), source: Source::Manual, lines: vec![Line::dr(off, 4_250, ""), Line::cr(oth, 4_000, "")], attachments: vec![] }), "draft");
        }
        _ => {}
    }
}
