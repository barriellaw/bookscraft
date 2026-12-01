//! BooksCraft revenue integrations: subscription, shop and payment-processor events.
//!
//! * Events are authenticated (signature per connector) and idempotent: the source-event
//!   registry keeps every event id, and a repeated delivery returns the original entries.
//! * Gross revenue, fees, refunds and payouts are booked separately through the
//!   Payment Processor Clearing account, which returns to zero once a payout settles.
//! * Annual subscriptions are deferred and recognized monthly over the service period.

use super::books::{fnv64, AcctError, Books, R};
use super::date::Date;
use super::model::*;
use super::money::{split_even, usd, Minor};

/// Demo connector secrets. In production these come from the secret store, never from code.
fn connector_secret(connector: &str) -> Option<&'static str> {
    match connector {
        "Stripe" => Some("demo-stripe-signing-secret"),
        "BooksCraft Subscriptions" => Some("demo-subscriptions-secret"),
        "BooksCraft Shop" => Some("demo-shop-secret"),
        _ => None,
    }
}

pub fn sign_event(connector: &str, id: &str, date: Date, kind: &EventKind) -> u64 {
    let secret = connector_secret(connector).unwrap_or("");
    let body = serde_json::to_string(kind).unwrap_or_default();
    fnv64(format!("{secret}|{id}|{date}|{body}").as_bytes())
}

pub fn make_event(connector: &str, id: &str, date: Date, kind: EventKind) -> SourceEvent {
    let signature = sign_event(connector, id, date, &kind);
    SourceEvent { id: id.into(), connector: connector.into(), date, kind, signature }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EventOutcome {
    pub entries: Vec<Id>,
    pub duplicate: bool,
}

const MAX_ATTEMPTS: u32 = 3;

impl Books {
    /// Process one integration event exactly once.
    pub fn process_event(&mut self, actor: &str, ev: SourceEvent) -> R<EventOutcome> {
        self.require(actor, perm::EVENTS_PROCESS)?;
        // 1. Authenticate.
        if connector_secret(&ev.connector).is_none() || sign_event(&ev.connector, &ev.id, ev.date, &ev.kind) != ev.signature {
            self.log(actor, "event.rejected", "source_event", &ev.id, "", "Signature check failed", "", None);
            return Err(AcctError::Unauthenticated(format!("{} failed signature verification", ev.id)));
        }
        // 2. Idempotency.
        if let Some(pos) = self.events.iter().position(|r| r.event.id == ev.id) {
            let rec = &mut self.events[pos];
            if rec.status == EventStatus::Processed {
                rec.duplicate_deliveries += 1;
                let entries = rec.journal_entries.clone();
                self.revision += 1;
                return Ok(EventOutcome { entries, duplicate: true });
            }
            if rec.event.kind != ev.kind {
                return Err(AcctError::Validation("Same event id delivered with different contents.".into()));
            }
        }
        self.run_event(actor, ev)
    }

    /// Retry a failed or dead-lettered event (with the original, stored payload).
    pub fn replay_event(&mut self, actor: &str, event_id: &str) -> R<EventOutcome> {
        self.require(actor, perm::EVENTS_PROCESS)?;
        let rec = self.events.iter().find(|r| r.event.id == event_id).ok_or(AcctError::NotFound("Event".into()))?.clone();
        if rec.status == EventStatus::Processed {
            return Err(AcctError::InvalidState("Already processed — replaying would duplicate entries.".into()));
        }
        self.log(actor, "event.replay", "source_event", event_id, "", "Manual replay", "", None);
        self.run_event(actor, rec.event)
    }

    fn run_event(&mut self, actor: &str, ev: SourceEvent) -> R<EventOutcome> {
        let pos = match self.events.iter().position(|r| r.event.id == ev.id) {
            Some(p) => p,
            None => {
                let ts = self.now();
                self.events.push(EventRecord {
                    event: ev.clone(),
                    status: EventStatus::Failed,
                    attempts: 0,
                    received_at: ts,
                    processed_at: None,
                    journal_entries: vec![],
                    error: String::new(),
                    duplicate_deliveries: 0,
                });
                self.events.len() - 1
            }
        };
        self.events[pos].attempts += 1;
        match self.build_event_entries(&ev) {
            Ok((entries, schedule, reductions)) => {
                // Validate everything first, then post — all or nothing.
                for e in &entries {
                    if let Err(err) = self.validate_lines(&e.lines).and_then(|_| self.check_postable(e.date).map(|_| ())) {
                        return self.fail_event(actor, pos, err);
                    }
                }
                let mut ids = vec![];
                for e in entries {
                    ids.push(self.post_system(actor, e)?);
                }
                if let Some(s) = schedule {
                    self.deferred.push(s);
                }
                for (si, li, take) in reductions {
                    self.deferred[si].lines[li].1 -= take;
                }
                self.record_event_tax(&ev, ids.first().copied());
                let ts = self.now();
                let rec = &mut self.events[pos];
                rec.status = EventStatus::Processed;
                rec.processed_at = Some(ts);
                rec.journal_entries = ids.clone();
                rec.error.clear();
                self.log(actor, "event.process", "source_event", &ev.id, "", ev.kind.type_name(), "", ids.first().copied());
                Ok(EventOutcome { entries: ids, duplicate: false })
            }
            Err(err) => self.fail_event(actor, pos, err),
        }
    }

    fn fail_event(&mut self, actor: &str, pos: usize, err: AcctError) -> R<EventOutcome> {
        let rec = &mut self.events[pos];
        rec.error = err.to_string();
        rec.status = if rec.attempts >= MAX_ATTEMPTS { EventStatus::DeadLetter } else { EventStatus::Failed };
        let (id, st) = (rec.event.id.clone(), rec.status);
        self.log(actor, "event.failed", "source_event", &id, "", &format!("{st:?}: {err}"), "", None);
        if st == EventStatus::DeadLetter {
            self.notify(Some(Role::FinanceAdmin), format!("Event {id} moved to the dead-letter queue"));
        }
        Err(err)
    }

    fn record_event_tax(&mut self, ev: &SourceEvent, je: Option<Id>) {
        if let EventKind::ShopOrderCompleted { gross, discount, tax, order_ref, .. } = &ev.kind {
            if *tax > 0 {
                let rate = self.tax_rates.iter().find(|r| r.effective_to.is_none()).map(|r| (r.jurisdiction, r.id));
                self.record_tax_txn(ev.date, TaxDirection::CollectedFromCustomer, rate.map(|r| r.0), rate.map(|r| r.1), gross - discount, *tax, order_ref, je);
            }
        }
    }

    fn build_event_entries(&self, ev: &SourceEvent) -> R<(Vec<NewEntry>, Option<DeferredSchedule>, Vec<(usize, usize, Minor)>)> {
        let clearing = self.sys("clearing");
        let src = Source::SourceEvent(ev.id.clone());
        let mk = |desc: String, lines: Vec<Line>| NewEntry { date: ev.date, description: desc, source: src.clone(), lines, attachments: vec![] };
        let mut schedule = None;
        let mut reductions: Vec<(usize, usize, Minor)> = vec![];
        let entries = match &ev.kind {
            EventKind::SubscriptionPaymentSucceeded { plan, amount, service_start, customer_ref }
            | EventKind::SubscriptionRenewed { plan, amount, service_start, customer_ref } => {
                if *amount <= 0 {
                    return Err(AcctError::Validation("Payment amount must be positive.".into()));
                }
                match plan {
                    Plan::Monthly => vec![mk(
                        format!("Subscription payment {customer_ref} (monthly)"),
                        vec![Line::dr(clearing, *amount, &ev.id), Line::cr(self.sys("rev_subscription"), *amount, customer_ref)],
                    )],
                    Plan::Annual => {
                        let sid = self.deferred.len() as Id + 1;
                        let start = service_start.month_start();
                        let parts = split_even(*amount, 12);
                        schedule = Some(DeferredSchedule {
                            id: sid,
                            source_event: ev.id.clone(),
                            customer_ref: customer_ref.clone(),
                            total: *amount,
                            start,
                            lines: (0..12).map(|i| (start.add_months(i as i32).month_end(), parts[i], None)).collect(),
                        });
                        vec![mk(
                            format!("Annual subscription {customer_ref} — deferred"),
                            vec![Line::dr(clearing, *amount, &ev.id), Line::cr(self.sys("deferred_rev"), *amount, customer_ref)],
                        )]
                    }
                }
            }
            EventKind::SubscriptionCancelled { .. } => vec![],
            EventKind::SubscriptionRefunded { amount, customer_ref } => {
                // Refund unrecognized (deferred) revenue first, the rest is contra-revenue.
                // Reductions are applied only after the entry posts (see run_event).
                let mut from_deferred = 0;
                if let Some(si) = self.deferred.iter().position(|s| &s.customer_ref == customer_ref) {
                    let mut left = *amount;
                    for (li, l) in self.deferred[si].lines.iter().enumerate().rev() {
                        if l.2.is_none() && left > 0 {
                            let take = left.min(l.1);
                            left -= take;
                            from_deferred += take;
                            reductions.push((si, li, take));
                        }
                    }
                }
                let mut lines = vec![];
                if from_deferred > 0 {
                    lines.push(Line::dr(self.sys("deferred_rev"), from_deferred, "Refund of unearned period"));
                }
                if amount - from_deferred > 0 {
                    lines.push(Line::dr(self.sys("refunds"), amount - from_deferred, "Subscription refund"));
                }
                lines.push(Line::cr(clearing, *amount, &ev.id));
                vec![mk(format!("Subscription refund {customer_ref}"), lines)]
            }
            EventKind::ShopOrderCompleted { gross, discount, tax, shipping, order_ref } => {
                if !self.settings.shop_principal {
                    return Err(AcctError::Validation(
                        "Shop principal/agent policy is set to 'agent' — gross sales can't be booked as revenue until the commission policy is configured with your CPA.".into(),
                    ));
                }
                let cash = gross - discount + tax + shipping;
                let mut lines = vec![Line::dr(clearing, cash, order_ref)];
                if *discount > 0 {
                    lines.push(Line::dr(self.sys("discounts"), *discount, "Order discount"));
                }
                lines.push(Line::cr(self.sys("rev_product"), *gross, "Gross merchandise sales"));
                if *shipping > 0 {
                    lines.push(Line::cr(self.sys("rev_shipping"), *shipping, "Shipping charged"));
                }
                if *tax > 0 {
                    lines.push(Line::cr(self.sys("sales_tax"), *tax, "Sales tax collected"));
                }
                vec![mk(format!("Shop order {order_ref}"), lines)]
            }
            EventKind::ShopOrderRefunded { amount, order_ref } => vec![mk(
                format!("Shop refund {order_ref}"),
                vec![Line::dr(self.sys("refunds"), *amount, order_ref), Line::cr(clearing, *amount, &ev.id)],
            )],
            EventKind::ChargebackCreated { amount, fee, reference } => {
                let mut lines = vec![Line::dr(self.sys("chargebacks"), *amount, reference)];
                if *fee > 0 {
                    lines.push(Line::dr(self.sys("processing_fees"), *fee, "Chargeback fee"));
                }
                lines.push(Line::cr(clearing, amount + fee, &ev.id));
                vec![mk(format!("Chargeback {reference}"), lines)]
            }
            EventKind::PaymentFeeRecorded { amount, reference } => vec![mk(
                format!("Processing fees {reference}"),
                vec![Line::dr(self.sys("processing_fees"), *amount, reference), Line::cr(clearing, *amount, &ev.id)],
            )],
            EventKind::PayoutCompleted { amount, payout_ref } => vec![mk(
                format!("Processor payout {payout_ref}"),
                vec![Line::dr(self.sys("cash_checking"), *amount, payout_ref), Line::cr(clearing, *amount, &ev.id)],
            )],
        };
        Ok((entries, schedule, reductions))
    }

    /// Recognize deferred subscription revenue for every schedule month ending on or before `through`.
    pub fn run_revenue_recognition(&mut self, actor: &str, through: Date) -> R<usize> {
        self.require(actor, perm::JOURNAL_POST)?;
        let mut posted = 0;
        for si in 0..self.deferred.len() {
            for li in 0..self.deferred[si].lines.len() {
                let (d, amt, je) = self.deferred[si].lines[li];
                if je.is_some() || d > through || amt == 0 {
                    continue;
                }
                let s = self.deferred[si].clone();
                let id = self.post_system(
                    actor,
                    NewEntry {
                        date: d,
                        description: format!("Revenue recognition {} — {} ({}/12)", s.customer_ref, d.month_label(), li + 1),
                        source: Source::RevenueRecognition(s.id),
                        lines: vec![
                            Line::dr(self.sys("deferred_rev"), amt, &s.source_event),
                            Line::cr(self.sys("rev_subscription"), amt, &s.customer_ref),
                        ],
                        attachments: vec![],
                    },
                )?;
                self.deferred[si].lines[li].2 = Some(id);
                posted += 1;
            }
        }
        if posted > 0 {
            self.log(actor, "revenue.recognize", "revenue_recognition_schedules", "-", "", &format!("{posted} month(s) recognized through {through}"), "", None);
        }
        Ok(posted)
    }

    pub fn deferred_unrecognized(&self) -> Minor {
        self.deferred.iter().flat_map(|s| s.lines.iter()).filter(|l| l.2.is_none()).map(|l| l.1).sum()
    }

    pub fn processor_summary(&self, from: Date, to: Date) -> Vec<(String, Minor)> {
        let mut gross = 0;
        let mut fees = 0;
        let mut refunds = 0;
        let mut chargebacks = 0;
        let mut payouts = 0;
        for r in self.events.iter().filter(|r| r.status == EventStatus::Processed && r.event.date >= from && r.event.date <= to) {
            match &r.event.kind {
                EventKind::SubscriptionPaymentSucceeded { amount, .. } | EventKind::SubscriptionRenewed { amount, .. } => gross += amount,
                EventKind::ShopOrderCompleted { gross: g, discount, tax, shipping, .. } => gross += g - discount + tax + shipping,
                EventKind::SubscriptionRefunded { amount, .. } | EventKind::ShopOrderRefunded { amount, .. } => refunds += amount,
                EventKind::ChargebackCreated { amount, fee, .. } => {
                    chargebacks += amount;
                    fees += fee
                }
                EventKind::PaymentFeeRecorded { amount, .. } => fees += amount,
                EventKind::PayoutCompleted { amount, .. } => payouts += amount,
                EventKind::SubscriptionCancelled { .. } => {}
            }
        }
        let clearing = self.balance(self.sys("clearing"), None, Some(to));
        vec![
            ("Gross customer payments".into(), gross),
            ("Refunds".into(), -refunds),
            ("Chargebacks".into(), -chargebacks),
            ("Processing fees".into(), -fees),
            ("Payouts to bank".into(), -payouts),
            ("Expected in transit (computed)".into(), gross - refunds - chargebacks - fees - payouts),
            ("Clearing account balance (ledger)".into(), clearing),
        ]
    }

    pub fn event_summary_text(&self, r: &EventRecord) -> String {
        match &r.event.kind {
            EventKind::SubscriptionPaymentSucceeded { plan, amount, customer_ref, .. }
            | EventKind::SubscriptionRenewed { plan, amount, customer_ref, .. } => format!("{customer_ref} {:?} {}", plan, usd(*amount)),
            EventKind::SubscriptionCancelled { customer_ref } => format!("{customer_ref} cancelled"),
            EventKind::SubscriptionRefunded { amount, customer_ref } => format!("{customer_ref} refund {}", usd(*amount)),
            EventKind::ShopOrderCompleted { gross, order_ref, .. } => format!("{order_ref} gross {}", usd(*gross)),
            EventKind::ShopOrderRefunded { amount, order_ref } => format!("{order_ref} refund {}", usd(*amount)),
            EventKind::ChargebackCreated { amount, reference, .. } => format!("{reference} {}", usd(*amount)),
            EventKind::PaymentFeeRecorded { amount, reference } => format!("{reference} {}", usd(*amount)),
            EventKind::PayoutCompleted { amount, payout_ref } => format!("{payout_ref} {}", usd(*amount)),
        }
    }
}
