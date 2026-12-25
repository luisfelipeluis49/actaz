//! Key rotation for the encrypted columns of the filing packages, their attachments and attempts, and of the
//! members' CPFs.

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};

#[derive(db::FromRow)]
struct PackageEncryptedRow {
    id: i64,
    firm_id: i64,
    sealed_metadata_encrypted: Option<Encrypted<String>>,
    protocol_number_encrypted: Option<Encrypted<String>>,
    secondary_protocol_encrypted: Option<Encrypted<String>>,
    court_check_reason_encrypted: Option<Encrypted<String>>,
}

#[derive(db::FromRow)]
struct AttemptEncryptedRow {
    id: i64,
    firm_id: i64,
    protocol_number_encrypted: Option<Encrypted<String>>,
    secondary_protocol_encrypted: Option<Encrypted<String>>,
}

#[derive(db::FromRow)]
struct MemberCpfRow {
    id: i64,
    firm_id: i64,
    cpf: Option<Encrypted<String>>,
}

#[derive(db::FromRow)]
struct AttachmentEncryptedRow {
    id: i64,
    firm_id: i64,
    sealed_label_encrypted: Option<Encrypted<String>>,
}

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    let filings = db::transaction(async |tx| {
        let packages = rotate_packages(tx).await?;
        let attachments = rotate_attachments(tx).await?;
        let attempts = rotate_attempts(tx).await?;
        let member_cpfs = rotate_member_cpfs(tx).await?;
        Ok(packages + attachments + attempts + member_cpfs)
    })
    .await?;
    let credentials = crate::services::court_filing::credentials::rotate_encrypted_fields().await?;
    Ok(filings + credentials)
}

async fn rotate_packages(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut rotated = 0_u64;
    loop {
        let rows = tx
            .query(
                "SELECT id, firm_id, sealed_metadata_encrypted, protocol_number_encrypted,
                        secondary_protocol_encrypted, court_check_reason_encrypted
                 FROM filing_packages
                 WHERE id > $1 AND (
                     sealed_metadata_encrypted IS NOT NULL
                     OR protocol_number_encrypted IS NOT NULL
                     OR secondary_protocol_encrypted IS NOT NULL
                     OR court_check_reason_encrypted IS NOT NULL
                 )
                 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<PackageEncryptedRow>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            if rotate_package_row(tx, row).await? {
                rotated += 1;
            }
        }
    }
}

async fn rotate_package_row(tx: &mut Transaction<'_>, row: PackageEncryptedRow) -> laravel::Result<bool> {
    let meta = rewrap(row.sealed_metadata_encrypted)?;
    let protocol = rewrap(row.protocol_number_encrypted)?;
    let secondary = rewrap(row.secondary_protocol_encrypted)?;
    let reason = rewrap(row.court_check_reason_encrypted)?;
    if meta.is_none() && protocol.is_none() && secondary.is_none() && reason.is_none() {
        return Ok(false);
    }
    tx.query(
        "UPDATE filing_packages
         SET sealed_metadata_encrypted = COALESCE($1, sealed_metadata_encrypted),
             protocol_number_encrypted = COALESCE($2, protocol_number_encrypted),
             secondary_protocol_encrypted = COALESCE($3, secondary_protocol_encrypted),
             court_check_reason_encrypted = COALESCE($4, court_check_reason_encrypted)
         WHERE firm_id = $5 AND id = $6",
    )
    .bind(meta)
    .bind(protocol)
    .bind(secondary)
    .bind(reason)
    .bind(row.firm_id)
    .bind(row.id)
    .update()
    .await?;
    Ok(true)
}

async fn rotate_attachments(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut rotated = 0_u64;
    loop {
        let rows = tx
            .query(
                "SELECT id, firm_id, sealed_label_encrypted
                 FROM filing_package_attachments
                 WHERE id > $1 AND sealed_label_encrypted IS NOT NULL
                 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<AttachmentEncryptedRow>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            if let Some(label) = rewrap(row.sealed_label_encrypted)? {
                tx.query(
                    "UPDATE filing_package_attachments SET sealed_label_encrypted = $1
                     WHERE firm_id = $2 AND id = $3",
                )
                .bind(label)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                rotated += 1;
            }
        }
    }
}

async fn rotate_attempts(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut rotated = 0_u64;
    loop {
        let rows = tx
            .query(
                "SELECT id, firm_id, protocol_number_encrypted, secondary_protocol_encrypted
                 FROM filing_attempts
                 WHERE id > $1
                   AND (protocol_number_encrypted IS NOT NULL OR secondary_protocol_encrypted IS NOT NULL)
                 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<AttemptEncryptedRow>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            if rotate_attempt_row(tx, row).await? {
                rotated += 1;
            }
        }
    }
}

async fn rotate_attempt_row(tx: &mut Transaction<'_>, row: AttemptEncryptedRow) -> laravel::Result<bool> {
    let protocol = rewrap(row.protocol_number_encrypted)?;
    let secondary = rewrap(row.secondary_protocol_encrypted)?;
    if protocol.is_none() && secondary.is_none() {
        return Ok(false);
    }
    tx.query(
        "UPDATE filing_attempts
         SET protocol_number_encrypted = COALESCE($1, protocol_number_encrypted),
             secondary_protocol_encrypted = COALESCE($2, secondary_protocol_encrypted)
         WHERE firm_id = $3 AND id = $4",
    )
    .bind(protocol)
    .bind(secondary)
    .bind(row.firm_id)
    .bind(row.id)
    .update()
    .await?;
    Ok(true)
}

async fn rotate_member_cpfs(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut rotated = 0_u64;
    loop {
        let rows = tx
            .query("SELECT id, firm_id, cpf FROM filing_member_cpfs WHERE id > $1 ORDER BY id LIMIT 100 FOR UPDATE")
            .bind(after_id)
            .select_as::<MemberCpfRow>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            if let Some(cpf) = rewrap(row.cpf)? {
                tx.query("UPDATE filing_member_cpfs SET cpf = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(cpf)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
        }
    }
}

fn rewrap(value: Option<Encrypted<String>>) -> laravel::Result<Option<String>> {
    value
        .filter(Encrypted::uses_previous_key)
        .map(|v| crypt::encrypt_string(v.as_str()))
        .transpose()
}
