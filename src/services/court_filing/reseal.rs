//! Resealing and unsealing of `filing_packages` and `filing_package_attachments`
//! when their parent `LegalCase` changes sealing state (#212, ADR 0079).

use std::collections::HashMap;

use laravel::crypt;
use laravel::db;

use crate::models::filing_package::{
    SEALED_ATTACHMENT_PLACEHOLDER, SEALED_PACKAGE_PLACEHOLDER, SealedFilingPackageMetadata,
};
use crate::models::{FilingPackage, FilingPackageAttachment, LEVEL_SIGILOSO, VaultDocument};
use crate::support::lenient_encrypted::report_unreadable;

/// Synchronizes encryption of filing packages and attachment labels for a case.
///
/// Called from `services::case_sealing`, inside the transaction of `LegalCase::write_text`. `protocol_number_encrypted`
/// always remains encrypted regardless of case sealing state.
pub async fn reseal_for_case(firm_id: i64, case_id: i64, sealed: bool) -> laravel::Result<()> {
    let packages = FilingPackage::query()
        .filter(FilingPackage::firm_id.eq(firm_id) & FilingPackage::legal_case_id.eq(case_id))
        .get()
        .await?;
    for package in &packages {
        // Sealed data that no key opens stays as it is stored, and sealed.
        if package.sealed_metadata_encrypted.is_unreadable() {
            report_unreadable("filing_packages", package.id);
        } else if sealed {
            seal_package(package).await?;
        } else {
            unseal_package(package).await?;
        }
        reseal_package_attachments(package.firm_id, package.id, sealed).await?;
    }
    Ok(())
}

async fn seal_package(pkg: &FilingPackage) -> laravel::Result<()> {
    let meta = pkg.resolved_metadata()?;
    let payload = SealedFilingPackageMetadata {
        title: meta.title,
        cnj_number: meta.cnj_number,
        classe_processual: meta.classe_processual,
        assunto_processual: meta.assunto_processual,
        notes: meta.notes,
    };
    let encoded = serde_json::to_string(&payload).map_err(|_| laravel::abort(500))?;
    let encrypted = crypt::encrypt_string(&encoded)?;
    let placeholder = SEALED_PACKAGE_PLACEHOLDER;
    db::query!(
        "UPDATE filing_packages
         SET title = {placeholder}, cnj_number = '', classe_processual = NULL,
             assunto_processual = NULL, notes = NULL, sealed_metadata_encrypted = {encrypted},
             updated_at = NOW()
         WHERE firm_id = {pkg.firm_id} AND id = {pkg.id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn unseal_package(pkg: &FilingPackage) -> laravel::Result<()> {
    if pkg.sealed_metadata_encrypted.is_none() {
        return Ok(());
    }
    let meta = pkg.resolved_metadata()?;
    db::query!(
        "UPDATE filing_packages
         SET title = {meta.title}, cnj_number = {meta.cnj_number},
             classe_processual = {meta.classe_processual},
             assunto_processual = {meta.assunto_processual},
             notes = {meta.notes}, sealed_metadata_encrypted = NULL,
             updated_at = NOW()
         WHERE firm_id = {pkg.firm_id} AND id = {pkg.id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn reseal_package_attachments(firm_id: i64, package_id: i64, sealed: bool) -> laravel::Result<()> {
    let attachments = FilingPackageAttachment::query()
        .filter(
            FilingPackageAttachment::firm_id.eq(firm_id) & FilingPackageAttachment::filing_package_id.eq(package_id),
        )
        .get()
        .await?;
    if attachments.is_empty() {
        return Ok(());
    }
    if sealed {
        return seal_attachments(&attachments).await;
    }
    unseal_attachments(firm_id, &attachments).await
}

async fn seal_attachments(attachments: &[FilingPackageAttachment]) -> laravel::Result<()> {
    let placeholder = SEALED_ATTACHMENT_PLACEHOLDER;
    for att in attachments {
        if att.sealed_label_encrypted.is_some() {
            continue;
        }
        let encrypted = crypt::encrypt_string(&att.label)?;
        db::query!(
            "UPDATE filing_package_attachments
             SET label = {placeholder}, sealed_label_encrypted = {encrypted}
             WHERE firm_id = {att.firm_id} AND id = {att.id}"
        )
        .update()
        .await?;
    }
    Ok(())
}

async fn unseal_attachments(firm_id: i64, attachments: &[FilingPackageAttachment]) -> laravel::Result<()> {
    let doc_ids: Vec<i64> = attachments.iter().map(|a| a.vault_document_id).collect();
    let docs: HashMap<i64, String> = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.is_in(doc_ids))
        .get()
        .await?
        .into_iter()
        .map(|d| (d.id, d.confidentiality_level))
        .collect();
    for att in attachments {
        let Ok(Some(plain)) = att.sealed_label_encrypted.read("filing_package_attachments", att.id) else {
            continue;
        };
        let is_sigiloso = docs.get(&att.vault_document_id).is_none_or(|lvl| lvl == LEVEL_SIGILOSO);
        if is_sigiloso {
            continue;
        }
        db::query!(
            "UPDATE filing_package_attachments
             SET label = {plain}, sealed_label_encrypted = NULL
             WHERE firm_id = {att.firm_id} AND id = {att.id}"
        )
        .update()
        .await?;
    }
    Ok(())
}
