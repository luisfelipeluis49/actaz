use super::*;

/// Rotates encrypted fields in `document_requirements` and `document_validation_results` (`sealed:rotate-keys`).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    let requirements = db::transaction(async |tx| rotate_requirements(tx).await).await?;
    let results = db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.document_validation_key_rotation = 'on'")
            .statement()
            .await?;
        rotate_results(tx).await
    })
    .await?;
    Ok(requirements + results)
}

/// Re-encrypts `value` with the current key when it still uses the previous one.
fn reencrypt_if_stale(value: Option<&Encrypted<String>>) -> laravel::Result<Option<String>> {
    match value {
        Some(v) if v.uses_previous_key() => Ok(Some(crypt::encrypt_string(v.as_str())?)),
        _ => Ok(None),
    }
}

async fn rotate_requirements(tx: &mut db::Transaction<'_>) -> laravel::Result<u64> {
    let mut count = 0_u64;
    let mut cursor = 0_i64;
    loop {
        let rows: Vec<ReqEncryptedRow> = tx
            .query(
                "SELECT id, firm_id, label_encrypted, review_notes_encrypted
                 FROM document_requirements
                 WHERE id > $1
                 ORDER BY id ASC
                 LIMIT 100
                 FOR UPDATE",
            )
            .bind(cursor)
            .select_as()
            .await?;
        let Some(last) = rows.last() else {
            return Ok(count);
        };
        cursor = last.id;
        for row in rows {
            count += u64::from(rotate_requirement_row(tx, &row).await?);
        }
    }
}

async fn rotate_requirement_row(tx: &mut db::Transaction<'_>, row: &ReqEncryptedRow) -> laravel::Result<bool> {
    let new_label = reencrypt_if_stale(Some(&row.label_encrypted))?;
    let new_notes = reencrypt_if_stale(row.review_notes_encrypted.as_ref())?;
    if new_label.is_none() && new_notes.is_none() {
        return Ok(false);
    }
    tx.query(
        "UPDATE document_requirements
         SET label_encrypted = COALESCE($1, label_encrypted),
             review_notes_encrypted = COALESCE($2, review_notes_encrypted)
         WHERE firm_id = $3 AND id = $4",
    )
    .bind(new_label)
    .bind(new_notes)
    .bind(row.firm_id)
    .bind(row.id)
    .update()
    .await?;
    Ok(true)
}

async fn rotate_results(tx: &mut db::Transaction<'_>) -> laravel::Result<u64> {
    let mut count = 0_u64;
    let mut cursor = 0_i64;
    loop {
        let rows: Vec<ResEncryptedRow> = tx
            .query(
                "SELECT id, firm_id, issues_json_encrypted, summary_encrypted
                 FROM document_validation_results
                 WHERE id > $1
                 ORDER BY id ASC
                 LIMIT 100
                 FOR UPDATE",
            )
            .bind(cursor)
            .select_as()
            .await?;
        let Some(last) = rows.last() else {
            return Ok(count);
        };
        cursor = last.id;
        for row in rows {
            count += u64::from(rotate_result_row(tx, &row).await?);
        }
    }
}

async fn rotate_result_row(tx: &mut db::Transaction<'_>, row: &ResEncryptedRow) -> laravel::Result<bool> {
    let new_issues = reencrypt_if_stale(Some(&row.issues_json_encrypted))?;
    let new_summary = reencrypt_if_stale(row.summary_encrypted.as_ref())?;
    if new_issues.is_none() && new_summary.is_none() {
        return Ok(false);
    }
    tx.query(
        "UPDATE document_validation_results
         SET issues_json_encrypted = COALESCE($1, issues_json_encrypted),
             summary_encrypted = COALESCE($2, summary_encrypted)
         WHERE firm_id = $3 AND id = $4",
    )
    .bind(new_issues)
    .bind(new_summary)
    .bind(row.firm_id)
    .bind(row.id)
    .update()
    .await?;
    Ok(true)
}

#[derive(db::FromRow)]
struct ReqEncryptedRow {
    pub(super) id: i64,
    pub(super) firm_id: i64,
    pub(super) label_encrypted: Encrypted<String>,
    pub(super) review_notes_encrypted: Option<Encrypted<String>>,
}

#[derive(db::FromRow)]
struct ResEncryptedRow {
    pub(super) id: i64,
    pub(super) firm_id: i64,
    pub(super) issues_json_encrypted: Encrypted<String>,
    pub(super) summary_encrypted: Option<Encrypted<String>>,
}

/// Scrubs encrypted requirements and validation results for a case (on case sealing or case erasure).
/// Restores `actaz.erasure` after running so nested savepoint transactions (e.g. `#[laravel::test]`) never leak the GUC.
pub async fn scrub_for_case(firm_id: i64, legal_case_id: i64, placeholder: &str) -> laravel::Result<u64> {
    let scrubbed = Scrubbed::new(placeholder)?;

    let previous = db::query!("SELECT current_setting('actaz.erasure', true)")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .unwrap_or_default();
    db::query!("SELECT set_config('actaz.erasure', 'on', true)")
        .select_one()
        .await?;

    let result = scrub_case_rows(firm_id, legal_case_id, &scrubbed).await;

    let restore = if previous.is_empty() { "off" } else { previous.as_str() };
    let _ = db::query!("SELECT set_config('actaz.erasure', {restore}, true)")
        .select_one()
        .await;

    result
}

/// Encrypted placeholders written over scrubbed requirement and validation columns.
struct Scrubbed {
    text: String,
    issues: String,
}

impl Scrubbed {
    fn new(placeholder: &str) -> laravel::Result<Self> {
        Ok(Self {
            text: crypt::encrypt_string(placeholder)?,
            issues: crypt::encrypt_string(&serde_json::to_string(&vec![placeholder])?)?,
        })
    }
}

async fn scrub_case_rows(firm_id: i64, legal_case_id: i64, scrubbed: &Scrubbed) -> laravel::Result<u64> {
    let (scrubbed_text, scrubbed_issues) = (&scrubbed.text, &scrubbed.issues);
    let reqs = db::query!(
        "UPDATE document_requirements
         SET label_encrypted = {scrubbed_text},
             review_notes_encrypted = CASE WHEN review_notes_encrypted IS NOT NULL THEN {scrubbed_text} ELSE NULL END,
             updated_at = now()
         WHERE firm_id = {firm_id} AND legal_case_id = {legal_case_id}"
    )
    .update()
    .await?;

    let results = db::query!(
        "UPDATE document_validation_results r
         SET issues_json_encrypted = {scrubbed_issues},
             summary_encrypted = CASE WHEN r.summary_encrypted IS NOT NULL THEN {scrubbed_text} ELSE NULL END,
             detected_issue_date = NULL,
             detected_expiry_date = NULL
         FROM document_requirements req
         WHERE r.firm_id = req.firm_id
           AND r.requirement_id = req.id
           AND req.firm_id = {firm_id}
           AND req.legal_case_id = {legal_case_id}"
    )
    .update()
    .await?;

    Ok(reqs + results)
}

/// Scrubs or deletes document requirements and validation results for a contact (`crm_retention::process`).
/// Caller must run inside a transaction with `actaz.crm_erasure = 'on'`.
pub async fn scrub_for_contact(
    firm_id: i64,
    contact_id: i64,
    delete_rows: bool,
    placeholder: &str,
) -> laravel::Result<()> {
    if delete_rows {
        delete_contact_rows(firm_id, contact_id).await
    } else {
        scrub_contact_rows(firm_id, contact_id, &Scrubbed::new(placeholder)?).await
    }
}

async fn delete_contact_rows(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    db::query!(
        "DELETE FROM document_validation_results r
         USING document_requirements req
         WHERE r.firm_id = req.firm_id
           AND r.requirement_id = req.id
           AND req.firm_id = {firm_id}
           AND req.contact_id = {contact_id}"
    )
    .delete()
    .await?;
    db::query!(
        "DELETE FROM document_requirements
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .delete()
    .await?;
    Ok(())
}

async fn scrub_contact_rows(firm_id: i64, contact_id: i64, scrubbed: &Scrubbed) -> laravel::Result<()> {
    let (scrubbed_text, scrubbed_issues) = (&scrubbed.text, &scrubbed.issues);
    db::query!(
        "UPDATE document_requirements
         SET label_encrypted = {scrubbed_text},
             review_notes_encrypted = CASE WHEN review_notes_encrypted IS NOT NULL THEN {scrubbed_text} ELSE NULL END,
             updated_at = now()
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .update()
    .await?;

    db::query!(
        "UPDATE document_validation_results r
         SET issues_json_encrypted = {scrubbed_issues},
             summary_encrypted = CASE WHEN r.summary_encrypted IS NOT NULL THEN {scrubbed_text} ELSE NULL END,
             detected_issue_date = NULL,
             detected_expiry_date = NULL
         FROM document_requirements req
         WHERE r.firm_id = req.firm_id
           AND r.requirement_id = req.id
           AND req.firm_id = {firm_id}
           AND req.contact_id = {contact_id}"
    )
    .update()
    .await?;
    Ok(())
}

/// Scrubs personal review notes authored by a removed firm member.
/// Validation findings (`document_validation_results`) belong to the client's case documents
/// rather than the member who triggered validation, so they are preserved on member removal.
/// Caller must run inside `with_erasure` (`actaz.erasure = 'on'`).
pub async fn scrub_for_member(firm_id: i64, user_id: i64, placeholder: &str) -> laravel::Result<()> {
    let scrubbed_text = crypt::encrypt_string(placeholder)?;

    db::query!(
        "UPDATE document_requirements
         SET review_notes_encrypted = {scrubbed_text},
             updated_at = now()
         WHERE firm_id = {firm_id}
           AND reviewed_by_id = {user_id}
           AND review_notes_encrypted IS NOT NULL"
    )
    .update()
    .await?;

    Ok(())
}
