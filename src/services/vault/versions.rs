use laravel::db::Transaction;
use laravel::storage;
use sha2::{Digest, Sha256};

use super::MAX_DOCUMENT_BYTES;
use super::NewDocument;
use super::PreparedDocument;
use super::envelope::{
    MAX_CIPHERTEXT_BYTES, associated_data, decrypt_envelope, encrypt_envelope, unwrap_data_key, wrap_data_key,
};
use super::mime::sniff_multimodal_mime;
use super::read::record_access_in;
use crate::config::filesystems::VAULT_DISK;
use crate::models::{VaultDocument, VaultDocumentVersion};
use crate::services::crm_funnel::field_error;

pub(super) async fn insert_initial_version_in(
    tx: &mut Transaction<'_>,
    prepared: &PreparedDocument,
    uploaded_by_id: Option<i64>,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO vault_document_versions (
            firm_id, document_id, version_number, disk, storage_path, data_key_encrypted,
            mime_type, size_bytes, sha256, uploaded_by_id
         )
         VALUES ($1, $2, 1, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (firm_id, document_id, version_number) DO NOTHING",
    )
    .bind(prepared.firm_id)
    .bind(prepared.id)
    .bind(&prepared.disk)
    .bind(&prepared.storage_path)
    .bind(&prepared.data_key_encrypted)
    .bind(&prepared.mime_type)
    .bind(prepared.size_bytes)
    .bind(&prepared.sha256)
    .bind(uploaded_by_id)
    .insert()
    .await?;
    Ok(())
}

pub struct PreparedVersion {
    pub disk: String,
    pub storage_path: String,
    pub data_key_encrypted: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub sha256: String,
}

/// Encrypts a new version of an existing Vault document using its `(firm_id, document_id)` AAD.
pub async fn prepare_version_bytes(
    firm_id: i64,
    document_id: i64,
    mime_type: &str,
    bytes: Vec<u8>,
) -> laravel::Result<PreparedVersion> {
    if bytes.is_empty() || bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(field_error("file", "O documento deve ter até 10 MB."));
    }
    let data_key = laravel::crypt::Encrypter::generate_key(laravel::crypt::Cipher::Aes256Gcm);
    let data_key = laravel::crypt::Encrypter::new(data_key.as_bytes(), laravel::crypt::Cipher::Aes256Gcm)?;
    let data_key: [u8; 32] = data_key.key().try_into().map_err(|_| laravel::abort(500))?;
    let content_aad = associated_data(firm_id, document_id, b"content");
    let data_key_encrypted = wrap_data_key(firm_id, document_id, &data_key)?;
    let encrypted_bytes = encrypt_envelope(&data_key, &content_aad, &bytes)?;
    let sha256 = hex::encode(Sha256::digest(&bytes));
    let size_bytes = i64::try_from(bytes.len()).map_err(|_| field_error("file", "Arquivo muito grande."))?;
    let storage_path = format!("firms/{firm_id}/documents/{}.v1.enc", uuid::Uuid::new_v4().simple());
    storage::disk(VAULT_DISK)?.put(&storage_path, encrypted_bytes).await?;

    Ok(PreparedVersion {
        disk: VAULT_DISK.to_string(),
        storage_path,
        data_key_encrypted,
        mime_type: mime_type.to_string(),
        size_bytes,
        sha256,
    })
}

/// Decrypts and verifies a specific `VaultDocumentVersion`.
pub async fn read_version_bytes(version: &VaultDocumentVersion) -> laravel::Result<Vec<u8>> {
    let encrypted = storage::disk(&version.disk)?
        .get_with_limit(&version.storage_path, MAX_CIPHERTEXT_BYTES)
        .await?;
    let data_key = unwrap_data_key(version.firm_id, version.document_id, &version.data_key_encrypted)?;
    let aad = associated_data(version.firm_id, version.document_id, b"content");
    let bytes = decrypt_envelope(&data_key, &aad, encrypted.to_vec())?;
    let mime_type = version.mime_type.as_str();
    let valid_mime = if mime_type == "text/plain" {
        std::str::from_utf8(&bytes).is_ok()
    } else if mime_type == "application/zip" {
        bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06")
    } else {
        sniff_multimodal_mime(&bytes, Some(mime_type)) == Some(mime_type)
    };
    if bytes.len() as i64 != version.size_bytes || hex::encode(Sha256::digest(&bytes)) != version.sha256 || !valid_mime
    {
        return Err(laravel::abort(500));
    }
    Ok(bytes)
}

/// Verifies stored object integrity by decrypting and recomputing SHA-256 and size.
/// Returns `Ok(false)` when tampered, corrupted, or missing rather than aborting 500.
pub async fn verify_object_integrity(
    firm_id: i64,
    document_id: i64,
    disk: &str,
    storage_path: &str,
    data_key_encrypted: &str,
    expected_size: i64,
    expected_sha256: &str,
) -> laravel::Result<bool> {
    let Ok(store) = storage::disk(disk) else {
        return Ok(false);
    };
    let Ok(encrypted) = store.get_with_limit(storage_path, MAX_CIPHERTEXT_BYTES).await else {
        return Ok(false);
    };
    let Ok(data_key) = unwrap_data_key(firm_id, document_id, data_key_encrypted) else {
        return Ok(false);
    };
    let aad = associated_data(firm_id, document_id, b"content");
    let Ok(bytes) = decrypt_envelope(&data_key, &aad, encrypted.to_vec()) else {
        return Ok(false);
    };
    Ok(bytes.len() as i64 == expected_size && hex::encode(Sha256::digest(&bytes)) == expected_sha256)
}

pub async fn insert_prepared(
    tx: &mut Transaction<'_>,
    prepared: &PreparedDocument,
    input: &NewDocument<'_>,
    source_filing_proof_id: Option<i64>,
) -> laravel::Result<i64> {
    if let Some(id) = insert_document_row(tx, prepared, input, source_filing_proof_id).await? {
        insert_initial_version_in(tx, prepared, input.uploaded_by_id).await?;
        if input.record_upload
            && let Some(user_id) = input.uploaded_by_id
        {
            record_access_in(tx, prepared.firm_id, id, user_id, "upload").await?;
        }
        return Ok(id);
    }

    if let Some(proof_id) = source_filing_proof_id
        && let Some(document) = by_filing_proof_in(tx, prepared.firm_id, proof_id).await?
    {
        return Ok(document);
    }
    Err(laravel::abort(500))
}

/// Returns the new row's id, or `None` when the conflict clause skipped the insert.
async fn insert_document_row(
    tx: &mut Transaction<'_>,
    prepared: &PreparedDocument,
    input: &NewDocument<'_>,
    source_filing_proof_id: Option<i64>,
) -> laravel::Result<Option<i64>> {
    tx.query(
        "INSERT INTO vault_documents (id,firm_id,title_encrypted,kind,legal_case_id,contact_id,uploaded_by_id,
            retention_obligation,disk,storage_path,data_key_encrypted,mime_type,size_bytes,sha256,source_filing_proof_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)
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
    .bind(source_filing_proof_id)
    .scalar::<i64>()
    .await
}

async fn by_filing_proof_in(tx: &mut Transaction<'_>, firm_id: i64, proof_id: i64) -> laravel::Result<Option<i64>> {
    tx.query("SELECT id FROM vault_documents WHERE firm_id=$1 AND source_filing_proof_id=$2")
        .bind(firm_id)
        .bind(proof_id)
        .scalar::<i64>()
        .await
}

pub async fn by_filing_proof(firm_id: i64, proof_id: i64) -> laravel::Result<Option<VaultDocument>> {
    VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::source_filing_proof_id.eq(Some(proof_id)))
        .first()
        .await
}
