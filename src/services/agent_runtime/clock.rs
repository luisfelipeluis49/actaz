//! Dates as the agents and the people who read them see them (#393): São Paulo days, with the weekday spelled out.

use laravel::time::ToSpan;
use laravel::time::civil::{Date, Weekday};

use crate::http::handlers::agenda::TIMEZONE;

pub fn weekday_pt(date: Date) -> &'static str {
    match date.weekday() {
        Weekday::Monday => "segunda-feira",
        Weekday::Tuesday => "terça-feira",
        Weekday::Wednesday => "quarta-feira",
        Weekday::Thursday => "quinta-feira",
        Weekday::Friday => "sexta-feira",
        Weekday::Saturday => "sábado",
        Weekday::Sunday => "domingo",
    }
}

/// `terça-feira, 22/12/2026`.
pub fn long_date_pt(date: Date) -> String {
    format!("{}, {}", weekday_pt(date), date.strftime("%d/%m/%Y"))
}

/// Closes every agent's instructions. "Sexta" and "amanhã" mean nothing to a model that does not know today's date.
///
/// The PII gate can take a date for the start of a phone number when another number follows it after only a space or a
/// hyphen, so every date here is followed by a comma, a bracket or a semicolon.
pub fn date_note() -> String {
    let Ok(now) = laravel::now().in_tz(TIMEZONE) else {
        return String::new();
    };
    let today = now.date();
    let next_days: Vec<String> = (1..=7)
        .map(|days| today.saturating_add(i64::from(days).days()))
        .map(|date| format!("{} = {date}", weekday_pt(date)))
        .collect();
    format!(
        "Hoje é {} (data ISO {today}), {} no horário de Brasília. Próximos dias: {}. Use estas datas só para entender \
         expressões como \"hoje\", \"amanhã\" e \"sexta\", nunca para calcular ou conferir prazos.",
        long_date_pt(today),
        now.strftime("%H:%M"),
        next_days.join("; "),
    )
}
