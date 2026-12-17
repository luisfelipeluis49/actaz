use super::*;

pub(super) async fn lock_firm(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

pub(super) async fn ensure_client(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let kind = tx
        .query("SELECT contact_type FROM contacts WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if kind != "client" {
        return Err(field_error("contact_id", "Selecione um cliente."));
    }
    Ok(())
}

pub(super) async fn ensure_case_client(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    case_id: i64,
    contact_id: i64,
) -> laravel::Result<()> {
    let linked = tx
        .query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(case_id)
        .scalar::<Option<i64>>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if linked != Some(contact_id) {
        return Err(field_error(
            "legal_case_id",
            "O processo deve pertencer ao cliente selecionado.",
        ));
    }
    Ok(())
}

pub(super) fn category(categories: &[(i64, String)], code: &str) -> Option<i64> {
    categories.iter().find(|row| row.1 == code).map(|row| row.0)
}

pub(super) fn field_error(field: &str, message: &str) -> laravel::Error {
    crate::services::crm_funnel::field_error(field, message)
}

pub(super) async fn audit(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    action: &str,
    subject: &str,
    id: i64,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    tx.query("INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES($1,$2,$3,$4,$5,$6,now())")
        .bind(firm_id).bind(user_id).bind(action).bind(subject).bind(id).bind(metadata).insert().await?;
    Ok(())
}
