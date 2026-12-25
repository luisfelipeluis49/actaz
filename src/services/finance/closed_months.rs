//! What a closed month refuses (#519, ADR 0100). The triggers of the database refuse the same; these checks come first
//! and answer at the field of the form.

use laravel::db::{self, Transaction};

use super::{invalid_field, today};

const MONTHS: [&str; 12] = [
    "janeiro",
    "fevereiro",
    "março",
    "abril",
    "maio",
    "junho",
    "julho",
    "agosto",
    "setembro",
    "outubro",
    "novembro",
    "dezembro",
];

/// `2027-06-15` is "junho de 2027".
pub fn month_name(day: &str) -> String {
    let month = day.get(5..7).and_then(|month| month.parse::<usize>().ok());
    let name = month.and_then(|month| MONTHS.get(month.wrapping_sub(1)));
    name.map_or_else(
        || day.to_owned(),
        |name| format!("{name} de {}", day.get(..4).unwrap_or_default()),
    )
}

/// The first day of the month of `day`.
pub fn first_of_month(day: &str) -> String {
    format!("{}-01", day.get(..7).unwrap_or(day))
}

/// The closed months of the firm, first days, newest first.
pub async fn closed_months(firm_id: i64) -> laravel::Result<Vec<String>> {
    let rows = db::query!(
        "SELECT month::text FROM finance_month_closures WHERE firm_id = {firm_id} AND reopened_at IS NULL ORDER BY month DESC"
    )
    .select_as::<(String,)>()
    .await?;
    Ok(rows.into_iter().map(|row| row.0).collect())
}

/// Whether the month of `day` is closed. Holds the firm, so that nobody closes the month before this transaction ends.
pub(crate) async fn is_closed_tx(tx: &mut Transaction<'_>, firm_id: i64, day: &str) -> laravel::Result<bool> {
    let closed = tx
        .query("SELECT finance_month_is_closed($1, $2::date)")
        .bind(firm_id)
        .bind(day)
        .scalar::<bool>()
        .await?;
    Ok(closed.unwrap_or(false))
}

/// The only way out for what belongs to its month and has no date to choose.
pub(crate) const ASK_ADMINISTRATOR: &str = "Peça a um administrador para reabrir o mês.";

/// Refuses a date of a closed month at the field of the form.
pub(crate) async fn ensure_open_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    field: &str,
    day: &str,
) -> laravel::Result<()> {
    let way_out = "Use um mês aberto ou peça a um administrador para reabrir o mês.";
    ensure_open_or_tx(tx, firm_id, (field, day), way_out).await
}

/// As [`ensure_open_tx`], with another way out.
pub(crate) async fn ensure_open_or_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    (field, day): (&str, &str),
    way_out: &str,
) -> laravel::Result<()> {
    if is_closed_tx(tx, firm_id, day).await? {
        return Err(closed_month_error(field, day, way_out));
    }
    Ok(())
}

/// Clients' money is posted on the day it moved. In a closed month the real day goes to `note`, a text of the form.
pub(crate) async fn ensure_open_for_client_money_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    (field, day): (&str, &str),
    note: &str,
) -> laravel::Result<()> {
    let way_out = format!(
        "Use uma data de um mês aberto e escreva a data real {note}, ou peça a um administrador para reabrir o mês."
    );
    ensure_open_or_tx(tx, firm_id, (field, day), &way_out).await
}

/// The fee of an invoice belongs to its competence month, and the withheld taxes to the day of issue.
pub(crate) async fn ensure_emission_open_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    competence_month: &str,
    issued_on: &str,
) -> laravel::Result<()> {
    ensure_open_tx(tx, firm_id, "issued_on", issued_on).await?;
    let way_out = "Faça o rascunho com um mês aberto ou peça a um administrador para reabrir o mês.";
    ensure_open_or_tx(tx, firm_id, ("issued_on", competence_month), way_out).await
}

/// "Junho de 2027 está fechado.", and what the person can do.
pub(crate) fn closed_month_error(field: &str, day: &str, way_out: &str) -> laravel::Error {
    let name = month_name(day);
    let (first, rest) = name.split_at(name.chars().next().map_or(0, char::len_utf8));
    let message = format!("{}{rest} está fechado. {way_out}", first.to_uppercase());
    invalid_field(field, &message)
}

/// The month in which something is booked, and the closed month that it corrects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Booking {
    pub(crate) month: String,
    pub(crate) corrects: Option<String>,
}

/// For what ActaZ books from another record: `month` while it is open, and otherwise the month of `fallback_day` with a
/// reference to the closed one.
pub(crate) async fn booking_month_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    month: &str,
    fallback_day: &str,
) -> laravel::Result<Booking> {
    let closed = is_closed_tx(tx, firm_id, month).await?;
    Ok(Booking {
        month: first_of_month(if closed { fallback_day } else { month }),
        corrects: closed.then(|| first_of_month(month)),
    })
}

/// The day on which a payment is booked: its own, or today when its month is closed.
pub(crate) async fn booking_day_tx(tx: &mut Transaction<'_>, firm_id: i64, day: &str) -> laravel::Result<String> {
    if is_closed_tx(tx, firm_id, day).await? {
        return Ok(today()?.to_string());
    }
    Ok(day.to_owned())
}
