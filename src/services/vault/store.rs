use laravel::db;
use laravel::storage;
use sha2::{Digest, Sha256};

use super::DOCUMENT_KINDS;
use super::MAX_DOCUMENT_BYTES;
use super::NewDocument;
use super::PreparedDocument;
use super::envelope::{associated_data, encode_database_envelope, encrypt_envelope, wrap_data_key};
use super::mime::{sniff_mime, sniff_multimodal_mime};
use super::versions::insert_prepared;
use crate::config::filesystems::VAULT_DISK;
use crate::models::VaultDocument;
use crate::services::crm_funnel::field_error;

pub async fn reserve_document_id() -> laravel::Result<i64> {
    db::query!("SELECT nextval('vault_documents_id_seq')")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

/// Encrypts the title, wraps a fresh data key, and writes compact binary ciphertext to the private disk.
pub async fn prepare_document(firm_id: i64, id: i64, title: &str, bytes: Vec<u8>) -> laravel::Result<PreparedDocument> {
    let Some(mime_type) = sniff_mime(&bytes) else {
        return Err(field_error("file", "Envie um arquivo PDF, JPEG ou PNG válido."));
    };
    prepare_document_with_mime(firm_id, id, title, mime_type, bytes).await
}

/// Encrypts a plain-text draft (`text/plain`) and writes ciphertext to the private disk.
pub async fn prepare_text_document(
    firm_id: i64,
    id: i64,
    title: &str,
    text: &str,
) -> laravel::Result<PreparedDocument> {
    if title.trim().is_empty() || title.len() > 255 {
        return Err(field_error("title", "Informe um título válido com até 255 caracteres."));
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(field_error("content", "O conteúdo do rascunho não pode estar vazio."));
    }
    prepare_document_with_mime(firm_id, id, title, "text/plain", trimmed.as_bytes().to_vec()).await
}

/// Encrypts an LGPD export ZIP archive (`application/zip`) and stores it in the Vault without RAG indexing.
pub async fn store_export_zip(firm_id: i64, input: NewDocument<'_>, bytes: Vec<u8>) -> laravel::Result<VaultDocument> {
    if !bytes.starts_with(b"PK\x03\x04") {
        return Err(field_error("file", "Arquivo ZIP de exportação inválido."));
    }
    store_bytes_with_mime(firm_id, input, bytes, "application/zip", false).await
}

async fn prepare_document_with_mime(
    firm_id: i64,
    id: i64,
    title: &str,
    mime_type: &str,
    bytes: Vec<u8>,
) -> laravel::Result<PreparedDocument> {
    if title.trim().is_empty() || title.len() > 255 {
        return Err(field_error("title", "Informe um título válido com até 255 caracteres."));
    }
    if bytes.is_empty() || bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(field_error("file", "O documento deve ter até 10 MB."));
    }

    let data_key = laravel::crypt::Encrypter::generate_key(laravel::crypt::Cipher::Aes256Gcm);
    let data_key = laravel::crypt::Encrypter::new(data_key.as_bytes(), laravel::crypt::Cipher::Aes256Gcm)?;
    let data_key: [u8; 32] = data_key.key().try_into().map_err(|_| laravel::abort(500))?;
    let title_aad = associated_data(firm_id, id, b"title");
    let content_aad = associated_data(firm_id, id, b"content");
    let title_encrypted = encode_database_envelope(encrypt_envelope(&data_key, &title_aad, title.trim().as_bytes())?);
    let data_key_encrypted = wrap_data_key(firm_id, id, &data_key)?;
    let encrypted_bytes = encrypt_envelope(&data_key, &content_aad, &bytes)?;
    let sha256 = hex::encode(Sha256::digest(&bytes));
    let size_bytes = i64::try_from(bytes.len()).map_err(|_| field_error("file", "Arquivo muito grande."))?;
    let storage_path = format!("firms/{firm_id}/documents/{}.v1.enc", uuid::Uuid::new_v4().simple());
    storage::disk(VAULT_DISK)?.put(&storage_path, encrypted_bytes).await?;

    Ok(PreparedDocument {
        id,
        firm_id,
        title_encrypted,
        data_key_encrypted,
        disk: VAULT_DISK.to_string(),
        storage_path,
        mime_type: mime_type.to_string(),
        size_bytes,
        sha256,
    })
}

pub async fn store_bytes(firm_id: i64, input: NewDocument<'_>, bytes: Vec<u8>) -> laravel::Result<VaultDocument> {
    let Some(mime_type) = sniff_mime(&bytes) else {
        return Err(field_error("file", "Envie um arquivo PDF, JPEG ou PNG válido."));
    };
    store_bytes_with_mime(firm_id, input, bytes, mime_type, true).await
}

pub async fn prepare_attachment_bytes(
    firm_id: i64,
    title: &str,
    bytes: Vec<u8>,
    declared_mime: Option<&str>,
) -> laravel::Result<PreparedDocument> {
    let Some(mime_type) = sniff_multimodal_mime(&bytes, declared_mime) else {
        return Err(field_error(
            "attachments",
            "Formato de arquivo não suportado. Envie PDF, imagem (JPEG, PNG, WebP, HEIC) ou áudio (MP3, WAV, M4A, OGG, WebM).",
        ));
    };
    let id = reserve_document_id().await?;
    prepare_document_with_mime(firm_id, id, title, mime_type, bytes).await
}

pub async fn store_attachment_bytes(
    firm_id: i64,
    input: NewDocument<'_>,
    bytes: Vec<u8>,
    declared_mime: Option<&str>,
) -> laravel::Result<VaultDocument> {
    let Some(mime_type) = sniff_multimodal_mime(&bytes, declared_mime) else {
        return Err(field_error(
            "attachments",
            "Formato de arquivo não suportado. Envie PDF, imagem (JPEG, PNG, WebP, HEIC) ou áudio (MP3, WAV, M4A, OGG, WebM).",
        ));
    };
    store_bytes_with_mime(firm_id, input, bytes, mime_type, false).await
}

async fn store_bytes_with_mime(
    firm_id: i64,
    input: NewDocument<'_>,
    bytes: Vec<u8>,
    mime_type: &str,
    index_rag: bool,
) -> laravel::Result<VaultDocument> {
    if !DOCUMENT_KINDS.contains(&input.kind) {
        return Err(field_error("kind", "Selecione um tipo de documento válido."));
    }
    let id = reserve_document_id().await?;
    let prepared = prepare_document_with_mime(firm_id, id, input.title, mime_type, bytes).await?;
    let result =
        db::transaction(async |tx| insert_prepared(tx, &prepared, &input, input.source_filing_proof_id).await).await;
    let actual_id = match result {
        Ok(id) => id,
        Err(error) => {
            let _ = storage::disk(VAULT_DISK)?.delete(&prepared.storage_path).await;
            return Err(error);
        }
    };
    if actual_id != prepared.id {
        storage::disk(VAULT_DISK)?.delete(&prepared.storage_path).await?;
    }

    let doc = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(actual_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    if index_rag {
        Box::pin(dispatch_rag_index(firm_id, doc.id)).await;
    }
    Ok(doc)
}

#[inline(never)]
pub async fn dispatch_rag_index(firm_id: i64, document_id: i64) {
    let _ = laravel::queue::dispatch(crate::services::rag::jobs::IndexRagSource {
        firm_id,
        source_type: crate::models::rag_chunk::SOURCE_VAULT_DOCUMENT.to_string(),
        source_id: document_id,
    })
    .await;
}
