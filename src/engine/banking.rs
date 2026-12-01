//! Banking: financial accounts, statement imports (CSV / OFX / QFX), transaction review,
//! transfers, deposits and bank reconciliation. Imported lines never post by themselves.

use super::books::{fnv64, AcctError, Books, R};
use super::date::Date;
use super::model::*;
use super::money::{parse_amount, usd, Minor};

#[derive(Clone, Debug, Default)]
pub struct ImportResult {
    pub batch: Id,
    pub imported: usize,
    pub skipped_duplicates: usize,
    pub errors: Vec<String>,
}

/// A parsed statement line before de-duplication.
#[derive(Clone, Debug, PartialEq)]
pub struct StatementLine {
    pub date: Date,
    pub description: String,
    pub amount: Minor,
    pub fitid: String,
}

/// Book-side line on a bank account, used by reconciliation.
#[derive(Clone, Debug)]
pub struct BookLine {
    pub je: Id,
    pub line: usize,
    pub date: Date,
    pub number: String,
    pub description: String,
    pub amount: Minor,
}

pub fn parse_csv_statement(text: &str) -> (Vec<StatementLine>, Vec<String>) {
    let mut out = vec![];
    let mut errs = vec![];
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let cols = split_csv(line);
        if i == 0 && cols.iter().any(|c| c.to_lowercase().contains("date")) {
            continue; // header
        }
        if cols.len() < 3 {
            errs.push(format!("Row {}: expected date, description, amount", i + 1));
            continue;
        }
        let Some(date) = Date::parse(&cols[0]) else {
            errs.push(format!("Row {}: unreadable date '{}'", i + 1, cols[0]));
            continue;
        };
        let amount = match parse_amount(&cols[2], 2) {
            Ok(a) => a,
            Err(e) => {
                errs.push(format!("Row {}: {e}", i + 1));
                continue;
            }
        };
        let fitid = cols.get(3).cloned().unwrap_or_default();
        out.push(StatementLine { date, description: cols[1].clone(), amount, fitid });
    }
    (out, errs)
}

fn split_csv(line: &str) -> Vec<String> {
    let mut cols = vec![];
    let mut cur = String::new();
    let mut q = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if q && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => q = !q,
            ',' if !q => {
                cols.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    cols.push(cur.trim().to_string());
    cols
}

/// Minimal OFX/QFX (SGML or XML) reader for <STMTTRN> blocks.
pub fn parse_ofx_statement(text: &str) -> (Vec<StatementLine>, Vec<String>) {
    let mut out = vec![];
    let mut errs = vec![];
    let upper = text.to_string();
    for (n, block) in upper.split("<STMTTRN>").skip(1).enumerate() {
        let block = block.split("</STMTTRN>").next().unwrap_or(block);
        let tag = |name: &str| -> Option<String> {
            let start = block.find(&format!("<{name}>"))? + name.len() + 2;
            let rest = &block[start..];
            let end = rest.find('<').unwrap_or(rest.len());
            Some(rest[..end].trim().to_string())
        };
        let date = tag("DTPOSTED").and_then(|d| {
            if d.len() >= 8 {
                Date::parse(&format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8]))
            } else {
                None
            }
        });
        let amount = tag("TRNAMT").and_then(|a| parse_amount(&a, 2).ok());
        match (date, amount) {
            (Some(date), Some(amount)) => out.push(StatementLine {
                date,
                description: tag("NAME").or_else(|| tag("MEMO")).unwrap_or_default(),
                amount,
                fitid: tag("FITID").unwrap_or_default(),
            }),
            _ => errs.push(format!("Transaction {} is missing a date or amount", n + 1)),
        }
    }
    if out.is_empty() && errs.is_empty() {
        errs.push("No <STMTTRN> transactions found in this file.".into());
    }
    (out, errs)
}

impl Books {
    pub fn add_fin_account(
        &mut self,
        actor: &str,
        institution: &str,
        display_name: &str,
        kind: FinKind,
        masked_number: &str,
        gl_account: Id,
    ) -> R<Id> {
        self.require(actor, perm::BANKING_MANAGE)?;
        let digits: String = masked_number.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() > 4 {
            return Err(AcctError::Validation(
                "Store only the last four digits — full account numbers and banking logins are never kept here.".into(),
            ));
        }
        let gl = self.account(gl_account).ok_or(AcctError::NotFound("Ledger account".into()))?;
        if !matches!(gl.atype, AccountType::Asset | AccountType::Liability) {
            return Err(AcctError::Validation("Link to an asset (bank/cash) or liability (credit card) account.".into()));
        }
        let id = self.fin_accounts.len() as Id + 1;
        self.fin_accounts.push(FinancialAccount {
            id,
            institution: institution.into(),
            display_name: display_name.into(),
            kind,
            currency: "USD".into(),
            masked_number: format!("••••{digits}"),
            gl_account,
            last_reconciled: None,
            last_reconciled_balance: 0,
            feed_connected: false,
        });
        self.log(actor, "bank_account.create", "financial_account", &id.to_string(), "", display_name, "", None);
        Ok(id)
    }

    fn txn_fingerprint(fin: Id, l: &StatementLine) -> u64 {
        if !l.fitid.is_empty() {
            return fnv64(format!("{fin}|fitid|{}", l.fitid).as_bytes());
        }
        let desc: String = l.description.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
        fnv64(format!("{fin}|{}|{}|{desc}", l.date, l.amount).as_bytes())
    }

    /// Import statement lines. Lines already imported (same FITID, or same date/amount/description)
    /// are skipped, so importing the same file twice adds nothing.
    pub fn import_statement(&mut self, actor: &str, fin: Id, format: &str, file_name: &str, lines: Vec<StatementLine>, mut errors: Vec<String>) -> R<ImportResult> {
        self.require(actor, perm::BANKING_MANAGE)?;
        if self.fin_accounts.get(fin as usize - 1).is_none() {
            return Err(AcctError::NotFound("Bank account".into()));
        }
        let batch = self.import_batches.len() as Id + 1;
        let mut imported = 0;
        let mut skipped = 0;
        let mut seen_in_file = std::collections::HashSet::new();
        for l in lines {
            let fp = Self::txn_fingerprint(fin, &l);
            if self.bank_txns.iter().any(|t| t.fingerprint == fp) || !seen_in_file.insert(fp) {
                skipped += 1;
                continue;
            }
            // Same amount & date but different text: import, but flag for review.
            let possible_duplicate = self.bank_txns.iter().any(|t| t.fin_account == fin && t.date == l.date && t.amount == l.amount);
            let id = self.bank_txns.len() as Id + 1;
            self.bank_txns.push(BankTransaction {
                id,
                fin_account: fin,
                date: l.date,
                description: l.description,
                amount: l.amount,
                fitid: l.fitid,
                fingerprint: fp,
                batch,
                status: BankTxnStatus::Unreviewed,
                possible_duplicate,
            });
            imported += 1;
        }
        if imported == 0 && skipped == 0 && errors.is_empty() {
            errors.push("The file had no transactions.".into());
        }
        let ts = self.now();
        self.import_batches.push(ImportBatch {
            id: batch,
            fin_account: fin,
            format: format.into(),
            file_name: file_name.into(),
            ts,
            user: actor.into(),
            imported,
            skipped_duplicates: skipped,
            errors: errors.clone(),
        });
        self.log(
            actor,
            "bank.import",
            "bank_import_batch",
            &batch.to_string(),
            "",
            &format!("{imported} imported, {skipped} duplicates skipped from {file_name}"),
            "",
            None,
        );
        Ok(ImportResult { batch, imported, skipped_duplicates: skipped, errors })
    }

    fn unreviewed_txn(&self, id: Id) -> R<BankTransaction> {
        let t = self.bank_txns.get(id as usize - 1).ok_or(AcctError::NotFound("Bank transaction".into()))?.clone();
        if t.status != BankTxnStatus::Unreviewed {
            return Err(AcctError::InvalidState("This bank transaction was already handled.".into()));
        }
        Ok(t)
    }

    /// Post an imported line against one or more accounts (a split when more than one).
    pub fn categorize_bank_txn(&mut self, actor: &str, id: Id, splits: Vec<(Id, Minor)>, memo: &str) -> R<Id> {
        self.require(actor, perm::BANKING_MANAGE)?;
        let t = self.unreviewed_txn(id)?;
        let total: Minor = splits.iter().map(|(_, a)| *a).sum();
        if total != t.amount.abs() || splits.iter().any(|(_, a)| *a <= 0) {
            return Err(AcctError::Validation(format!("Split amounts must add up to {}.", usd(t.amount.abs()))));
        }
        let bank_gl = self.fin_accounts[t.fin_account as usize - 1].gl_account;
        let mut lines = vec![];
        if t.amount > 0 {
            lines.push(Line::dr(bank_gl, t.amount, &t.description));
            for (a, amt) in &splits {
                lines.push(Line::cr(*a, *amt, memo));
            }
        } else {
            for (a, amt) in &splits {
                lines.push(Line::dr(*a, *amt, memo));
            }
            lines.push(Line::cr(bank_gl, -t.amount, &t.description));
        }
        let je = self.post_system(
            actor,
            NewEntry { date: t.date, description: format!("Bank: {}", t.description), source: Source::BankTransaction(id), lines, attachments: vec![] },
        )?;
        self.bank_txns[id as usize - 1].status = BankTxnStatus::Categorized(je);
        self.log(actor, "bank.categorize", "bank_transaction", &id.to_string(), "Unreviewed", "Categorized", memo, Some(je));
        Ok(je)
    }

    /// Posted entries on the same bank account with the same amount within ±7 days that aren't matched yet.
    pub fn match_suggestions(&self, id: Id) -> Vec<Id> {
        let Some(t) = self.bank_txns.get(id as usize - 1) else { return vec![] };
        let gl = self.fin_accounts[t.fin_account as usize - 1].gl_account;
        let taken: Vec<Id> = self.bank_txns.iter().filter_map(|b| b.status.je()).collect();
        self.entries
            .iter()
            .filter(|e| e.status == JeStatus::Posted && !taken.contains(&e.id))
            .filter(|e| (e.txn_date.days() - t.date.days()).abs() <= 7)
            .filter(|e| e.lines.iter().any(|l| l.account == gl && l.signed() == t.amount))
            .map(|e| e.id)
            .collect()
    }

    /// Link to an existing entry instead of posting a new one (prevents double posting).
    pub fn match_bank_txn(&mut self, actor: &str, id: Id, je: Id) -> R<()> {
        self.require(actor, perm::BANKING_MANAGE)?;
        let t = self.unreviewed_txn(id)?;
        if self.bank_txns.iter().any(|b| b.status.je() == Some(je)) {
            return Err(AcctError::Duplicate("that entry is already matched to another bank line".into()));
        }
        let gl = self.fin_accounts[t.fin_account as usize - 1].gl_account;
        let e = self.entry(je).ok_or(AcctError::NotFound("Journal entry".into()))?;
        if !e.status.in_ledger() || !e.lines.iter().any(|l| l.account == gl && l.signed() == t.amount) {
            return Err(AcctError::Validation("The entry must be posted to this bank account for the same amount.".into()));
        }
        let num = e.number.clone();
        self.bank_txns[id as usize - 1].status = BankTxnStatus::Matched(je);
        self.log(actor, "bank.match", "bank_transaction", &id.to_string(), "Unreviewed", &format!("Matched to {num}"), "", Some(je));
        Ok(())
    }

    pub fn exclude_bank_txn(&mut self, actor: &str, id: Id, reason: &str) -> R<()> {
        self.require(actor, perm::BANKING_MANAGE)?;
        self.unreviewed_txn(id)?;
        self.bank_txns[id as usize - 1].status = BankTxnStatus::Excluded(reason.into());
        self.log(actor, "bank.exclude", "bank_transaction", &id.to_string(), "Unreviewed", "Excluded", reason, None);
        Ok(())
    }

    /// Mark an imported line as one side of a transfer between two of our own accounts.
    pub fn bank_txn_as_transfer(&mut self, actor: &str, id: Id, other_fin: Id) -> R<Id> {
        self.require(actor, perm::BANKING_MANAGE)?;
        let t = self.unreviewed_txn(id)?;
        let other_gl = self.fin_accounts.get(other_fin as usize - 1).ok_or(AcctError::NotFound("Account".into()))?.gl_account;
        let (from, to) = if t.amount > 0 { (other_fin, t.fin_account) } else { (t.fin_account, other_fin) };
        let _ = other_gl;
        let je = self.transfer(actor, from, to, t.date, t.amount.abs(), &t.description)?;
        self.bank_txns[id as usize - 1].status = BankTxnStatus::Transfer(je);
        Ok(je)
    }

    pub fn transfer(&mut self, actor: &str, from_fin: Id, to_fin: Id, date: Date, amount: Minor, memo: &str) -> R<Id> {
        self.require(actor, perm::BANKING_MANAGE)?;
        if from_fin == to_fin || amount <= 0 {
            return Err(AcctError::Validation("Pick two different accounts and a positive amount.".into()));
        }
        let from = self.fin_accounts.get(from_fin as usize - 1).ok_or(AcctError::NotFound("Account".into()))?.clone();
        let to = self.fin_accounts.get(to_fin as usize - 1).ok_or(AcctError::NotFound("Account".into()))?.clone();
        let je = self.post_system(
            actor,
            NewEntry {
                date,
                description: format!("Transfer {} → {} {memo}", from.display_name, to.display_name),
                source: Source::Transfer,
                lines: vec![Line::dr(to.gl_account, amount, memo), Line::cr(from.gl_account, amount, memo)],
                attachments: vec![],
            },
        )?;
        self.log(actor, "bank.transfer", "account_transfer", &je.to_string(), "", &usd(amount), memo, Some(je));
        Ok(je)
    }

    /// Payments received into Undeposited Funds that haven't been deposited.
    pub fn undeposited_payments(&self) -> Vec<&CustomerPayment> {
        let uf = self.try_sys("undeposited");
        self.customer_payments.iter().filter(|p| Some(p.deposit_account) == uf && p.deposited_je.is_none()).collect()
    }

    pub fn make_deposit(&mut self, actor: &str, payments: &[Id], to_fin: Id, date: Date) -> R<Id> {
        self.require(actor, perm::BANKING_MANAGE)?;
        let uf = self.sys("undeposited");
        let mut total = 0;
        for p in payments {
            let pay = self.customer_payments.get(*p as usize - 1).ok_or(AcctError::NotFound("Payment".into()))?;
            if pay.deposit_account != uf || pay.deposited_je.is_some() {
                return Err(AcctError::InvalidState(format!("Payment #{p} is not waiting in Undeposited Funds.")));
            }
            total += pay.amount;
        }
        if total == 0 {
            return Err(AcctError::Validation("Select at least one payment.".into()));
        }
        let bank = self.fin_accounts.get(to_fin as usize - 1).ok_or(AcctError::NotFound("Account".into()))?.gl_account;
        let je = self.post_system(
            actor,
            NewEntry {
                date,
                description: format!("Deposit of {} payment(s)", payments.len()),
                source: Source::Deposit,
                lines: vec![Line::dr(bank, total, "Deposit"), Line::cr(uf, total, "Deposit")],
                attachments: vec![],
            },
        )?;
        for p in payments {
            self.customer_payments[*p as usize - 1].deposited_je = Some(je);
        }
        self.log(actor, "bank.deposit", "deposit", &je.to_string(), "", &usd(total), "", Some(je));
        Ok(je)
    }

    // ───────────── reconciliation ─────────────

    fn cleared_set(&self, fin: Id) -> std::collections::HashSet<(Id, usize)> {
        self.reconciliations.iter().filter(|r| r.fin_account == fin).flat_map(|r| r.cleared.iter().copied()).collect()
    }

    /// Book lines on this account up to the statement date that no earlier reconciliation cleared.
    pub fn uncleared_book_lines(&self, fin: Id, through: Date) -> Vec<BookLine> {
        let Some(fa) = self.fin_accounts.get(fin as usize - 1) else { return vec![] };
        let cleared = self.cleared_set(fin);
        self.ledger_lines()
            .filter(|(e, i, l)| l.account == fa.gl_account && e.txn_date <= through && !cleared.contains(&(e.id, *i)))
            .map(|(e, i, l)| BookLine {
                je: e.id,
                line: i,
                date: e.txn_date,
                number: e.number.clone(),
                description: e.description.clone(),
                amount: l.signed(),
            })
            .collect()
    }

    /// Lines the bank has confirmed (matched/categorized imported lines) — preselected in the UI.
    pub fn bank_confirmed(&self, fin: Id) -> std::collections::HashSet<Id> {
        self.bank_txns.iter().filter(|t| t.fin_account == fin).filter_map(|t| t.status.je()).collect()
    }

    /// Complete a reconciliation. Difference must be zero, or an explained adjustment is posted.
    pub fn complete_reconciliation(
        &mut self,
        actor: &str,
        fin: Id,
        statement_date: Date,
        statement_balance: Minor,
        cleared: Vec<(Id, usize)>,
        adjustment_reason: Option<String>,
    ) -> R<Id> {
        self.require(actor, perm::BANKING_RECONCILE)?;
        let fa = self.fin_accounts.get(fin as usize - 1).ok_or(AcctError::NotFound("Account".into()))?.clone();
        if fa.last_reconciled.is_some_and(|d| statement_date <= d) {
            return Err(AcctError::Validation("Statement date must be after the last reconciliation.".into()));
        }
        let open: Vec<BookLine> = self.uncleared_book_lines(fin, statement_date);
        let mut dep = 0;
        let mut pay = 0;
        for c in &cleared {
            let bl = open.iter().find(|b| b.je == c.0 && b.line == c.1).ok_or_else(|| {
                AcctError::Validation("A selected line is not an open book line for this statement.".into())
            })?;
            if bl.amount >= 0 { dep += bl.amount } else { pay += -bl.amount }
        }
        let opening = fa.last_reconciled_balance;
        let cleared_balance = opening + dep - pay;
        let diff = statement_balance - cleared_balance;
        let id = self.reconciliations.len() as Id + 1;
        let mut adj_je = None;
        let mut cleared_all = cleared.clone();
        if diff != 0 {
            let reason = adjustment_reason.unwrap_or_default();
            if reason.trim().len() < 5 {
                return Err(AcctError::Validation(format!(
                    "The difference is {}. It must be zero, or record an authorized adjustment with an explanation.",
                    usd(diff)
                )));
            }
            self.require(actor, perm::JOURNAL_APPROVE)?;
            let other = self.sys("bank_fees");
            let lines = if diff > 0 {
                vec![Line::dr(fa.gl_account, diff, &reason), Line::cr(other, diff, &reason)]
            } else {
                vec![Line::dr(other, -diff, &reason), Line::cr(fa.gl_account, -diff, &reason)]
            };
            let je = self.post_system(
                actor,
                NewEntry {
                    date: statement_date,
                    description: format!("Reconciliation adjustment — {}: {reason}", fa.display_name),
                    source: Source::ReconciliationAdjustment(id),
                    lines,
                    attachments: vec![],
                },
            )?;
            cleared_all.push((je, if diff > 0 { 0 } else { 1 }));
            adj_je = Some(je);
        }
        let ts = self.now();
        self.reconciliations.push(Reconciliation {
            id,
            fin_account: fin,
            statement_date,
            statement_balance,
            opening_balance: opening,
            cleared: cleared_all,
            cleared_deposits: dep,
            cleared_payments: pay,
            adjustment_je: adj_je,
            adjustment_reason: if diff != 0 { "explained adjustment".into() } else { String::new() },
            completed_by: actor.into(),
            completed_at: ts,
        });
        let f = &mut self.fin_accounts[fin as usize - 1];
        f.last_reconciled = Some(statement_date);
        f.last_reconciled_balance = statement_balance;
        self.log(
            actor,
            "bank.reconcile",
            "bank_reconciliation",
            &id.to_string(),
            "",
            &format!("{} reconciled to {} at {}", fa.display_name, statement_date, usd(statement_balance)),
            "",
            adj_je,
        );
        Ok(id)
    }
}
