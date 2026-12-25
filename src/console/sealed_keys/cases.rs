//! The case stage of `sealed:rotate-keys`: case text and its CNJ index, everything that holds the text of a sealed case,
//! and the court credentials.

use laravel::crypt;
use laravel::db::{self, Transaction};

use crate::models::legal_case::CaseText;
use crate::support::blind_index::cnj_index;
use crate::support::cnj::CnjNumber;
use crate::support::key_rotation::{Fault, open, rewrap, rotate_column_in_batches, rotate_pairs_in_batches, skip_for};

pub(super) async fn rotate() -> laravel::Result<String> {
    let (case_count, reason_count) = db::transaction(async |tx| {
        let cases = rotate_case_text(tx).await?;
        rotate_text_of_sealed_cases(tx).await?;
        list_files_outside_the_vault(tx).await?;
        Ok((cases, rotate_case_reasons(tx).await?))
    })
    .await?;
    let credential_count = db::transaction(rotate_court_credentials).await?;
    Ok(format!(
        "{case_count} processos reindexados/recriptografados, {reason_count} justificativas de sigilo e {credential_count} credenciais recriptografadas, "
    ))
}

#[derive(db::FromRow)]
struct CaseRow {
    id: i64,
    firm_id: i64,
    is_sealed: bool,
    case_number: Option<String>,
    sealed_text: Option<String>,
}

async fn rotate_case_text(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut count = 0;
    loop {
        // Key maintenance scans every tenant. Updates match both the tenant and row from the scan.
        let rows = tx
            .query(
                "SELECT id, firm_id, is_sealed, case_number, sealed_text FROM legal_cases
                 WHERE id > $1 AND (is_sealed OR case_number IS NOT NULL)
                 ORDER BY id LIMIT 100 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<CaseRow>()
            .await?;
        if rows.is_empty() {
            return Ok(count);
        }
        for row in rows {
            after_id = row.id;
            count += u64::from(rotate_case(tx, row).await?);
        }
    }
}

/// Writes only the ciphertext and the index, so a rotation is no edit of the case: `updated_at` stays, and an open
/// case form can still be saved.
async fn rotate_case(tx: &mut Transaction<'_>, row: CaseRow) -> laravel::Result<bool> {
    let mut case_number = row.case_number;
    let mut sealed_text = None;
    if row.is_sealed && row.sealed_text.is_some() {
        let Some(opened) = open("legal_cases", row.id, row.sealed_text.as_deref())? else {
            return Ok(false);
        };
        if opened.stale {
            sealed_text = Some(crypt::encrypt_string(&opened.text)?);
        }
        let Ok(text) = serde_json::from_str::<CaseText>(&opened.text) else {
            skip_for(Fault::Unindexed, "legal_cases", row.id)?;
            return write_text_alone(tx, row.firm_id, row.id, sealed_text).await;
        };
        case_number = text.case_number;
    }
    let index = match case_number.as_deref().map(CnjNumber::parse) {
        Some(Ok(number)) => Some(cnj_index(row.firm_id, &number)?),
        _ => None,
    };
    tx.query(
        "UPDATE legal_cases SET sealed_text = COALESCE($1, sealed_text), case_number_index = $2
         WHERE firm_id = $3 AND id = $4",
    )
    .bind(sealed_text)
    .bind(index)
    .bind(row.firm_id)
    .bind(row.id)
    .update()
    .await?;
    Ok(true)
}

/// A text without a known form gives no case number, so the index stays what it was.
async fn write_text_alone(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    id: i64,
    sealed_text: Option<String>,
) -> laravel::Result<bool> {
    let Some(sealed_text) = sealed_text else {
        return Ok(false);
    };
    tx.query("UPDATE legal_cases SET sealed_text = $1 WHERE firm_id = $2 AND id = $3")
        .bind(sealed_text)
        .bind(firm_id)
        .bind(id)
        .update()
        .await?;
    Ok(true)
}

/// Files of filing proofs from before the Vault are encrypted with `APP_KEY` itself. Only the move into the Vault
/// (`vault:migrate-filing-proofs`) encrypts them again, so until then the old key is still needed. They have a name of
/// their own in the report, because the texts of the same proof may be fine.
async fn list_files_outside_the_vault(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let proofs = tx
        .query(
            "SELECT p.id FROM filing_proofs p
             WHERE p.is_encrypted AND p.erased_at IS NULL AND NOT EXISTS (
                SELECT 1 FROM vault_documents d WHERE d.firm_id = p.firm_id AND d.source_filing_proof_id = p.id)
             ORDER BY p.id",
        )
        .select_as::<(i64,)>()
        .await?;
    for (id,) in proofs {
        skip_for(Fault::OutsideVault, "filing_proof_files", id)?;
    }
    Ok(())
}

/// Publications, their revisions and the texts of the filing proofs are encrypted while their case is sealed.
async fn rotate_text_of_sealed_cases(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    rotate_column_in_batches(
        tx,
        "publications",
        "SELECT id, firm_id, sealed_content FROM publications
         WHERE id > $1 AND sealed_content IS NOT NULL ORDER BY id LIMIT 100 FOR UPDATE",
        "UPDATE publications SET sealed_content = $1 WHERE firm_id = $2 AND id = $3",
    )
    .await?;
    rotate_column_in_batches(
        tx,
        "publication_revisions",
        "SELECT id, firm_id, sealed_payload FROM publication_revisions
         WHERE id > $1 AND sealed_payload IS NOT NULL ORDER BY id LIMIT 100 FOR UPDATE",
        "UPDATE publication_revisions SET sealed_payload = $1 WHERE firm_id = $2 AND id = $3",
    )
    .await?;
    rotate_pairs_in_batches(
        tx,
        "filing_proofs",
        "SELECT id, firm_id, protocol_number, return_reason FROM filing_proofs
         WHERE id > $1 AND is_encrypted AND erased_at IS NULL ORDER BY id LIMIT 100 FOR UPDATE",
        "UPDATE filing_proofs SET protocol_number = COALESCE($1, protocol_number),
             return_reason = COALESCE($2, return_reason)
         WHERE firm_id = $3 AND id = $4",
    )
    .await?;
    Ok(())
}

/// Why a sealed case is monitored, and the decision that lifted a secrecy.
async fn rotate_case_reasons(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    rotate_pairs_in_batches(
        tx,
        "legal_cases",
        "SELECT id, firm_id, sealed_monitoring_reason_encrypted, secrecy_lift_decision FROM legal_cases
         WHERE id > $1 AND (sealed_monitoring_reason_encrypted IS NOT NULL OR secrecy_lift_decision IS NOT NULL)
         ORDER BY id LIMIT 100 FOR UPDATE",
        "UPDATE legal_cases
         SET sealed_monitoring_reason_encrypted = COALESCE($1, sealed_monitoring_reason_encrypted),
             secrecy_lift_decision = COALESCE($2, secrecy_lift_decision)
         WHERE firm_id = $3 AND id = $4",
    )
    .await
}

async fn rotate_court_credentials(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let rows = tx
        .query("SELECT id, firm_id, login, password, notes FROM court_credentials ORDER BY id FOR UPDATE")
        .select_as::<(i64, i64, String, String, Option<String>)>()
        .await?;
    let mut count = 0;
    for (id, firm_id, login, password, notes) in rows {
        let login = rewrap("court_credentials", id, Some(&login))?;
        let password = rewrap("court_credentials", id, Some(&password))?;
        let notes = rewrap("court_credentials", id, notes.as_deref())?;
        if login.is_none() && password.is_none() && notes.is_none() {
            continue;
        }
        tx.query(
            "UPDATE court_credentials
             SET login = COALESCE($1, login), password = COALESCE($2, password), notes = COALESCE($3, notes)
             WHERE firm_id = $4 AND id = $5",
        )
        .bind(login)
        .bind(password)
        .bind(notes)
        .bind(firm_id)
        .bind(id)
        .update()
        .await?;
        count += 1;
    }
    Ok(count)
}
