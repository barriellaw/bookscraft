//! Year-end closing: moves the year's revenue and expense balances into Retained Earnings.

use super::books::{AcctError, Books, R};
use super::model::*;
use super::money::Minor;

impl Books {
    pub fn year_end_closed(&self, fy: i32) -> bool {
        self.entries.iter().any(|e| e.status == JeStatus::Posted && e.source == Source::YearEndClose(fy))
    }

    /// The closing entry that would be posted for a fiscal year.
    pub fn preview_year_end_close(&self, fy: i32) -> R<NewEntry> {
        let periods: Vec<&Period> = self.periods.iter().filter(|p| p.fiscal_year == fy).collect();
        let (Some(first), Some(last)) = (periods.first(), periods.last()) else {
            return Err(AcctError::NotFound(format!("Fiscal year {fy}")));
        };
        let s = self.sums(Some(first.start), Some(last.end), false, false);
        let mut lines = vec![];
        let mut net: Minor = 0;
        for a in self.accounts.iter().filter(|a| matches!(a.atype, AccountType::Revenue | AccountType::Expense)) {
            let b = *s.get(&a.id).unwrap_or(&0);
            if b > 0 {
                lines.push(Line::cr(a.id, b, "Close to retained earnings"));
            } else if b < 0 {
                lines.push(Line::dr(a.id, -b, "Close to retained earnings"));
            }
            net += b;
        }
        let re = self.sys("retained");
        if net > 0 {
            lines.push(Line::dr(re, net, "Net loss for the year"));
        } else if net < 0 {
            lines.push(Line::cr(re, -net, "Net income for the year"));
        }
        Ok(NewEntry { date: last.end, description: format!("Year-end closing FY{fy}"), source: Source::YearEndClose(fy), lines, attachments: vec![] })
    }

    pub fn year_end_close(&mut self, actor: &str, fy: i32) -> R<Id> {
        self.require(actor, perm::PERIODS_CLOSE)?;
        if self.year_end_closed(fy) {
            return Err(AcctError::InvalidState(format!("FY{fy} is already closed.")));
        }
        let periods: Vec<Period> = self.periods.iter().filter(|p| p.fiscal_year == fy).cloned().collect();
        if let Some(open) = periods.iter().rev().skip(1).find(|p| matches!(p.status, PeriodStatus::Open | PeriodStatus::Closing)) {
            return Err(AcctError::InvalidState(format!("Close {} (and every month before the last) first.", open.name)));
        }
        let e = self.preview_year_end_close(fy)?;
        let id = self.post_system(actor, e)?;
        self.log(actor, "period.year_end_close", "closing_entries", &format!("FY{fy}"), "", "Revenue & expenses closed to retained earnings", "", Some(id));
        Ok(id)
    }
}
