//! Decimal-safe money. Amounts are integer minor units (`i64`); the number of
//! decimal places belongs to the currency, never assumed to be two.

use serde::{Deserialize, Serialize};

pub type Minor = i64;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Currency {
    pub code: String,
    pub symbol: String,
    pub decimals: u32,
}

impl Currency {
    pub fn usd() -> Self {
        Self { code: "USD".into(), symbol: "$".into(), decimals: 2 }
    }
    pub fn known() -> Vec<Currency> {
        vec![
            Currency::usd(),
            Currency { code: "EUR".into(), symbol: "€".into(), decimals: 2 },
            Currency { code: "GBP".into(), symbol: "£".into(), decimals: 2 },
            Currency { code: "JPY".into(), symbol: "¥".into(), decimals: 0 },
            Currency { code: "KWD".into(), symbol: "KD ".into(), decimals: 3 },
        ]
    }
}

fn group_thousands(s: &str) -> String {
    let bytes: Vec<char> = s.chars().collect();
    let mut out = String::new();
    for (i, c) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(*c);
    }
    out
}

/// "1,234.56" (or "-1,234.56") for a minor-unit amount.
pub fn fmt_amount(v: Minor, decimals: u32) -> String {
    let neg = v < 0;
    let a = (v as i128).unsigned_abs();
    let scale = 10u128.pow(decimals);
    let whole = a / scale;
    let frac = a % scale;
    let mut s = group_thousands(&whole.to_string());
    if decimals > 0 {
        s.push('.');
        s.push_str(&format!("{:0width$}", frac, width = decimals as usize));
    }
    if neg { format!("-{s}") } else { s }
}

/// "$1,234.56" / "-$1,234.56" in US dollars.
pub fn usd(v: Minor) -> String {
    if v < 0 { format!("-${}", fmt_amount(-v, 2)) } else { format!("${}", fmt_amount(v, 2)) }
}

/// Accounting style: negatives in parentheses.
pub fn usd_acct(v: Minor) -> String {
    if v < 0 { format!("(${})", fmt_amount(-v, 2)) } else { format!("${}", fmt_amount(v, 2)) }
}

/// Parse a typed amount into minor units without floating point.
/// Accepts "$1,234.5", "-12", "(12.00)", "  7 ". Rejects more decimals than the currency allows.
pub fn parse_amount(input: &str, decimals: u32) -> Result<Minor, String> {
    let mut s: String = input.trim().chars().filter(|c| !matches!(c, ',' | '$' | ' ' | '€' | '£' | '¥')).collect();
    if s.is_empty() {
        return Err("Enter an amount".into());
    }
    let mut neg = false;
    if s.starts_with('(') && s.ends_with(')') {
        neg = true;
        s = s[1..s.len() - 1].to_string();
    }
    if let Some(rest) = s.strip_prefix('-') {
        neg = !neg;
        s = rest.to_string();
    }
    let (whole, frac) = match s.split_once('.') {
        Some((w, f)) => (w.to_string(), f.to_string()),
        None => (s.clone(), String::new()),
    };
    if whole.is_empty() && frac.is_empty() {
        return Err("Enter an amount".into());
    }
    if !whole.chars().all(|c| c.is_ascii_digit()) || !frac.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("'{}' is not a number", input.trim()));
    }
    if frac.len() as u32 > decimals {
        return Err(format!("At most {decimals} decimal places"));
    }
    let scale = 10i128.pow(decimals);
    let w: i128 = if whole.is_empty() { 0 } else { whole.parse::<i128>().map_err(|_| "Amount too large".to_string())? };
    let mut f: i128 = if frac.is_empty() { 0 } else { frac.parse::<i128>().unwrap_or(0) };
    for _ in frac.len() as u32..decimals {
        f *= 10;
    }
    let total = w.checked_mul(scale).and_then(|x| x.checked_add(f)).ok_or("Amount too large")?;
    if total > i64::MAX as i128 / 4 {
        return Err("Amount too large".into());
    }
    let total = total as i64;
    Ok(if neg { -total } else { total })
}

/// Rates are stored in parts-per-million (6.25% = 62_500). Rounds half away from zero.
pub fn apply_rate_ppm(amount: Minor, ppm: i64) -> Minor {
    let p = amount as i128 * ppm as i128;
    let q = p / 1_000_000;
    let r = p % 1_000_000;
    let adj = if r.abs() * 2 >= 1_000_000 { p.signum() } else { 0 };
    (q + adj) as i64
}

/// `a * num / den`, rounded half away from zero, in i128.
pub fn mul_div(a: Minor, num: i64, den: i64) -> Minor {
    if den == 0 {
        return 0;
    }
    let p = a as i128 * num as i128;
    let d = den as i128;
    let q = p / d;
    let r = p % d;
    let adj = if r.abs() * 2 >= d.abs() { p.signum() * d.signum() } else { 0 };
    (q + adj) as i64
}

/// Split a total into `n` parts; the rounding remainder goes into the last part,
/// so the parts always sum to exactly the total.
pub fn split_even(total: Minor, n: usize) -> Vec<Minor> {
    if n == 0 {
        return vec![];
    }
    let base = total / n as i64;
    let mut v = vec![base; n];
    let used = base * n as i64;
    v[n - 1] += total - used;
    v
}

/// "6.25%" from ppm.
pub fn fmt_ppm_pct(ppm: i64) -> String {
    // ppm / 10_000 = percent
    let whole = ppm / 10_000;
    let frac = (ppm % 10_000).abs();
    let mut f = format!("{frac:04}");
    while f.ends_with('0') && f.len() > 2 {
        f.pop();
    }
    format!("{whole}.{f}%")
}

/// Parse "6.25" (percent) into ppm.
pub fn parse_pct_ppm(s: &str) -> Result<i64, String> {
    let s = s.trim().trim_end_matches('%');
    parse_amount(s, 4).map_err(|e| e.replace("decimal places", "decimal places in a percentage"))
}

/// For drawing charts only. Never used in accounting arithmetic.
pub fn to_display_f32(v: Minor, decimals: u32) -> f32 {
    (v as f64 / 10f64.powi(decimals as i32)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_parses_without_floats() {
        assert_eq!(fmt_amount(123456789, 2), "1,234,567.89");
        assert_eq!(fmt_amount(-5, 2), "-0.05");
        assert_eq!(fmt_amount(1500, 0), "1,500");
        assert_eq!(fmt_amount(1234, 3), "1.234");
        assert_eq!(usd_acct(-10000), "($100.00)");
        assert_eq!(parse_amount("$1,234.5", 2), Ok(123450));
        assert_eq!(parse_amount("(12.00)", 2), Ok(-1200));
        assert_eq!(parse_amount("0.1", 2), Ok(10));
        assert_eq!(parse_amount("0.2", 2).unwrap() + parse_amount("0.1", 2).unwrap(), 30);
        assert!(parse_amount("1.234", 2).is_err());
        assert_eq!(parse_amount("1.234", 3), Ok(1234));
        assert_eq!(parse_amount("1500", 0), Ok(1500));
        assert!(parse_amount("abc", 2).is_err());
    }

    #[test]
    fn rates_and_splits_are_exact() {
        assert_eq!(apply_rate_ppm(10000, 62_500), 625);
        assert_eq!(apply_rate_ppm(1999, 62_500), 125); // 124.9375 -> 125
        assert_eq!(apply_rate_ppm(-1999, 62_500), -125);
        let parts = split_even(7499, 12);
        assert_eq!(parts.iter().sum::<i64>(), 7499);
        assert_eq!(parts[0], 624);
        assert_eq!(parts[11], 7499 - 624 * 11);
        assert_eq!(fmt_ppm_pct(62_500), "6.25%");
        assert_eq!(parse_pct_ppm("6.25"), Ok(62_500));
        assert_eq!(mul_div(1000, 1, 3), 333);
    }
}
