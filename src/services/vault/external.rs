use laravel::db::{self, Transaction};
use laravel::storage;

use super::DOCUMENT_KINDS;
use super::ExternalSource;
use super::NewDocument;
use super::PreparedDocument;
use super::read::record_access_in;
use super::store::{prepare_document, reserve_document_id};
use super::versions::insert_initial_version_in;
use crate::config::filesystems::VAULT_DISK;
use crate::models::VaultDocument;
use crate::services::crm_funnel::field_error;

/// Imports bytes from an external connector into the Vault, idempotent on `(connector, drive_id, item_id, etag)`.
pub async fn import_external_bytes(
    firm_id: i64,
    input: NewDocument<'_>,
    source: ExternalSource<'_>,
    bytes: Vec<u8>,
) -> laravel::Result<(VaultDocument, bool)> {
    if !DOCUMENT_KINDS.contains(&input.kind) {
        return Err(field_error("kind", "Selecione um tipo de documento válido."));
    }
    if let Some(existing) = existing_external_document(firm_id, &input, &source).await? {
        return Ok((existing, false));
    }

    let id = reserve_document_id().await?;
    let prepared = prepare_document(firm_id, id, input.title, bytes).await?;
    let result =
        db::transaction(async |tx| insert_external_prepared(tx, firm_id, &prepared, &input, &source).await).await;

    let (actual_id, created_new) = match result {
        Ok(res) => res,
        Err(error) => {
            let _ = storage::disk(VAULT_DISK)?.delete(&prepared.storage_path).await;
            return Err(error);
        }
    };
    if !created_new || actual_id != prepared.id {
        let _ = storage::disk(VAULT_DISK)?.delete(&prepared.storage_path).await;
    }

    let doc = load_document(firm_id, actual_id).await?;
    if created_new {
        index_new_document(firm_id, doc.id).await;
    }
    Ok((doc, created_new))
}

async fn existing_external_document(
    firm_id: i64,
    input: &NewDocument<'_>,
    source: &ExternalSource<'_>,
) -> laravel::Result<Option<VaultDocument>> {
    let Some(etag) = source.etag else {
        return Ok(None);
    };
    by_external_source(
        firm_id,
        source.connector,
        source.drive_id,
        source.item_id,
        etag,
        input.legal_case_id,
        input.contact_id,
    )
    .await
}

async fn load_document(firm_id: i64, document_id: i64) -> laravel::Result<VaultDocument> {
    VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn index_new_document(firm_id: i64, document_id: i64) {
    let _ = laravel::queue::dispatch(crate::services::rag::jobs::IndexRagSource {
        firm_id,
        source_type: crate::models::rag_chunk::SOURCE_VAULT_DOCUMENT.to_string(),
        source_id: document_id,
    })
    .await;
}

/// Inserts a prepared external document inside an existing transaction, idempotent on `(connector, drive_id, item_id, etag)`.
pub async fn insert_external_prepared(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    prepared: &PreparedDocument,
    input: &NewDocument<'_>,
    source: &ExternalSource<'_>,
) -> laravel::Result<(i64, bool)> {
    if let Some(etag) = source.etag
        && let Some(existing_id) = existing_external_id(tx, firm_id, input, source, etag).await?
    {
        return Ok((existing_id, false));
    }

    if let Some(new_id) = insert_external_row(tx, prepared, input, source).await? {
        insert_initial_version_in(tx, prepared, input.uploaded_by_id).await?;
        if input.record_upload
            && let Some(user_id) = input.uploaded_by_id
        {
            record_access_in(tx, prepared.firm_id, new_id, user_id, "upload").await?;
        }
        return Ok((new_id, true));
    }

    if let Some(etag) = source.etag
        && let Some(existing_id) = existing_external_id(tx, firm_id, input, source, etag).await?
    {
        return Ok((existing_id, false));
    }
    Err(laravel::abort(500))
}

async fn existing_external_id(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewDocument<'_>,
    source: &ExternalSource<'_>,
    etag: &str,
) -> laravel::Result<Option<i64>> {
    tx.query(
        "SELECT id FROM vault_documents
         WHERE firm_id=$1 AND deleted_at IS NULL
           AND external_connector=$2 AND external_drive_id=$3
           AND external_item_id=$4 AND external_etag=$5
           AND legal_case_id IS NOT DISTINCT FROM $6
           AND contact_id IS NOT DISTINCT FROM $7",
    )
    .bind(firm_id)
    .bind(source.connector)
    .bind(source.drive_id)
    .bind(source.item_id)
    .bind(etag)
    .bind(input.legal_case_id)
    .bind(input.contact_id)
    .scalar::<i64>()
    .await
}

/// Returns the new row's id, or `None` when the conflict clause skipped the insert.
async fn insert_external_row(
    tx: &mut Transaction<'_>,
    prepared: &PreparedDocument,
    input: &NewDocument<'_>,
    source: &ExternalSource<'_>,
) -> laravel::Result<Option<i64>> {
    tx.query(
        "INSERT INTO vault_documents (id,firm_id,title_encrypted,kind,legal_case_id,contact_id,uploaded_by_id,
            retention_obligation,disk,storage_path,data_key_encrypted,mime_type,size_bytes,sha256,
            external_connector,external_drive_id,external_item_id,external_etag)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)
         ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(prepared.id)
    .bind(prepared.firm_id)
    .bind(&prepared.title_encrypted)
    .bind(input.kind)
    .bind(input.legal_case_id)
    .bind(input.contact_id)
    .bind(input.uploaded_by_id)
    .bind(input.retention_obligation)
    .bind(&prepared.disk)
    .bind(&prepared.storage_path)
    .bind(&prepared.data_key_encrypted)
    .bind(&prepared.mime_type)
    .bind(prepared.size_bytes)
    .bind(&prepared.sha256)
    .bind(source.connector)
    .bind(source.drive_id)
    .bind(source.item_id)
    .bind(source.etag)
    .scalar::<i64>()
    .await
}

async fn by_external_source(
    firm_id: i64,
    connector: &str,
    drive_id: &str,
    item_id: &str,
    etag: &str,
    legal_case_id: Option<i64>,
    contact_id: Option<i64>,
) -> laravel::Result<Option<VaultDocument>> {
    let mut query = VaultDocument::query().filter(
        VaultDocument::firm_id.eq(firm_id)
            & VaultDocument::deleted_at.is_null()
            & VaultDocument::external_connector.eq(Some(connector.to_string()))
            & VaultDocument::external_drive_id.eq(Some(drive_id.to_string()))
            & VaultDocument::external_item_id.eq(Some(item_id.to_string()))
            & VaultDocument::external_etag.eq(Some(etag.to_string())),
    );
    query = match legal_case_id {
        Some(id) => query.filter(VaultDocument::legal_case_id.eq(Some(id))),
        None => query.filter(VaultDocument::legal_case_id.is_null()),
    };
    query = match contact_id {
        Some(id) => query.filter(VaultDocument::contact_id.eq(Some(id))),
        None => query.filter(VaultDocument::contact_id.is_null()),
    };
    query.first().await
}
