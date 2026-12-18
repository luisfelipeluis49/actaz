use laravel::time::ToSpan;
use laravel::time::civil::Date;

use super::{MAX_LEAD_DAYS, MAX_LEAD_TIMES, OVERDUE_PERIOD_DAYS};
use crate::models::document_obligation::{
    DEFAULT_LEAD_DAYS, DocumentObligation, RECURRENCE_CUSTOM_DAYS, RECURRENCE_MONTHLY, RECURRENCE_NONE,
    RECURRENCE_YEARLY,
};

// ---------------------------------------------------------------------------------------------------------------------
// Civil-date arithmetic (pure; unit tested in tests/document_obligations.rs)
// ---------------------------------------------------------------------------------------------------------------------

/// Proleptic Gregorian day number, so differences in days are exact and never depend on the time zone.
fn day_number(date: Date) -> i64 {
    let (year, month, day) = (i64::from(date.year()), i64::from(date.month()), i64::from(date.day()));
    let a = (14 - month) / 12;
    let y = year + 4800 - a;
    let m = month + 12 * a - 3;
    day + (153 * m + 2) / 5 + 365 * y + y / 4 - y / 100 + y / 400 - 32045
}

/// Whole civil days from `from` to `to` (negative when `to` is earlier).
pub fn days_between(from: Date, to: Date) -> i64 {
    day_number(to) - day_number(from)
}

/// Moves `anchor` by `months` calendar months, keeping its day number when the target month has it and otherwise
/// clamping to the month's last day (31 Jan + 1 month = 28/29 Feb; 29 Feb + 12 months = 28 Feb of a common year).
/// Unlike Civil Code art. 132 §3º, it never rolls into the next month, because a renewal must not slip past its month.
pub fn add_months_clamped(anchor: Date, months: i64) -> Date {
    let total = i64::from(anchor.year()) * 12 + (i64::from(anchor.month()) - 1) + months;
    let year = total.div_euclid(12);
    let month = total.rem_euclid(12) + 1;
    let (Ok(year), Ok(month)) = (i16::try_from(year), i8::try_from(month)) else {
        return anchor;
    };
    let Ok(first) = Date::new(year, month, 1) else {
        return anchor;
    };
    let day = anchor.day().min(first.last_of_month().day());
    Date::new(year, month, day).unwrap_or(anchor)
}

/// The due date of occurrence `index` (0 is the first one) of a series, always computed from the series start.
/// `None` when the occurrence falls after `ends_on` or the date is out of range.
pub fn occurrence_due_on(
    series_start: Date,
    recurrence_kind: &str,
    interval_days: Option<i32>,
    index: i32,
    ends_on: Option<Date>,
) -> Option<Date> {
    if index < 0 {
        return None;
    }
    let index = i64::from(index);
    let due = match recurrence_kind {
        RECURRENCE_NONE if index == 0 => Some(series_start),
        RECURRENCE_NONE => None,
        RECURRENCE_MONTHLY => Some(add_months_clamped(series_start, index)),
        RECURRENCE_YEARLY => Some(add_months_clamped(series_start, index * 12)),
        RECURRENCE_CUSTOM_DAYS => {
            let interval = i64::from(interval_days?);
            series_start.checked_add((interval * index).days()).ok()
        }
        _ => None,
    }?;
    match ends_on {
        Some(end) if due > end => None,
        _ => Some(due),
    }
}

/// The alert slot that applies on `today` for an obligation due on `due_on`, or `None` when no alert is due.
///
/// - Before the due date: the tightest configured lead time that still covers the days left. An obligation created
///   five days out gets the 7-day alert once, never the 30- and 15-day ones too.
/// - On the due date: slot `0`.
/// - After it: one slot per started week of delay (`-1` for days 1 to 7 overdue, `-2` for days 8 to 14, ...), so an
///   overdue obligation repeats once a week until it is closed.
pub fn alert_slot(due_on: Date, today: Date, leads: &[i64]) -> Option<i64> {
    let days_until = days_between(today, due_on);
    if days_until < 0 {
        let days_overdue = -days_until;
        return Some(-((days_overdue + OVERDUE_PERIOD_DAYS - 1) / OVERDUE_PERIOD_DAYS));
    }
    if days_until == 0 {
        return Some(0);
    }
    leads.iter().copied().filter(|lead| *lead >= days_until).min()
}

/// Parses the lead times of an obligation: comma-separated whole days from 1 to 90, at most six, stored ascending.
pub fn parse_lead_days(text: &str) -> Result<Vec<i64>, &'static str> {
    let mut values = Vec::new();
    for part in text.split(',').map(str::trim).filter(|part| !part.is_empty()) {
        let value: i64 = part
            .parse()
            .map_err(|_| "Informe os avisos em dias, separados por vírgula.")?;
        if !(1..=MAX_LEAD_DAYS).contains(&value) {
            return Err("Cada aviso deve ficar entre 1 e 90 dias antes do vencimento.");
        }
        if !values.contains(&value) {
            values.push(value);
        }
    }
    if values.is_empty() {
        return Err("Informe ao menos um aviso em dias.");
    }
    if values.len() > MAX_LEAD_TIMES {
        return Err("Informe no máximo seis avisos.");
    }
    values.sort_unstable();
    Ok(values)
}

/// The lead times stored on a record, falling back to the default when the text is malformed (never expected).
pub fn leads_of(obligation: &DocumentObligation) -> Vec<i64> {
    parse_lead_days(&obligation.lead_days)
        .or_else(|_| parse_lead_days(DEFAULT_LEAD_DAYS))
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------------------------------
// Labels
// ---------------------------------------------------------------------------------------------------------------------

/// pt-BR label of an obligation kind (the translation layer for the notification text and the page).
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "vencimento_documento" => "Vencimento de documento",
        "renovacao_contrato" => "Renovação de contrato",
        "validade_procuracao" => "Validade de procuração",
        "validade_certidao" => "Validade de certidão",
        "obrigacao_pagamento" => "Obrigação de pagamento",
        "obrigacao_entrega" => "Obrigação de entrega",
        _ => "Outro vencimento",
    }
}

fn format_date(date: Date) -> String {
    format!("{:02}/{:02}/{:04}", date.day(), date.month(), date.year())
}

/// Notification text: the kind, the due date and the days left. Never the title, notes or document content (ADR 0067).
pub(super) fn alert_body(days_until: i64, due_on: Date) -> String {
    let date = format_date(due_on);
    match days_until {
        0 => format!("Vence hoje ({date})."),
        n if n > 0 => format!("Vence em {n} {} ({date}).", if n == 1 { "dia" } else { "dias" }),
        n => {
            let overdue = -n;
            format!(
                "Vencido em {date}, há {overdue} {}.",
                if overdue == 1 { "dia" } else { "dias" }
            )
        }
    }
}
