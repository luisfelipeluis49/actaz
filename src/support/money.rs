use serde::{Deserialize, Serialize};

/// Monetary value stored in integer minor units (cents) with an ISO 4217 currency code.
/// Floats are prohibited for currency across ActaZ (see ADR 0008).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Money {
    pub cents: i64,
    pub currency: String,
}

impl Money {
    pub fn brl(cents: i64) -> Self {
        Self {
            cents,
            currency: "BRL".to_string(),
        }
    }

    pub fn format_pt_br(&self) -> String {
        let sign = if self.cents < 0 { "-" } else { "" };
        let abs = self.cents.unsigned_abs();
        let whole = abs / 100;
        let frac = abs % 100;

        let whole_str = whole.to_string();
        let mut grouped = String::with_capacity(whole_str.len() + whole_str.len() / 3);
        for (idx, ch) in whole_str.chars().rev().enumerate() {
            if idx > 0 && idx % 3 == 0 {
                grouped.push('.');
            }
            grouped.push(ch);
        }
        let formatted_whole: String = grouped.chars().rev().collect();

        if self.currency == "BRL" {
            format!("{sign}R$ {formatted_whole},{frac:02}")
        } else {
            format!("{sign}{} {formatted_whole},{frac:02}", self.currency)
        }
    }
}

/// Parses a pt-BR amount typed by a user ("R$ 1.234,56", "1234,5", "1.000") into cents.
///
/// The comma is the decimal separator and dots only group thousands, so "1.234" is one thousand
/// two hundred and thirty-four reais. Negative amounts and more than two decimals are rejected.
pub fn parse_brl_cents(input: &str) -> Option<i64> {
    let text = input.trim();
    let text = text.strip_prefix("R$").unwrap_or(text).trim();
    let (whole, fraction) = match text.split_once(',') {
        Some((whole, fraction)) => (whole, fraction),
        None => (text, ""),
    };

    if whole.is_empty() || fraction.len() > 2 || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    let groups: Vec<&str> = whole.split('.').collect();
    let grouped_ok = groups.len() == 1
        || (!groups[0].is_empty() && groups[0].len() <= 3 && groups[1..].iter().all(|g| g.len() == 3));
    if !grouped_ok || !groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }

    let reais: i64 = groups.concat().parse().ok()?;
    let cents: i64 = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<i64>().ok()? * 10,
        _ => fraction.parse().ok()?,
    };

    reais.checked_mul(100)?.checked_add(cents)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pt_br_amounts_into_cents() {
        assert_eq!(parse_brl_cents("1.234,56"), Some(123_456));
        assert_eq!(parse_brl_cents("R$ 1.234,56"), Some(123_456));
        assert_eq!(parse_brl_cents("1234,5"), Some(123_450));
        assert_eq!(parse_brl_cents("1.000"), Some(100_000));
        assert_eq!(parse_brl_cents("0,99"), Some(99));
        assert_eq!(parse_brl_cents("1.000.000,00"), Some(100_000_000));
    }

    #[test]
    fn rejects_ambiguous_or_invalid_amounts() {
        for input in [
            "", "abc", "-10,00", "1234.56", "1,234", "1.23,00", "12,345", ",50", "1.2345",
        ] {
            assert_eq!(parse_brl_cents(input), None, "{input:?}");
        }
    }

    #[test]
    fn formats_cents_round_trip() {
        let money = Money::brl(123_456);
        assert_eq!(money.format_pt_br(), "R$ 1.234,56");
        assert_eq!(parse_brl_cents(&money.format_pt_br()), Some(123_456));
    }
}
