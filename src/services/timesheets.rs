//! Time entry rules shared by the HTTP handlers and reports.
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, query};

#[derive(db::FromRow)]
pub struct EncryptedEntryDescription {
    pub id: i64,
    pub firm_id: i64,
    pub description: Encrypted<String>,
}

/// Strict duration grammar: minutes, H:MM, or HhMM (the minute component is exactly two digits).
pub fn parse_duration(value: &str) -> Option<i32> {
    let value = value.trim();
    let minutes = if let Some((hours, minutes)) = value.split_once(':') {
        if minutes.len() != 2
            || !hours.bytes().all(|byte| byte.is_ascii_digit())
            || !minutes.bytes().all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        let minute_component = minutes.parse::<i32>().ok()?;
        if minute_component >= 60 {
            return None;
        }
        hours
            .parse::<i32>()
            .ok()?
            .checked_mul(60)?
            .checked_add(minute_component)?
    } else if let Some((hours, minutes)) = value.split_once('h') {
        if minutes.is_empty() {
            if hours.is_empty() || !hours.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            hours.parse::<i32>().ok()?.checked_mul(60)?
        } else {
            if minutes.len() != 2
                || !hours.bytes().all(|byte| byte.is_ascii_digit())
                || !minutes.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            let minute_component = minutes.parse::<i32>().ok()?;
            if minute_component >= 60 {
                return None;
            }
            hours
                .parse::<i32>()
                .ok()?
                .checked_mul(60)?
                .checked_add(minute_component)?
        }
    } else {
        if !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        value.parse::<i32>().ok()?
    };
    (1..=1440).contains(&minutes).then_some(minutes)
}

/// Round positive cent-minute products to the nearest cent, ties upward (integer half-up).
pub fn amount_cents(rate_cents: i64, minutes: i32) -> Option<i64> {
    if rate_cents < 0 || !(1..=1440).contains(&minutes) {
        return None;
    }
    let numerator = i128::from(rate_cents).checked_mul(i128::from(minutes))?;
    let rounded = numerator.checked_add(30)?.checked_div(60)?;
    i64::try_from(rounded).ok()
}

pub fn csv_cell(value: &str) -> String {
    let escaped = if value
        .chars()
        .next()
        .is_some_and(|c| matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r'))
    {
        format!("'{value}")
    } else {
        value.to_string()
    };
    format!("\"{}\"", escaped.replace('"', "\"\""))
}

pub fn encrypt_description(description: &str) -> laravel::Result<String> {
    crypt::encrypt_string(description)
}

pub async fn rotate_descriptions() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.timesheets_key_rotation = 'on'")
            .statement()
            .await?;
        let mut after_id = 0;
        let mut rotated = 0;
        loop {
            let rows = tx
                .query(
                    "SELECT id, firm_id, description FROM time_entries WHERE id > $1
                     ORDER BY id LIMIT 100 FOR UPDATE",
                )
                .bind(after_id)
                .select_as::<EncryptedEntryDescription>()
                .await?;
            if rows.is_empty() {
                return Ok(rotated);
            }
            for row in rows {
                after_id = row.id;
                if row.description.uses_previous_key() {
                    let plaintext = row.description.as_str().to_string();
                    let ciphertext = encrypt_description(&plaintext)?;
                    tx.query("UPDATE time_entries SET description = $1 WHERE firm_id = $2 AND id = $3")
                        .bind(ciphertext)
                        .bind(row.firm_id)
                        .bind(row.id)
                        .update()
                        .await?;
                    rotated += 1;
                }
            }
        }
    })
    .await
}

/// Total-hour formatting preserves whole and fractional hours without floating point.
pub fn format_hours(minutes: i64) -> String {
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

pub async fn rate_for_entry(firm_id: i64, legal_case_id: i64, membership_id: i64) -> laravel::Result<Option<i64>> {
    query!(
        "SELECT CASE WHEN c.billing_mode = 'blended' THEN c.blended_rate_cents
            ELSE COALESCE(o.rate_cents, fu.default_hourly_rate_cents) END
         FROM firm_user fu
         JOIN legal_cases lc ON lc.firm_id = fu.firm_id AND lc.id = {legal_case_id}
         LEFT JOIN case_billing_configs c ON c.firm_id = lc.firm_id AND c.legal_case_id = lc.id
         LEFT JOIN case_rate_overrides o ON o.firm_id = lc.firm_id AND o.legal_case_id = lc.id AND o.rate_band_id = fu.rate_band_id
         WHERE fu.firm_id = {firm_id} AND fu.id = {membership_id}"
    )
    .scalar::<Option<i64>>()
    .await
    .map(Option::flatten)
}

pub async fn band_code_for_membership(firm_id: i64, membership_id: i64) -> laravel::Result<Option<String>> {
    query!(
        "SELECT rb.code FROM firm_user fu JOIN rate_bands rb ON rb.firm_id = fu.firm_id AND rb.id = fu.rate_band_id
         WHERE fu.firm_id = {firm_id} AND fu.id = {membership_id}"
    )
    .scalar::<String>()
    .await
}

pub fn status_label(status: &str) -> &'static str {
    match status {
        "rascunho" => "Rascunho",
        "enviado" => "Enviado",
        "aprovado" => "Aprovado",
        "faturado" => "Faturado",
        _ => "Desconhecido",
    }
}

#[cfg(test)]
mod tests {
    use super::{amount_cents, csv_cell, format_hours, parse_duration};

    #[test]
    fn strict_duration_formats_and_bounds() {
        assert_eq!(parse_duration("1h30"), Some(90));
        assert_eq!(parse_duration("1:30"), Some(90));
        assert_eq!(parse_duration("90"), Some(90));
        assert_eq!(parse_duration("24:00"), Some(1440));
        assert_eq!(parse_duration("1:3"), None);
        assert_eq!(parse_duration("1h3"), None);
        assert_eq!(parse_duration("1.5"), None);
        assert_eq!(parse_duration("0"), None);
        assert_eq!(parse_duration("24:01"), None);
        assert_eq!(parse_duration("1:60"), None);
        assert_eq!(parse_duration("1h99"), None);
        assert_eq!(parse_duration("+1h"), None);
        assert_eq!(parse_duration("-30"), None);
    }

    #[test]
    fn half_up_amount_rounding_uses_integer_math() {
        assert_eq!(amount_cents(35_000, 50), Some(29_167));
        assert_eq!(amount_cents(35_000, 1), Some(583));
        assert_eq!(format_hours(90), "1:30");
    }

    #[test]
    fn csv_cells_escape_formula_prefixes_and_quotes() {
        assert_eq!(csv_cell("=1+1"), "\"'=1+1\"");
        assert_eq!(csv_cell("-1"), "\"'-1\"");
        assert_eq!(csv_cell("a\"b"), "\"a\"\"b\"");
    }
}
