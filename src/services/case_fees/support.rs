use super::*;

pub(super) async fn require_member(tx: &mut Transaction<'_>, firm_id: i64, membership_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firm_user WHERE firm_id=$1 AND id=$2 AND active")
        .bind(firm_id)
        .bind(membership_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

pub(super) async fn require_contact(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    kind: &str,
) -> laravel::Result<()> {
    let contact = tx
        .query("SELECT contact_type FROM contacts WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if kind == "client" && contact != "client" {
        return Err(laravel::abort(404));
    }
    Ok(())
}

pub(super) async fn lock_firm(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

pub(super) async fn audit_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    action: &str,
    subject_type: &str,
    subject_id: i64,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    tx.query("INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES($1,$2,$3,$4,$5,$6,now())")
        .bind(firm_id).bind(user_id).bind(action).bind(subject_type).bind(subject_id).bind(metadata).insert().await?;
    Ok(())
}

pub(super) fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut error = InvalidInput::new();
    error.add(field, message);
    error.into()
}
