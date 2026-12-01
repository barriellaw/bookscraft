//! Operational bookkeeping: receivables, payables and expenses.
//! Every finalized document posts through the engine and keeps a link to its entry.

use super::books::{AcctError, Books, R};
use super::date::Date;
use super::model::*;
use super::money::{apply_rate_ppm, mul_div, usd, Minor};

#[derive(Clone, Debug)]
pub struct InvoiceDraft {
    pub customer: Id,
    pub issue_date: Date,
    pub terms_days: i64,
    pub lines: Vec<InvoiceLine>,
    pub discount: Minor,
    pub tax_rate: Option<Id>,
    pub memo: String,
}

#[derive(Clone, Debug)]
pub struct BillDraft {
    pub vendor: Id,
    pub vendor_ref: String,
    pub bill_date: Date,
    pub terms_days: Option<i64>,
    pub lines: Vec<BillLine>,
    pub recurring_monthly: bool,
}

#[derive(Clone, Debug)]
pub struct ExpenseDraft {
    pub date: Date,
    pub vendor_name: String,
    pub category: Id,
    pub amount: Minor,
    pub tax: Minor,
    pub paid_from: Option<Id>,
    pub employee: Option<String>,
    pub department: String,
    pub project: String,
    pub description: String,
    pub receipt: Option<Id>,
    pub mileage_miles: Option<i64>,
}

impl Books {
    // ═══════════════ customers & invoices ═══════════════

    pub fn add_customer(&mut self, actor: &str, name: &str, email: &str, terms_days: i64, tax_exempt: bool) -> R<Id> {
        self.require(actor, perm::INVOICES_MANAGE)?;
        if name.trim().is_empty() {
            return Err(AcctError::Validation("Customer name is required.".into()));
        }
        let id = self.customers.len() as Id + 1;
        self.customers.push(Customer {
            id,
            name: name.trim().into(),
            email: email.trim().into(),
            terms_days,
            tax_exempt,
            active: true,
            notes: String::new(),
        });
        self.log(actor, "customer.create", "customer", &id.to_string(), "", name, "", None);
        Ok(id)
    }

    pub fn tax_rate_ppm(&self, rate: Option<Id>) -> i64 {
        rate.and_then(|r| self.tax_rates.get(r as usize - 1)).map(|r| r.rate_ppm).unwrap_or(0)
    }

    fn compute_invoice_tax(&self, lines: &[InvoiceLine], discount: Minor, rate: Option<Id>, exempt: bool) -> Minor {
        if exempt {
            return 0;
        }
        let subtotal: Minor = lines.iter().map(|l| l.qty * l.unit_price).sum();
        let taxable: Minor = lines.iter().filter(|l| l.taxable).map(|l| l.qty * l.unit_price).sum();
        if subtotal == 0 {
            return 0;
        }
        // Discount is spread pro-rata over taxable and non-taxable lines.
        let taxable_discount = mul_div(discount, taxable, subtotal);
        apply_rate_ppm(taxable - taxable_discount, self.tax_rate_ppm(rate))
    }

    pub fn create_invoice(&mut self, actor: &str, d: InvoiceDraft) -> R<Id> {
        self.require(actor, perm::INVOICES_MANAGE)?;
        let cust = self.customers.get(d.customer as usize - 1).ok_or(AcctError::NotFound("Customer".into()))?.clone();
        if d.lines.is_empty() {
            return Err(AcctError::Validation("Add at least one line item.".into()));
        }
        for l in &d.lines {
            if l.qty <= 0 || l.unit_price < 0 {
                return Err(AcctError::Validation("Quantities must be positive and prices not negative.".into()));
            }
            let a = self.account(l.account).ok_or(AcctError::NotFound("Revenue account".into()))?;
            if !matches!(a.atype, AccountType::Revenue) {
                return Err(AcctError::Validation(format!("{} is not a revenue account.", a.name)));
            }
        }
        let subtotal: Minor = d.lines.iter().map(|l| l.qty * l.unit_price).sum();
        if d.discount < 0 || d.discount > subtotal {
            return Err(AcctError::Validation("Discount must be between zero and the subtotal.".into()));
        }
        let tax = self.compute_invoice_tax(&d.lines, d.discount, d.tax_rate, cust.tax_exempt);
        self.counters.invoice += 1;
        let number = format!("{}{}", self.settings.invoice_prefix, 1000 + self.counters.invoice);
        let id = self.invoices.len() as Id + 1;
        self.invoices.push(Invoice {
            id,
            number: number.clone(),
            customer: d.customer,
            issue_date: d.issue_date,
            due_date: d.issue_date.add_days(d.terms_days),
            lines: d.lines,
            discount: d.discount,
            tax_rate: d.tax_rate,
            tax,
            memo: d.memo,
            status: InvoiceStatus::Draft,
            je: None,
            created_by: actor.into(),
            approved_by: None,
            attachments: vec![],
            written_off: 0,
        });
        self.log(actor, "invoice.create", "invoice", &number, "", &format!("Draft for {}", cust.name), "", None);
        Ok(id)
    }

    pub fn invoice_paid(&self, id: Id) -> Minor {
        self.customer_payments
            .iter()
            .flat_map(|p| p.allocations.iter())
            .filter(|(i, _)| *i == id)
            .map(|(_, a)| *a)
            .sum()
    }

    pub fn invoice_credited(&self, id: Id) -> Minor {
        self.credit_notes.iter().filter(|c| c.invoice == Some(id)).map(|c| c.amount).sum()
    }

    pub fn invoice_balance(&self, inv: &Invoice) -> Minor {
        if matches!(inv.status, InvoiceStatus::Draft | InvoiceStatus::PendingApproval | InvoiceStatus::Cancelled) {
            return 0;
        }
        inv.total() - self.invoice_paid(inv.id) - self.invoice_credited(inv.id) - inv.written_off
    }

    /// Status as of a date (Paid / Partially Paid / Overdue are derived, never stored).
    pub fn invoice_status(&self, inv: &Invoice, as_of: Date) -> InvoiceStatus {
        match inv.status {
            InvoiceStatus::Sent | InvoiceStatus::PartiallyPaid | InvoiceStatus::Paid | InvoiceStatus::Overdue => {
                let bal = self.invoice_balance(inv);
                if bal <= 0 {
                    InvoiceStatus::Paid
                } else if as_of > inv.due_date {
                    InvoiceStatus::Overdue
                } else if bal < inv.total() {
                    InvoiceStatus::PartiallyPaid
                } else {
                    InvoiceStatus::Sent
                }
            }
            s => s,
        }
    }

    /// Finalize: above the approval threshold it waits for approval, otherwise it is sent and posted.
    pub fn finalize_invoice(&mut self, actor: &str, id: Id) -> R<InvoiceStatus> {
        self.require(actor, perm::INVOICES_MANAGE)?;
        let inv = self.invoices.get(id as usize - 1).ok_or(AcctError::NotFound("Invoice".into()))?.clone();
        if inv.status != InvoiceStatus::Draft {
            return Err(AcctError::InvalidState("Only draft invoices can be finalized.".into()));
        }
        if inv.total() >= self.settings.invoice_approval_threshold {
            self.invoices[id as usize - 1].status = InvoiceStatus::PendingApproval;
            self.notify(Some(Role::FinanceAdmin), format!("Invoice {} ({}) needs approval", inv.number, usd(inv.total())));
            self.log(actor, "invoice.submit", "invoice", &inv.number, "Draft", "Pending Approval", "", None);
            return Ok(InvoiceStatus::PendingApproval);
        }
        self.post_invoice(actor, id)?;
        Ok(InvoiceStatus::Sent)
    }

    pub fn approve_invoice(&mut self, actor: &str, id: Id) -> R<()> {
        self.require(actor, perm::JOURNAL_APPROVE)?;
        let inv = self.invoices.get(id as usize - 1).ok_or(AcctError::NotFound("Invoice".into()))?.clone();
        if inv.status != InvoiceStatus::PendingApproval {
            return Err(AcctError::InvalidState("This invoice isn't waiting for approval.".into()));
        }
        if self.settings.separation_of_duties && inv.created_by == actor {
            return Err(AcctError::SelfApproval);
        }
        self.invoices[id as usize - 1].approved_by = Some(actor.into());
        self.post_invoice(actor, id)
    }

    fn post_invoice(&mut self, actor: &str, id: Id) -> R<()> {
        let inv = self.invoices[id as usize - 1].clone();
        let cust = self.customers[inv.customer as usize - 1].clone();
        let ar = self.sys("ar");
        let mut lines = vec![Line::dr(ar, inv.total(), &format!("{} {}", inv.number, cust.name))];
        if inv.discount > 0 {
            lines.push(Line::dr(self.sys("discounts"), inv.discount, "Invoice discount"));
        }
        // Group revenue by account.
        let mut by_acct: Vec<(Id, Minor)> = vec![];
        for l in &inv.lines {
            let amt = l.qty * l.unit_price;
            match by_acct.iter_mut().find(|(a, _)| *a == l.account) {
                Some(x) => x.1 += amt,
                None => by_acct.push((l.account, amt)),
            }
        }
        for (a, amt) in by_acct {
            if amt > 0 {
                lines.push(Line::cr(a, amt, &inv.number));
            }
        }
        if inv.tax > 0 {
            lines.push(Line::cr(self.sys("sales_tax"), inv.tax, "Sales tax collected"));
        }
        let je = self.post_system(
            actor,
            NewEntry {
                date: inv.issue_date,
                description: format!("Invoice {} — {}", inv.number, cust.name),
                source: Source::Invoice(id),
                lines,
                attachments: inv.attachments.clone(),
            },
        )?;
        let i = &mut self.invoices[id as usize - 1];
        i.status = InvoiceStatus::Sent;
        i.je = Some(je);
        let juris = inv.tax_rate.and_then(|r| self.tax_rates.get(r as usize - 1)).map(|r| r.jurisdiction);
        let taxable = inv.lines.iter().filter(|l| l.taxable).map(|l| l.qty * l.unit_price).sum::<Minor>();
        let dir = if cust.tax_exempt {
            TaxDirection::Exempt
        } else if inv.tax > 0 {
            TaxDirection::CollectedFromCustomer
        } else {
            TaxDirection::NonTaxable
        };
        self.record_tax_txn(inv.issue_date, dir, juris, inv.tax_rate, taxable, inv.tax, &inv.number, Some(je));
        self.log(actor, "invoice.finalize", "invoice", &inv.number, "Draft", "Sent", "", Some(je));
        Ok(())
    }

    /// Record a payment and allocate it to invoices. Any unallocated part stays as customer credit.
    pub fn record_customer_payment(
        &mut self,
        actor: &str,
        customer: Id,
        date: Date,
        amount: Minor,
        deposit_account: Id,
        reference: &str,
        allocations: Vec<(Id, Minor)>,
    ) -> R<Id> {
        self.require(actor, perm::INVOICES_MANAGE)?;
        if amount <= 0 {
            return Err(AcctError::Validation("Payment amount must be positive.".into()));
        }
        let alloc_total: Minor = allocations.iter().map(|(_, a)| *a).sum();
        if alloc_total > amount {
            return Err(AcctError::Validation("Allocations exceed the payment amount.".into()));
        }
        for (inv_id, a) in &allocations {
            let inv = self.invoices.get(*inv_id as usize - 1).ok_or(AcctError::NotFound("Invoice".into()))?;
            if inv.customer != customer {
                return Err(AcctError::Validation(format!("{} belongs to another customer.", inv.number)));
            }
            if *a <= 0 || *a > self.invoice_balance(inv) {
                return Err(AcctError::Validation(format!(
                    "{}: allocation must be positive and at most the open balance {}.",
                    inv.number,
                    usd(self.invoice_balance(inv))
                )));
            }
        }
        let cust = self.customers.get(customer as usize - 1).ok_or(AcctError::NotFound("Customer".into()))?.clone();
        let id = self.customer_payments.len() as Id + 1;
        let je = self.post_system(
            actor,
            NewEntry {
                date,
                description: format!("Payment from {} {}", cust.name, reference),
                source: Source::CustomerPayment(id),
                lines: vec![Line::dr(deposit_account, amount, reference), Line::cr(self.sys("ar"), amount, &cust.name)],
                attachments: vec![],
            },
        )?;
        self.customer_payments.push(CustomerPayment {
            id,
            customer,
            date,
            amount,
            deposit_account,
            reference: reference.into(),
            allocations: allocations.clone(),
            je,
            deposited_je: None,
        });
        let alloc_txt: Vec<String> =
            allocations.iter().map(|(i, a)| format!("{} {}", self.invoices[*i as usize - 1].number, usd(*a))).collect();
        self.log(actor, "payment.record", "customer_payment", &id.to_string(), "", &format!("{} → {}", usd(amount), alloc_txt.join(", ")), "", Some(je));
        Ok(id)
    }

    pub fn issue_credit_note(&mut self, actor: &str, invoice: Id, date: Date, amount: Minor, reason: &str) -> R<Id> {
        self.require(actor, perm::INVOICES_MANAGE)?;
        let inv = self.invoices.get(invoice as usize - 1).ok_or(AcctError::NotFound("Invoice".into()))?.clone();
        if amount <= 0 || amount > self.invoice_balance(&inv) {
            return Err(AcctError::Validation("A credit note must be positive and no more than the open balance.".into()));
        }
        let id = self.credit_notes.len() as Id + 1;
        self.counters.credit_note += 1;
        let number = format!("{}{:04}", self.settings.credit_note_prefix, self.counters.credit_note);
        let je = self.post_system(
            actor,
            NewEntry {
                date,
                description: format!("Credit note {number} on {}: {reason}", inv.number),
                source: Source::CreditNote(id),
                lines: vec![Line::dr(self.sys("refunds"), amount, reason), Line::cr(self.sys("ar"), amount, &inv.number)],
                attachments: vec![],
            },
        )?;
        self.credit_notes.push(CreditNote {
            id,
            number: number.clone(),
            customer: inv.customer,
            invoice: Some(invoice),
            date,
            amount,
            reason: reason.into(),
            je,
        });
        self.log(actor, "credit_note.issue", "credit_note", &number, "", &usd(amount), reason, Some(je));
        Ok(id)
    }

    pub fn write_off_invoice(&mut self, actor: &str, invoice: Id, date: Date, reason: &str) -> R<Id> {
        self.require(actor, perm::JOURNAL_APPROVE)?;
        let inv = self.invoices.get(invoice as usize - 1).ok_or(AcctError::NotFound("Invoice".into()))?.clone();
        let bal = self.invoice_balance(&inv);
        if bal <= 0 {
            return Err(AcctError::InvalidState("Nothing left to write off.".into()));
        }
        let je = self.post_system(
            actor,
            NewEntry {
                date,
                description: format!("Write-off of {}: {reason}", inv.number),
                source: Source::InvoiceWriteOff(invoice),
                lines: vec![Line::dr(self.sys("bad_debt"), bal, reason), Line::cr(self.sys("ar"), bal, &inv.number)],
                attachments: vec![],
            },
        )?;
        let i = &mut self.invoices[invoice as usize - 1];
        i.written_off += bal;
        i.status = InvoiceStatus::WrittenOff;
        self.log(actor, "invoice.write_off", "invoice", &inv.number, "Open", "Written Off", reason, Some(je));
        Ok(je)
    }

    /// Cancel: drafts simply cancel; sent invoices without payments are reversed.
    pub fn cancel_invoice(&mut self, actor: &str, invoice: Id, date: Date, reason: &str) -> R<()> {
        self.require(actor, perm::INVOICES_MANAGE)?;
        let inv = self.invoices.get(invoice as usize - 1).ok_or(AcctError::NotFound("Invoice".into()))?.clone();
        if self.invoice_paid(invoice) > 0 || self.invoice_credited(invoice) > 0 {
            return Err(AcctError::InvalidState("This invoice has payments or credits; issue a credit note instead.".into()));
        }
        if matches!(inv.status, InvoiceStatus::Cancelled | InvoiceStatus::WrittenOff) {
            return Err(AcctError::InvalidState("Already closed.".into()));
        }
        if let Some(je) = inv.je {
            self.reverse_internal(actor, je, date.max(inv.issue_date), &format!("Invoice {} cancelled: {reason}", inv.number))?;
        }
        self.invoices[invoice as usize - 1].status = InvoiceStatus::Cancelled;
        self.log(actor, "invoice.cancel", "invoice", &inv.number, inv.status.name(), "Cancelled", reason, inv.je);
        Ok(())
    }

    pub fn customer_balance(&self, customer: Id) -> Minor {
        let invoiced: Minor =
            self.invoices.iter().filter(|i| i.customer == customer).map(|i| self.invoice_balance(i)).sum();
        let unapplied: Minor = self
            .customer_payments
            .iter()
            .filter(|p| p.customer == customer)
            .map(|p| p.amount - p.allocations.iter().map(|(_, a)| a).sum::<Minor>())
            .sum();
        invoiced - unapplied
    }

    // ═══════════════ vendors & bills ═══════════════

    pub fn add_vendor(&mut self, actor: &str, name: &str, email: &str, tax_id_masked: &str, is_1099: bool, terms: i64, default_account: Id) -> R<Id> {
        self.require(actor, perm::BILLS_MANAGE)?;
        if name.trim().is_empty() {
            return Err(AcctError::Validation("Vendor name is required.".into()));
        }
        if self.vendors.iter().any(|v| v.name.eq_ignore_ascii_case(name.trim())) {
            return Err(AcctError::Duplicate(format!("a vendor named {name} already exists")));
        }
        let id = self.vendors.len() as Id + 1;
        self.vendors.push(Vendor {
            id,
            name: name.trim().into(),
            email: email.into(),
            tax_id_masked: tax_id_masked.into(),
            is_1099,
            terms_days: terms,
            default_account,
            active: true,
        });
        self.log(actor, "vendor.create", "vendor", &id.to_string(), "", name, "", None);
        Ok(id)
    }

    pub fn create_bill(&mut self, actor: &str, d: BillDraft) -> R<Id> {
        self.require(actor, perm::BILLS_MANAGE)?;
        let v = self.vendors.get(d.vendor as usize - 1).ok_or(AcctError::NotFound("Vendor".into()))?.clone();
        if d.lines.is_empty() || d.lines.iter().any(|l| l.amount <= 0) {
            return Err(AcctError::Validation("Bill lines need positive amounts.".into()));
        }
        if !d.vendor_ref.trim().is_empty()
            && self.bills.iter().any(|b| b.vendor == d.vendor && b.vendor_ref == d.vendor_ref && b.status != BillStatus::Cancelled)
        {
            return Err(AcctError::Duplicate(format!("{} already has a bill with reference {}", v.name, d.vendor_ref)));
        }
        self.counters.bill += 1;
        let number = format!("{}{:04}", self.settings.bill_prefix, self.counters.bill);
        let id = self.bills.len() as Id + 1;
        self.bills.push(Bill {
            id,
            number: number.clone(),
            vendor_ref: d.vendor_ref,
            vendor: d.vendor,
            bill_date: d.bill_date,
            due_date: d.bill_date.add_days(d.terms_days.unwrap_or(v.terms_days)),
            lines: d.lines,
            status: BillStatus::Draft,
            je: None,
            created_by: actor.into(),
            approved_by: None,
            scheduled_payment: None,
            attachments: vec![],
            recurring_monthly: d.recurring_monthly,
        });
        self.log(actor, "bill.create", "vendor_bill", &number, "", &format!("Draft from {}", v.name), "", None);
        Ok(id)
    }

    pub fn submit_bill(&mut self, actor: &str, id: Id) -> R<()> {
        self.require(actor, perm::BILLS_MANAGE)?;
        let b = self.bills.get_mut(id as usize - 1).ok_or(AcctError::NotFound("Bill".into()))?;
        if b.status != BillStatus::Draft {
            return Err(AcctError::InvalidState("Only draft bills can be submitted.".into()));
        }
        b.status = BillStatus::PendingApproval;
        let (num, total) = (b.number.clone(), b.total());
        self.notify(Some(Role::FinanceAdmin), format!("Bill {num} ({}) needs approval before payment", usd(total)));
        self.log(actor, "bill.submit", "vendor_bill", &num, "Draft", "Pending Approval", "", None);
        Ok(())
    }

    /// Approval posts the bill: Dr expense lines / Cr Accounts Payable.
    pub fn approve_bill(&mut self, actor: &str, id: Id) -> R<Id> {
        self.require(actor, perm::BILLS_APPROVE)?;
        let b = self.bills.get(id as usize - 1).ok_or(AcctError::NotFound("Bill".into()))?.clone();
        if b.status != BillStatus::PendingApproval {
            return Err(AcctError::InvalidState("This bill isn't waiting for approval.".into()));
        }
        if self.settings.separation_of_duties && b.created_by == actor {
            return Err(AcctError::SelfApproval);
        }
        let v = self.vendors[b.vendor as usize - 1].clone();
        let mut lines: Vec<Line> = b.lines.iter().map(|l| Line::dr(l.account, l.amount, &l.description)).collect();
        lines.push(Line::cr(self.sys("ap"), b.total(), &format!("{} {}", v.name, b.vendor_ref)));
        let je = self.post_system(
            actor,
            NewEntry {
                date: b.bill_date,
                description: format!("Bill {} — {} {}", b.number, v.name, b.vendor_ref),
                source: Source::Bill(id),
                lines,
                attachments: b.attachments.clone(),
            },
        )?;
        let bm = &mut self.bills[id as usize - 1];
        bm.status = BillStatus::Approved;
        bm.approved_by = Some(actor.into());
        bm.je = Some(je);
        self.log(actor, "bill.approve", "vendor_bill", &b.number, "Pending Approval", "Approved", "", Some(je));
        Ok(je)
    }

    pub fn bill_paid(&self, id: Id) -> Minor {
        self.vendor_payments.iter().filter(|p| p.bill == id).map(|p| p.amount).sum::<Minor>()
            + self.vendor_credits.iter().filter(|c| c.bill == Some(id)).map(|c| c.amount).sum::<Minor>()
    }

    pub fn bill_balance(&self, b: &Bill) -> Minor {
        if matches!(b.status, BillStatus::Draft | BillStatus::PendingApproval | BillStatus::Cancelled) {
            return 0;
        }
        b.total() - self.bill_paid(b.id)
    }

    pub fn bill_status(&self, b: &Bill, as_of: Date) -> BillStatus {
        match b.status {
            BillStatus::Approved | BillStatus::PartiallyPaid | BillStatus::Paid | BillStatus::Overdue => {
                let bal = self.bill_balance(b);
                if bal <= 0 {
                    BillStatus::Paid
                } else if as_of > b.due_date {
                    BillStatus::Overdue
                } else if bal < b.total() {
                    BillStatus::PartiallyPaid
                } else {
                    BillStatus::Approved
                }
            }
            s => s,
        }
    }

    pub fn pay_bill(&mut self, actor: &str, id: Id, date: Date, amount: Minor, from_account: Id) -> R<Id> {
        self.require(actor, perm::BILLS_MANAGE)?;
        let b = self.bills.get(id as usize - 1).ok_or(AcctError::NotFound("Bill".into()))?.clone();
        if !matches!(self.bill_status(&b, date), BillStatus::Approved | BillStatus::PartiallyPaid | BillStatus::Overdue) {
            return Err(AcctError::InvalidState("Bills must be approved (and unpaid) before payment.".into()));
        }
        let bal = self.bill_balance(&b);
        if amount <= 0 || amount > bal {
            return Err(AcctError::Validation(format!("Payment must be positive and at most {}.", usd(bal))));
        }
        let v = self.vendors[b.vendor as usize - 1].clone();
        let pid = self.vendor_payments.len() as Id + 1;
        let je = self.post_system(
            actor,
            NewEntry {
                date,
                description: format!("Payment to {} for {}", v.name, b.number),
                source: Source::VendorPayment(pid),
                lines: vec![Line::dr(self.sys("ap"), amount, &b.number), Line::cr(from_account, amount, &v.name)],
                attachments: vec![],
            },
        )?;
        self.vendor_payments.push(VendorPayment { id: pid, vendor: b.vendor, bill: id, date, amount, from_account, je });
        self.log(actor, "payment.vendor", "vendor_payment", &pid.to_string(), "", &format!("{} to {}", usd(amount), v.name), "", Some(je));
        Ok(pid)
    }

    pub fn schedule_bill_payment(&mut self, actor: &str, id: Id, date: Option<Date>) -> R<()> {
        self.require(actor, perm::BILLS_MANAGE)?;
        let b = self.bills.get_mut(id as usize - 1).ok_or(AcctError::NotFound("Bill".into()))?;
        let before = format!("{:?}", b.scheduled_payment);
        b.scheduled_payment = date;
        let num = b.number.clone();
        self.log(actor, "bill.schedule", "vendor_bill", &num, &before, &format!("{date:?}"), "", None);
        Ok(())
    }

    pub fn vendor_credit(&mut self, actor: &str, bill: Id, date: Date, amount: Minor, reason: &str) -> R<Id> {
        self.require(actor, perm::BILLS_MANAGE)?;
        let b = self.bills.get(bill as usize - 1).ok_or(AcctError::NotFound("Bill".into()))?.clone();
        if amount <= 0 || amount > self.bill_balance(&b) {
            return Err(AcctError::Validation("Credit must be positive and at most the open balance.".into()));
        }
        let account = b.lines[0].account;
        let id = self.vendor_credits.len() as Id + 1;
        let je = self.post_system(
            actor,
            NewEntry {
                date,
                description: format!("Vendor credit on {}: {reason}", b.number),
                source: Source::VendorCredit(id),
                lines: vec![Line::dr(self.sys("ap"), amount, &b.number), Line::cr(account, amount, reason)],
                attachments: vec![],
            },
        )?;
        self.vendor_credits.push(VendorCredit { id, vendor: b.vendor, bill: Some(bill), date, amount, account, reason: reason.into(), je });
        self.log(actor, "vendor_credit.create", "vendor_credit", &id.to_string(), "", &usd(amount), reason, Some(je));
        Ok(id)
    }

    pub fn cancel_bill(&mut self, actor: &str, id: Id, date: Date, reason: &str) -> R<()> {
        self.require(actor, perm::BILLS_MANAGE)?;
        let b = self.bills.get(id as usize - 1).ok_or(AcctError::NotFound("Bill".into()))?.clone();
        if self.bill_paid(id) > 0 {
            return Err(AcctError::InvalidState("Bill has payments; use a vendor credit instead.".into()));
        }
        if let Some(je) = b.je {
            self.reverse_internal(actor, je, date.max(b.bill_date), &format!("Bill {} cancelled: {reason}", b.number))?;
        }
        self.bills[id as usize - 1].status = BillStatus::Cancelled;
        self.log(actor, "bill.cancel", "vendor_bill", &b.number, b.status.name(), "Cancelled", reason, b.je);
        Ok(())
    }

    /// Payments to a vendor in a calendar year (for 1099 tracking).
    pub fn vendor_paid_in_year(&self, vendor: Id, year: i32) -> Minor {
        let bills: Minor =
            self.vendor_payments.iter().filter(|p| p.vendor == vendor && p.date.y == year).map(|p| p.amount).sum();
        let name = &self.vendors[vendor as usize - 1].name;
        let exp: Minor = self
            .expenses
            .iter()
            .filter(|e| e.date.y == year && e.vendor_name.eq_ignore_ascii_case(name) && e.je.is_some())
            .map(|e| e.amount)
            .sum();
        bills + exp
    }

    // ═══════════════ expenses ═══════════════

    fn expense_fingerprint(vendor: &str, date: Date, amount: Minor) -> String {
        format!("{}|{}|{}", vendor.trim().to_lowercase(), date, amount)
    }

    /// Looks for an earlier expense with the same vendor, date and amount, or the same receipt file.
    pub fn find_duplicate_expense(&self, d: &ExpenseDraft) -> Option<Id> {
        let fp = Self::expense_fingerprint(&d.vendor_name, d.date, d.amount);
        let receipt_fp = d.receipt.and_then(|r| self.documents.get(r as usize - 1)).map(|doc| doc.fingerprint);
        self.expenses
            .iter()
            .filter(|e| e.status != ExpenseStatus::Rejected)
            .find(|e| {
                Self::expense_fingerprint(&e.vendor_name, e.date, e.amount) == fp
                    || (receipt_fp.is_some()
                        && e.receipt.and_then(|r| self.documents.get(r as usize - 1)).map(|doc| doc.fingerprint) == receipt_fp)
            })
            .map(|e| e.id)
    }

    /// Create an expense. Duplicates are refused unless `confirm_duplicate` is set (then flagged).
    /// Small company-paid expenses post immediately; others wait for approval.
    pub fn submit_expense(&mut self, actor: &str, d: ExpenseDraft, confirm_duplicate: bool) -> R<Id> {
        // Any employee may claim their own out-of-pocket expenses; everything else needs the permission.
        let own_claim = d.paid_from.is_none() && d.employee.as_deref() == Some(actor);
        let is_auditor = self.user(actor).map(|u| u.role == Role::Auditor).unwrap_or(true);
        if !(own_claim && !is_auditor) {
            self.require(actor, perm::EXPENSES_CREATE)?;
        }
        if d.amount <= 0 {
            return Err(AcctError::Validation("Expense amount must be positive.".into()));
        }
        if d.vendor_name.trim().is_empty() {
            return Err(AcctError::Validation("Who was paid? Add a vendor.".into()));
        }
        let cat = self.account(d.category).ok_or(AcctError::NotFound("Category".into()))?;
        if !matches!(cat.atype, AccountType::Expense | AccountType::Asset) {
            return Err(AcctError::Validation("Pick an expense category (or prepaid asset).".into()));
        }
        let dup = self.find_duplicate_expense(&d);
        if let Some(other) = dup {
            if !confirm_duplicate {
                return Err(AcctError::Duplicate(format!(
                    "this looks like expense #{other} (same vendor, date and amount, or the same receipt)."
                )));
            }
        }
        let id = self.expenses.len() as Id + 1;
        let needs_approval = d.paid_from.is_none() || d.amount >= self.settings.expense_approval_threshold || dup.is_some();
        self.expenses.push(Expense {
            id,
            date: d.date,
            vendor_name: d.vendor_name.trim().into(),
            category: d.category,
            amount: d.amount,
            tax: d.tax,
            paid_from: d.paid_from,
            employee: d.employee.clone(),
            department: d.department,
            project: d.project,
            description: d.description,
            receipt: d.receipt,
            status: ExpenseStatus::PendingApproval,
            created_by: actor.into(),
            approved_by: None,
            rejection_reason: String::new(),
            je: None,
            reimbursement_je: None,
            duplicate_of: dup,
            mileage_miles: d.mileage_miles,
        });
        self.log(actor, "expense.submit", "expense", &id.to_string(), "", &format!("{} {}", d.vendor_name, usd(d.amount)), "", None);
        if needs_approval {
            self.notify(Some(Role::FinanceAdmin), format!("Expense #{id} ({}) awaits approval", usd(d.amount)));
        } else {
            self.post_expense(actor, id, None)?;
        }
        Ok(id)
    }

    pub fn approve_expense(&mut self, actor: &str, id: Id) -> R<Id> {
        self.require(actor, perm::EXPENSES_APPROVE)?;
        let e = self.expenses.get(id as usize - 1).ok_or(AcctError::NotFound("Expense".into()))?.clone();
        if e.status != ExpenseStatus::PendingApproval {
            return Err(AcctError::InvalidState("This expense isn't waiting for approval.".into()));
        }
        if self.settings.separation_of_duties && (e.created_by == actor || e.employee.as_deref() == Some(actor)) {
            return Err(AcctError::SelfApproval);
        }
        self.post_expense(actor, id, Some(actor.to_string()))
    }

    fn post_expense(&mut self, actor: &str, id: Id, approver: Option<String>) -> R<Id> {
        let e = self.expenses[id as usize - 1].clone();
        let credit_acct = e.paid_from.unwrap_or_else(|| self.sys("reimb_payable"));
        let mut line = Line::dr(e.category, e.amount, &e.description);
        line.department = e.department.clone();
        let je = self.post_system(
            actor,
            NewEntry {
                date: e.date,
                description: format!(
                    "Expense — {}{}",
                    e.vendor_name,
                    e.employee.as_ref().map(|u| format!(" (paid by {})", self.user_name(u))).unwrap_or_default()
                ),
                source: Source::Expense(id),
                lines: vec![line, Line::cr(credit_acct, e.amount, &e.vendor_name)],
                attachments: e.receipt.into_iter().collect(),
            },
        )?;
        let em = &mut self.expenses[id as usize - 1];
        em.status = ExpenseStatus::Approved;
        em.approved_by = approver;
        em.je = Some(je);
        if e.tax > 0 {
            self.record_tax_txn(e.date, TaxDirection::PaidToVendor, None, None, e.amount - e.tax, e.tax, &format!("Expense #{id}"), Some(je));
        }
        self.log(actor, "expense.approve", "expense", &id.to_string(), "Pending Approval", "Approved", "", Some(je));
        Ok(je)
    }

    pub fn reject_expense(&mut self, actor: &str, id: Id, reason: &str) -> R<()> {
        self.require(actor, perm::EXPENSES_APPROVE)?;
        if reason.trim().is_empty() {
            return Err(AcctError::Validation("Explain the rejection.".into()));
        }
        let e = self.expenses.get_mut(id as usize - 1).ok_or(AcctError::NotFound("Expense".into()))?;
        if e.status != ExpenseStatus::PendingApproval {
            return Err(AcctError::InvalidState("Only pending expenses can be rejected.".into()));
        }
        e.status = ExpenseStatus::Rejected;
        e.rejection_reason = reason.into();
        self.log(actor, "expense.reject", "expense", &id.to_string(), "Pending Approval", "Rejected", reason, None);
        Ok(())
    }

    /// Pay an employee back for an approved out-of-pocket expense.
    pub fn reimburse_expense(&mut self, actor: &str, id: Id, date: Date, from_account: Id) -> R<Id> {
        self.require(actor, perm::BILLS_MANAGE)?;
        let e = self.expenses.get(id as usize - 1).ok_or(AcctError::NotFound("Expense".into()))?.clone();
        if e.status != ExpenseStatus::Approved || e.paid_from.is_some() {
            return Err(AcctError::InvalidState("Only approved employee-paid expenses can be reimbursed.".into()));
        }
        let who = e.employee.clone().unwrap_or_default();
        let je = self.post_system(
            actor,
            NewEntry {
                date,
                description: format!("Reimbursement to {} for expense #{id}", self.user_name(&who)),
                source: Source::Reimbursement(id),
                lines: vec![Line::dr(self.sys("reimb_payable"), e.amount, &e.vendor_name), Line::cr(from_account, e.amount, "Reimbursement")],
                attachments: vec![],
            },
        )?;
        let em = &mut self.expenses[id as usize - 1];
        em.status = ExpenseStatus::Reimbursed;
        em.reimbursement_je = Some(je);
        self.log(actor, "expense.reimburse", "expense", &id.to_string(), "Approved", "Reimbursed", "", Some(je));
        Ok(je)
    }
}
