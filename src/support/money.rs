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
