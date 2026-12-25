//! The CPF or CNPJ of a contact, with the address and the tax answers given for that number (#459, ADR 0086).

use laravel::db::Transaction;

use super::Ids;
use crate::services::client_documents::{forget_old_number_tx, readable};

/// Moves the number of the source and returns how many rows it had. A target with the same number receives only the
/// answers it does not have. One with another number keeps its own, because they belong to the number. A number of the
/// target that nobody can read counts as none, so that a readable one is not lost.
pub(super) async fn move_payer_document(tx: &mut Transaction<'_>, ids: Ids) -> laravel::Result<i64> {
    let source = number_of(tx, ids.firm_id, ids.source_id).await?;
    let target = number_of(tx, ids.firm_id, ids.target_id).await?;
    let Some(source) = source else {
        return Ok(0);
    };
    match target {
        None => copy_to_target(tx, ids).await?,
        Some(target) if same_number(&target, &source) => fill_empty_answers(tx, ids).await?,
        Some(target) if only_second_is_readable(&target, &source) => {
            delete_document(tx, ids.firm_id, ids.target_id).await?;
            copy_to_target(tx, ids).await?;
        }
        Some(_) => {}
    }
    delete_document(tx, ids.firm_id, ids.source_id).await?;
    Ok(1)
}

/// The same for the numbers that wait for a person (ADR 0096): the one of the target goes only when nobody can read it
/// and the source has a readable one, which then takes its place.
pub(super) async fn drop_unreadable_old_number(tx: &mut Transaction<'_>, ids: Ids) -> laravel::Result<()> {
    let source = old_number_of(tx, ids.firm_id, ids.source_id).await?;
    let target = old_number_of(tx, ids.firm_id, ids.target_id).await?;
    let (Some(source), Some(target)) = (source, target) else {
        return Ok(());
    };
    if only_second_is_readable(&target, &source) {
        forget_old_number_tx(tx, (ids.firm_id, ids.target_id)).await?;
    }
    Ok(())
}

fn only_second_is_readable(one: &str, other: &str) -> bool {
    readable(one).is_none() && readable(other).is_some()
}

async fn delete_document(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query("DELETE FROM finance_contact_documents WHERE firm_id=$1 AND contact_id=$2")
        .bind(firm_id)
        .bind(contact_id)
        .delete()
        .await?;
    Ok(())
}

async fn old_number_of(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<Option<String>> {
    Ok(tx
        .query("SELECT tax_document_encrypted FROM contacts WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<Option<String>>()
        .await?
        .flatten())
}

/// Two values that cannot be read are not known to be the same.
fn same_number(one: &str, other: &str) -> bool {
    readable(one).is_some_and(|number| readable(other) == Some(number))
}

async fn number_of(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<Option<String>> {
    tx.query("SELECT document_encrypted FROM finance_contact_documents WHERE firm_id=$1 AND contact_id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<String>()
        .await
}

async fn copy_to_target(tx: &mut Transaction<'_>, ids: Ids) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO finance_contact_documents(firm_id,contact_id,document_kind,document_encrypted,address_encrypted,
            personal_use,public_body_level,federal_state_company,csll_agreement,updated_by,updated_at)
         SELECT firm_id,$3,document_kind,document_encrypted,address_encrypted,personal_use,public_body_level,
            federal_state_company,csll_agreement,updated_by,now()
         FROM finance_contact_documents WHERE firm_id=$1 AND contact_id=$2",
    )
    .bind(ids.firm_id)
    .bind(ids.source_id)
    .bind(ids.target_id)
    .insert()
    .await?;
    // The number says whether the contact is a person or a company, so both come together.
    tx.query(
        "UPDATE contacts SET is_company = EXISTS (SELECT 1 FROM finance_contact_documents d
             WHERE d.firm_id = $1 AND d.contact_id = $2 AND d.document_kind = 'cnpj'), updated_at = now()
         WHERE firm_id = $1 AND id = $2",
    )
    .bind(ids.firm_id)
    .bind(ids.target_id)
    .update()
    .await?;
    Ok(())
}

/// The answers about the payer go together: they come from the source only when the target has no level, or the same one.
async fn fill_empty_answers(tx: &mut Transaction<'_>, ids: Ids) -> laravel::Result<()> {
    tx.query(
        "UPDATE finance_contact_documents target
         SET address_encrypted=COALESCE(target.address_encrypted,source.address_encrypted),
             personal_use=COALESCE(target.personal_use,source.personal_use),
             federal_state_company=CASE WHEN COALESCE(target.public_body_level,source.public_body_level)=source.public_body_level
                 THEN COALESCE(target.federal_state_company,source.federal_state_company) ELSE target.federal_state_company END,
             csll_agreement=CASE WHEN COALESCE(target.public_body_level,source.public_body_level)=source.public_body_level
                 THEN COALESCE(target.csll_agreement,source.csll_agreement) ELSE target.csll_agreement END,
             public_body_level=COALESCE(target.public_body_level,source.public_body_level), updated_at=now()
         FROM finance_contact_documents source
         WHERE target.firm_id=$1 AND target.contact_id=$3 AND source.firm_id=$1 AND source.contact_id=$2",
    )
    .bind(ids.firm_id)
    .bind(ids.source_id)
    .bind(ids.target_id)
    .update()
    .await?;
    Ok(())
}
