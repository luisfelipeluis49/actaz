use laravel::db::{self};

use super::*;

/// The cash book: what came in and went out up to today. An entry dated later is forecast.
pub async fn book(firm_id: i64, from: &str, until: &str) -> laravel::Result<Vec<BookRow>> {
    let today = today()?;
    db::query!(
        "SELECT c.code AS category_code, c.name AS category_name, e.direction,
        SUM(e.amount_cents)::text AS total_cents
        FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
        WHERE e.firm_id = {firm_id} AND e.occurred_on >= ({from} || '-01')::date
          AND e.occurred_on < (({until} || '-01')::date + INTERVAL '1 month') AND e.occurred_on <= {today}::date
          AND c.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal')
        GROUP BY c.code, c.name, e.direction ORDER BY c.name, e.direction"
    )
    .select_as::<BookRow>()
    .await
}

/// Strict pt-BR currency parser used by finance entry and transfer forms (rules 8 and 20).
pub fn parse_brl_cents(value: &str) -> Option<i64> {
    let value = value.trim();
    let (reais, cents) = value
        .split_once(',')
        .map_or((value, ""), |(reais, cents)| (reais, cents));
    if (value.contains(',') && cents.is_empty()) || cents.len() > 2 || !cents.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let digits = if reais.bytes().all(|byte| byte.is_ascii_digit()) {
        reais.to_owned()
    } else {
        let groups = reais.split('.').collect::<Vec<_>>();
        if groups.len() < 2
            || !(1..=3).contains(&groups[0].len())
            || !groups[0].bytes().all(|byte| byte.is_ascii_digit())
            || groups[1..]
                .iter()
                .any(|group| group.len() != 3 || !group.bytes().all(|byte| byte.is_ascii_digit()))
        {
            return None;
        }
        groups.concat()
    };
    if digits.is_empty() {
        return None;
    }
    let reais = digits.parse::<i128>().ok()?;
    let cents = if cents.is_empty() {
        0
    } else if cents.len() == 1 {
        cents.parse::<i128>().ok()?.checked_mul(10)?
    } else {
        cents.parse::<i128>().ok()?
    };
    i64::try_from(reais.checked_mul(100)?.checked_add(cents)?).ok()
}

pub fn checked_total(rows: &[BookRow], direction: &str) -> Option<String> {
    rows.iter()
        .filter(|row| row.direction == direction)
        .try_fold(0_i128, |total, row| {
            total.checked_add(row.total_cents.parse::<i128>().ok()?)
        })
        .map(|total| total.to_string())
}
