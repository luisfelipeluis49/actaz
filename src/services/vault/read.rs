use laravel::db::Transaction;
use laravel::storage;
use sha2::{Digest, Sha256};

use super::envelope::{
    MAX_CIPHERTEXT_BYTES, associated_data, decode_database_envelope, decrypt_envelope, encode_database_envelope,
    encrypt_envelope, unwrap_data_key,
};
use super::mime::sniff_multimodal_mime;
use crate::models::{VaultAccessLog, VaultDocument};
use crate::support::lenient_encrypted::{UNREADABLE_TEXT, report_unreadable};

pub fn title(document: &VaultDocument) -> laravel::Result<String> {
    title_of(
        document.firm_id,
        document.id,
        &document.data_key_encrypted,
        &document.title_encrypted,
    )
}

/// The title of a document read without its other columns, as the search does.
pub fn title_of(firm_id: i64, id: i64, data_key_encrypted: &str, title_encrypted: &str) -> laravel::Result<String> {
    let data_key = unwrap_data_key(firm_id, id, data_key_encrypted)?;
    let encrypted_title = decode_database_envelope(title_encrypted)?;
    let aad = associated_data(firm_id, id, b"title");
    let title = decrypt_envelope(&data_key, &aad, encrypted_title)?;
    String::from_utf8(title).map_err(|_| laravel::abort(500))
}

/// The title for a page that only shows it, or the notice that it cannot be read (#519).
pub fn shown_title(document: &VaultDocument) -> String {
    readable_title(document).unwrap_or_else(|| UNREADABLE_TEXT.to_owned())
}

/// The title for what leaves the page, such as an answer of the AI or the name of a file. A document whose title cannot
/// be read is named by its number.
pub fn title_or_number(document: &VaultDocument) -> String {
    readable_title(document).unwrap_or_else(|| format!("Documento #{}", document.id))
}

fn readable_title(document: &VaultDocument) -> Option<String> {
    title(document)
        .inspect_err(|_| report_unreadable("vault_documents", document.id))
        .ok()
}

/// Decrypts `old_title_encrypted` under `old_data_key_encrypted` and re-encrypts it under `new_data_key_encrypted`.
pub fn rewrap_title_for_new_data_key(
    firm_id: i64,
    document_id: i64,
    old_data_key_encrypted: &str,
    old_title_encrypted: &str,
    new_data_key_encrypted: &str,
) -> laravel::Result<String> {
    let old_key = unwrap_data_key(firm_id, document_id, old_data_key_encrypted)?;
    let encrypted_title = decode_database_envelope(old_title_encrypted)?;
    let aad = associated_data(firm_id, document_id, b"title");
    let title_bytes = decrypt_envelope(&old_key, &aad, encrypted_title)?;
    let new_key = unwrap_data_key(firm_id, document_id, new_data_key_encrypted)?;
    Ok(encode_database_envelope(encrypt_envelope(
        &new_key,
        &aad,
        &title_bytes,
    )?))
}

pub async fn contents(document: &VaultDocument) -> laravel::Result<Vec<u8>> {
    let encrypted = storage::disk(&document.disk)?
        .get_with_limit(&document.storage_path, MAX_CIPHERTEXT_BYTES)
        .await?;
    let data_key = unwrap_data_key(document.firm_id, document.id, &document.data_key_encrypted)?;
    let aad = associated_data(document.firm_id, document.id, b"content");
    let bytes = decrypt_envelope(&data_key, &aad, encrypted.to_vec())?;
    let valid_mime = if document.mime_type == "text/plain" {
        std::str::from_utf8(&bytes).is_ok()
    } else if document.mime_type == "application/zip" {
        bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06")
    } else {
        sniff_multimodal_mime(&bytes, Some(&document.mime_type)) == Some(document.mime_type.as_str())
    };
    if bytes.len() as i64 != document.size_bytes
        || hex::encode(Sha256::digest(&bytes)) != document.sha256
        || !valid_mime
    {
        return Err(laravel::abort(500));
    }
    Ok(bytes)
}

pub async fn record_view(user_id: i64, document: &VaultDocument) -> laravel::Result<()> {
    VaultAccessLog::record(document.firm_id, document.id, user_id, "view").await
}

pub async fn record_download(user_id: i64, document: &VaultDocument) -> laravel::Result<()> {
    VaultAccessLog::record(document.firm_id, document.id, user_id, "download").await
}

pub(super) async fn record_access_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    document_id: i64,
    user_id: i64,
    action: &str,
) -> laravel::Result<()> {
    tx.query("INSERT INTO vault_access_logs (firm_id,document_id,user_id,action) VALUES ($1,$2,$3,$4)")
        .bind(firm_id)
        .bind(document_id)
        .bind(user_id)
        .bind(action)
        .insert()
        .await?;
    Ok(())
}
