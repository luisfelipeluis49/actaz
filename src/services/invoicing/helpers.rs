use laravel::db::Transaction;
use laravel::time::civil::Date;
use laravel::validation::InvalidInput;
use serde_json::json;

pub(super) fn valid_month(value: &str) -> bool {
    value.len() == 10
        && value.ends_with("-01")
        && value[..7]
            .chars()
            .enumerate()
            .all(|(i, c)| if i == 4 { c == '-' } else { c.is_ascii_digit() })
}
pub(super) fn valid_date(value: &str) -> bool {
    value.len() == 10
        && value
            .chars()
            .enumerate()
            .all(|(i, c)| if i == 4 || i == 7 { c == '-' } else { c.is_ascii_digit() })
}
/// The due date and the issue date (today in Sao Paulo by default). Both must be real days, and the invoice cannot
/// be due before it is issued.
pub(super) fn valid_dates<'a>(due_on: Option<&'a str>, issued_on: Option<&str>) -> laravel::Result<(&'a str, String)> {
    let due_on = due_on.ok_or_else(|| field_error("due_on", "Informe uma data de vencimento válida."))?;
    let issued_on = match issued_on {
        Some(date) => date.to_string(),
        None => laravel::now().in_tz("America/Sao_Paulo")?.date().to_string(),
    };
    let due = real_day(due_on, "due_on", "Informe uma data de vencimento válida.")?;
    let issued = real_day(&issued_on, "issued_on", "Informe uma data de emissão válida.")?;
    if due < issued {
        return Err(field_error(
            "due_on",
            "O vencimento não pode ser antes da data de emissão.",
        ));
    }
    Ok((due_on, issued_on))
}

fn real_day(value: &str, field: &str, message: &str) -> laravel::Result<Date> {
    let day = value.parse::<Date>().ok().filter(|_| valid_date(value));
    day.ok_or_else(|| field_error(field, message))
}
pub(super) fn month_ref(value: &str) -> String {
    let mut parts = value.split('-');
    let year = parts.next().unwrap_or("0000");
    let month = parts.next().unwrap_or("01");
    format!("{month}/{year}")
}
/// Takes the firm alone, before any other row. Finance numbers and books one thing at a time.
pub async fn lock_firm(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))
        .map(|_| ())
}
pub(super) async fn member_id(tx: &mut Transaction<'_>, firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    tx.query("SELECT id FROM firm_user WHERE firm_id=$1 AND user_id=$2 AND active=true")
        .bind(firm_id)
        .bind(user_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}
pub(super) async fn audit_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    action: &str,
    id: i64,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    tx.query("INSERT INTO activity_log (firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES ($1,$2,$3,'Invoice',$4,$5,now())")
        .bind(firm_id).bind(user_id).bind(action).bind(id).bind(metadata).insert().await?;
    Ok(())
}

pub(super) async fn audit_contact_classification_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    contact_id: i64,
    kind: &str,
) -> laravel::Result<()> {
    tx.query("INSERT INTO activity_log (firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES ($1,$2,'finance.invoice.client_classified','Contact',$3,$4,now())")
        .bind(firm_id)
        .bind(user_id)
        .bind(contact_id)
        .bind(json!({"kind":kind}))
        .insert()
        .await?;
    Ok(())
}
pub fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
