//! Private, firm-scoped document storage. Objects are authenticated and encrypted before reaching a disk.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::storage;
use sha2::{Digest, Sha256};

use crate::config::filesystems::VAULT_DISK;
use crate::models::{FilingProof, VaultAccessLog, VaultDocument, VaultDocumentVersion};
use crate::services::crm_funnel::field_error;

pub const MAX_DOCUMENT_BYTES: usize = 10 * 1024 * 1024;
const MAX_CIPHERTEXT_BYTES: u64 = 32 * 1024 * 1024;
const ENVELOPE_PREFIX: &[u8; 8] = b"ACTAZVLT";
const FORMAT_VERSION: u8 = 1;
const NONCE_BYTES: usize = 12;
const ENVELOPE_HEADER_BYTES: usize = ENVELOPE_PREFIX.len() + 1 + NONCE_BYTES;
const TAG_BYTES: usize = 16;
const WRAPPED_KEY_PREFIX: &str = "v1:";
const APP_KEY_DOMAIN: &[u8] = b"actaz.vault.app-key.v1\0";

pub const DOCUMENT_KINDS: [&str; 6] = [
    "contract",
    "petition",
    "power_of_attorney",
    "evidence",
    "receipt",
    "other",
];

pub struct NewDocument<'a> {
    pub title: &'a str,
    pub kind: &'a str,
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub uploaded_by_id: Option<i64>,
    pub retention_obligation: bool,
    pub source_filing_proof_id: Option<i64>,
    pub record_upload: bool,
}

pub struct ExternalSource<'a> {
    pub connector: &'a str,
    pub drive_id: &'a str,
    pub item_id: &'a str,
    pub etag: Option<&'a str>,
}

#[derive(FromRow)]
struct StoredKey {
    id: i64,
    firm_id: i64,
    data_key_encrypted: String,
}

#[derive(FromRow)]
struct StoredTranscript {
    id: i64,
    firm_id: i64,
    transcript_encrypted: Option<laravel::crypt::Encrypted<String>>,
}

pub struct PreparedDocument {
    pub id: i64,
    pub firm_id: i64,
    pub title_encrypted: String,
    pub data_key_encrypted: String,
    pub disk: String,
    pub storage_path: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub sha256: String,
}

/// Sniffs file type from magic bytes. The client-provided name and MIME header are ignored.
pub fn sniff_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"%PDF-") {
        Some("application/pdf")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else {
        None
    }
}

/// Sniffs multimodal attachment types from magic bytes. `declared_mime` is only used to
/// disambiguate shared container formats (ISO-BMFF, EBML/WebM, MPEG audio) after magic-byte verification.
pub fn sniff_multimodal_mime(bytes: &[u8], declared_mime: Option<&str>) -> Option<&'static str> {
    if let Some(mime) = sniff_mime(bytes) {
        return Some(mime);
    }
    let declared = declared_mime.map(|m| m.split(';').next().unwrap_or(m).trim().to_ascii_lowercase());
    let declared_ref = declared.as_deref();

    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return Some("audio/wav");
    }
    if bytes.starts_with(b"OggS") {
        return Some("audio/ogg");
    }
    if bytes.starts_with(b"ID3") || (bytes.len() >= 2 && bytes[0] == 0xff && (bytes[1] & 0xe0) == 0xe0) {
        return if declared_ref == Some("audio/mp3") {
            Some("audio/mp3")
        } else {
            Some("audio/mpeg")
        };
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let brand = &bytes[8..12];
        if matches!(brand, b"heic" | b"heix" | b"heim" | b"heis") {
            return Some("image/heic");
        }
        if matches!(brand, b"mif1" | b"msf1") {
            return if declared_ref == Some("image/heif") {
                Some("image/heif")
            } else {
                Some("image/heic")
            };
        }
        if brand == b"M4A " {
            return Some("audio/m4a");
        }
        if matches!(brand, b"mp41" | b"mp42" | b"isom" | b"avc1") {
            return if declared_ref == Some("audio/m4a") {
                Some("audio/m4a")
            } else {
                Some("video/mp4")
            };
        }
    }
    if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        let header = &bytes[..bytes.len().min(64)];
        if header.windows(4).any(|w| w == b"webm") {
            return if declared_ref == Some("video/webm") {
                Some("video/webm")
            } else {
                Some("audio/webm")
            };
        }
    }
    None
}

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

/// Erases a Vault document and all its versions, returning storage paths to delete after commit.
pub async fn erase_document_in(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    document_id: i64,
) -> laravel::Result<Option<String>> {
    let paths = erase_document_and_versions_in(tx, firm_id, document_id).await?;
    Ok(paths.into_iter().next().map(|(_, p)| p))
}

/// Erases a Vault document and all its encrypted versions inside `tx`, returning `(disk, storage_path)` pairs.
pub async fn erase_document_and_versions_in(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    document_id: i64,
) -> laravel::Result<Vec<(String, String)>> {
    let prev_erasure = tx
        .query("SELECT current_setting('actaz.erasure', true)")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .unwrap_or_default();
    tx.query("SELECT set_config('actaz.erasure', 'on', true)")
        .statement()
        .await?;

    let doc_row = tx
        .query(
            "SELECT disk, storage_path FROM vault_documents
             WHERE firm_id = $1 AND id = $2 AND erased_at IS NULL FOR UPDATE",
        )
        .bind(firm_id)
        .bind(document_id)
        .select_one_as::<(String, String)>()
        .await?;

    let Some((doc_disk, doc_path)) = doc_row else {
        tx.query("SELECT set_config('actaz.erasure', $1, true)")
            .bind(prev_erasure)
            .statement()
            .await?;
        return Ok(Vec::new());
    };

    // Expiration and obligation alerts (#68, ADR 0067): an obligation of the erased document keeps its date and status,
    // loses the document link, and its title and notes are scrubbed.
    let scrubbed_title = laravel::crypt::encrypt_string("[removido]")?;
    tx.query(
        "UPDATE document_obligations SET title_encrypted = $3, notes_encrypted = NULL, vault_document_id = NULL,
             updated_at = now() AT TIME ZONE 'UTC'
         WHERE firm_id = $1 AND vault_document_id = $2",
    )
    .bind(firm_id)
    .bind(document_id)
    .bind(scrubbed_title)
    .update()
    .await?;

    // Electronic signatures (#67, ADR 0068): a request keeps its status and digest, and loses the document link.
    Box::pin(crate::services::signing::scrub_document_in(tx, firm_id, document_id)).await?;

    let version_paths = tx
        .query(
            "SELECT disk, storage_path
             FROM vault_document_versions
             WHERE firm_id = $1 AND document_id = $2 AND erased_at IS NULL
             FOR UPDATE",
        )
        .bind(firm_id)
        .bind(document_id)
        .select_as::<(String, String)>()
        .await?;

    tx.query(
        "UPDATE vault_document_versions
         SET data_key_encrypted = '',
             change_note_encrypted = NULL,
             storage_path = 'erased/versions/' || firm_id::text || '/' || id::text,
             erased_at = now()
         WHERE firm_id = $1 AND document_id = $2 AND erased_at IS NULL",
    )
    .bind(firm_id)
    .bind(document_id)
    .update()
    .await?;

    tx.query(
        "UPDATE vault_documents
         SET title_encrypted = '',
             data_key_encrypted = '',
             transcript_encrypted = NULL,
             digitized_by_name_encrypted = NULL,
             digitization_process_encrypted = NULL,
             legal_hold_reason_encrypted = NULL,
             lifecycle_state = 'descartado',
             deleted_at = COALESCE(deleted_at, now()),
             updated_at = now(),
             erased_at = now()
         WHERE firm_id = $1 AND id = $2 AND erased_at IS NULL",
    )
    .bind(firm_id)
    .bind(document_id)
    .update()
    .await?;

    // Drafts generated from templates keep resolved merge-field values only while their Vault document exists (ADR 0066).
    tx.query(
        "UPDATE document_generations
         SET values_encrypted = NULL, scrubbed_at = now()
         WHERE firm_id = $1 AND vault_document_id = $2 AND values_encrypted IS NOT NULL",
    )
    .bind(firm_id)
    .bind(document_id)
    .update()
    .await?;

    tx.query("SELECT set_config('actaz.erasure', $1, true)")
        .bind(prev_erasure)
        .statement()
        .await?;

    let mut all_paths = Vec::with_capacity(1 + version_paths.len());
    all_paths.push((doc_disk, doc_path));
    for vp in version_paths {
        if vp.1 != all_paths[0].1 {
            all_paths.push(vp);
        }
    }
    Ok(all_paths)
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
    let _ = laravel::queue::dispatch(crate::jobs::IndexRagSource {
        firm_id,
        source_type: crate::models::rag_chunk::SOURCE_VAULT_DOCUMENT.to_string(),
        source_id: document_id,
    })
    .await;
}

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
    if let Some(etag) = source.etag
        && let Some(existing) = by_external_source(
            firm_id,
            source.connector,
            source.drive_id,
            source.item_id,
            etag,
            input.legal_case_id,
            input.contact_id,
        )
        .await?
    {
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

    let doc = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(actual_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(500))?;

    if created_new {
        let _ = laravel::queue::dispatch(crate::jobs::IndexRagSource {
            firm_id,
            source_type: crate::models::rag_chunk::SOURCE_VAULT_DOCUMENT.to_string(),
            source_id: doc.id,
        })
        .await;
    }
    Ok((doc, created_new))
}

/// Inserts a prepared external document inside an existing transaction, idempotent on `(connector, drive_id, item_id, etag)`.
pub async fn insert_external_prepared(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    prepared: &PreparedDocument,
    input: &NewDocument<'_>,
    source: &ExternalSource<'_>,
) -> laravel::Result<(i64, bool)> {
    if let Some(etag) = source.etag
        && let Some(existing_id) = tx
            .query(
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
            .await?
    {
        return Ok((existing_id, false));
    }

    let inserted = tx
        .query(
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
        .await?;

    if let Some(new_id) = inserted {
        insert_initial_version_in(tx, prepared, input.uploaded_by_id).await?;
        if input.record_upload
            && let Some(user_id) = input.uploaded_by_id
        {
            record_access_in(tx, prepared.firm_id, new_id, user_id, "upload").await?;
        }
        return Ok((new_id, true));
    }

    if let Some(etag) = source.etag
        && let Some(existing_id) = tx
            .query(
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
            .await?
    {
        return Ok((existing_id, false));
    }
    Err(laravel::abort(500))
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

async fn insert_initial_version_in(
    tx: &mut AnyTransaction<'_>,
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
    tx: &mut AnyTransaction<'_>,
    prepared: &PreparedDocument,
    input: &NewDocument<'_>,
    source_filing_proof_id: Option<i64>,
) -> laravel::Result<i64> {
    let inserted = tx
        .query(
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
        .await?;

    if let Some(id) = inserted {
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

async fn by_filing_proof_in(tx: &mut AnyTransaction<'_>, firm_id: i64, proof_id: i64) -> laravel::Result<Option<i64>> {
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

pub fn title(document: &VaultDocument) -> laravel::Result<String> {
    let data_key = unwrap_data_key(document.firm_id, document.id, &document.data_key_encrypted)?;
    let encrypted_title = decode_database_envelope(&document.title_encrypted)?;
    let aad = associated_data(document.firm_id, document.id, b"title");
    let title = decrypt_envelope(&data_key, &aad, encrypted_title)?;
    String::from_utf8(title).map_err(|_| laravel::abort(500))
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

pub async fn discard_object(path: &str) -> laravel::Result<()> {
    storage::disk(VAULT_DISK)?.delete(path).await
}

/// Completes the durable cleanup step after a filing proof's verified Vault copy has committed.
pub async fn complete_source_cleanup(proof: &mut FilingProof) -> laravel::Result<()> {
    if !proof.source_cleanup_pending {
        return Ok(());
    }
    let firm_id = proof.firm_id;
    let proof_id = proof.id;
    Box::pin(db::transaction(async |tx| {
        let Some((pending, source_disk, source_path, size, sha256)) = tx
            .query(
                "SELECT source_cleanup_pending,source_cleanup_disk,source_cleanup_path,size,sha256
                 FROM filing_proofs WHERE firm_id=$1 AND id=$2 FOR UPDATE",
            )
            .bind(firm_id)
            .bind(proof_id)
            .select_as::<(bool, Option<String>, Option<String>, i64, String)>()
            .await?
            .into_iter()
            .next()
        else {
            return Err(laravel::abort(404));
        };
        if !pending {
            return Ok(());
        }
        let document = by_filing_proof(firm_id, proof_id)
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        let bytes = contents(&document).await?;
        if bytes.len() as i64 != size || hex::encode(Sha256::digest(&bytes)) != sha256 {
            return Err(laravel::abort(500));
        }
        let source_disk = source_disk.ok_or_else(|| laravel::abort(500))?;
        let source_path = source_path.ok_or_else(|| laravel::abort(500))?;
        if source_disk != document.disk || source_path != document.storage_path {
            storage::disk(&source_disk)?.delete(&source_path).await?;
        }
        tx.query(
            "UPDATE filing_proofs SET source_cleanup_pending=FALSE,source_cleanup_disk=NULL,source_cleanup_path=NULL
             WHERE firm_id=$1 AND id=$2 AND source_cleanup_pending=TRUE",
        )
        .bind(firm_id)
        .bind(proof_id)
        .update()
        .await?;
        Ok(())
    }))
    .await?;
    proof.source_cleanup_pending = false;
    proof.source_cleanup_disk = None;
    proof.source_cleanup_path = None;
    Ok(())
}

pub async fn soft_delete(user_id: i64, document: &mut VaultDocument) -> laravel::Result<()> {
    if document.deleted_at.is_some() {
        return Err(laravel::abort(404));
    }
    if document.retention_obligation || document.source_filing_proof_id.is_some() || document.kind == "receipt" {
        return Err(field_error(
            "document",
            "Este documento está sujeito a prazo legal de guarda e não pode ser removido antes do término.",
        ));
    }
    let deleted_at = laravel::now().timestamp();
    db::transaction(async |tx| {
        let retained = tx
            .query("SELECT retention_obligation OR source_filing_proof_id IS NOT NULL OR kind='receipt' FROM vault_documents WHERE firm_id=$1 AND id=$2 AND deleted_at IS NULL FOR UPDATE")
            .bind(document.firm_id)
            .bind(document.id)
            .scalar::<bool>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if retained {
            return Err(field_error(
                "document",
                "Este documento está sujeito a prazo legal de guarda e não pode ser removido antes do término.",
            ));
        }
        crate::services::signing::ensure_no_open_request_in(tx, document.firm_id, document.id).await?;
        let affected = tx
            .query("UPDATE vault_documents SET deleted_at=$1,updated_at=$1 WHERE firm_id=$2 AND id=$3 AND deleted_at IS NULL")
            .bind(deleted_at)
            .bind(document.firm_id)
            .bind(document.id)
            .update()
            .await?;
        if affected != 1 {
            return Err(laravel::abort(404));
        }
        crate::services::rag::purge_source_in(tx, document.firm_id, "vault_document", document.id).await?;
        record_access_in(tx, document.firm_id, document.id, user_id, "delete").await
    })
    .await?;
    document.deleted_at = Some(deleted_at);
    document.updated_at = deleted_at;
    Ok(())
}

async fn record_access_in(
    tx: &mut AnyTransaction<'_>,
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

/// Re-wraps Vault data keys and re-encrypts stored transcripts after APP_KEY rotation.
/// Titles and file contents use their data keys and remain unchanged.
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    Box::pin(db::transaction(async |tx| {
        let rows = tx
            .query("SELECT id,firm_id,data_key_encrypted FROM vault_documents WHERE erased_at IS NULL ORDER BY firm_id,id FOR UPDATE")
            .select_as::<StoredKey>()
            .await?;
        let mut rotated = 0;
        for row in rows {
            let (data_key, used_previous_key) =
                unwrap_data_key_with_key_id(row.firm_id, row.id, &row.data_key_encrypted)?;
            if used_previous_key {
                let wrapped = wrap_data_key(row.firm_id, row.id, &data_key)?;
                tx.query("UPDATE vault_documents SET data_key_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(wrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
        }
        let transcripts = tx
            .query(
                "SELECT id,firm_id,transcript_encrypted FROM vault_documents
                 WHERE erased_at IS NULL AND transcript_encrypted IS NOT NULL
                 ORDER BY firm_id,id FOR UPDATE",
            )
            .select_as::<StoredTranscript>()
            .await?;
        for row in transcripts {
            if let Some(value) = row.transcript_encrypted
                && value.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(value.as_str())?;
                tx.query("UPDATE vault_documents SET transcript_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(rewrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
        }

        // Rotate new GED encrypted columns on vault_documents.
        #[derive(FromRow)]
        struct GedDocEncrypted {
            id: i64,
            firm_id: i64,
            digitized_by_name_encrypted: Option<laravel::crypt::Encrypted<String>>,
            digitization_process_encrypted: Option<laravel::crypt::Encrypted<String>>,
            legal_hold_reason_encrypted: Option<laravel::crypt::Encrypted<String>>,
        }
        let ged_docs = tx
            .query(
                "SELECT id, firm_id, digitized_by_name_encrypted, digitization_process_encrypted, legal_hold_reason_encrypted
                 FROM vault_documents
                 WHERE erased_at IS NULL
                   AND (digitized_by_name_encrypted IS NOT NULL
                        OR digitization_process_encrypted IS NOT NULL
                        OR legal_hold_reason_encrypted IS NOT NULL)
                 ORDER BY firm_id, id FOR UPDATE",
            )
            .select_as::<GedDocEncrypted>()
            .await?;
        for row in ged_docs {
            if let Some(v) = row.digitized_by_name_encrypted
                && v.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(v.as_str())?;
                tx.query("UPDATE vault_documents SET digitized_by_name_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(rewrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
            if let Some(v) = row.digitization_process_encrypted
                && v.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(v.as_str())?;
                tx.query("UPDATE vault_documents SET digitization_process_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(rewrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
            if let Some(v) = row.legal_hold_reason_encrypted
                && v.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(v.as_str())?;
                tx.query("UPDATE vault_documents SET legal_hold_reason_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(rewrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
        }

        // Rotate immutable GED tables under transaction-local GUC with save/restore.
        let prev_rotation = tx
            .query("SELECT current_setting('actaz.vault_key_rotation', true)")
            .scalar::<Option<String>>()
            .await?
            .flatten()
            .unwrap_or_default();
        tx.query("SELECT set_config('actaz.vault_key_rotation', 'on', true)")
            .statement()
            .await?;

        #[derive(FromRow)]
        struct VersionRow {
            id: i64,
            firm_id: i64,
            document_id: i64,
            data_key_encrypted: String,
            change_note_encrypted: Option<laravel::crypt::Encrypted<String>>,
        }
        let versions = tx
            .query(
                "SELECT id, firm_id, document_id, data_key_encrypted, change_note_encrypted
                 FROM vault_document_versions
                 WHERE erased_at IS NULL
                 ORDER BY firm_id, id FOR UPDATE",
            )
            .select_as::<VersionRow>()
            .await?;
        for row in versions {
            let (data_key, used_prev) =
                unwrap_data_key_with_key_id(row.firm_id, row.document_id, &row.data_key_encrypted)?;
            if used_prev {
                let wrapped = wrap_data_key(row.firm_id, row.document_id, &data_key)?;
                tx.query(
                    "UPDATE vault_document_versions SET data_key_encrypted = $1 WHERE firm_id = $2 AND id = $3",
                )
                .bind(wrapped)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                rotated += 1;
            }
            if let Some(v) = row.change_note_encrypted
                && v.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(v.as_str())?;
                tx.query(
                    "UPDATE vault_document_versions SET change_note_encrypted = $1 WHERE firm_id = $2 AND id = $3",
                )
                .bind(rewrapped)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                rotated += 1;
            }
        }

        #[derive(FromRow)]
        struct SingleEnc {
            id: i64,
            firm_id: i64,
            val: Option<laravel::crypt::Encrypted<String>>,
        }
        let lifecycle_reasons = tx
            .query(
                "SELECT id, firm_id, reason_encrypted AS val
                 FROM vault_document_lifecycle_logs
                 WHERE reason_encrypted IS NOT NULL
                 ORDER BY id FOR UPDATE",
            )
            .select_as::<SingleEnc>()
            .await?;
        for row in lifecycle_reasons {
            if let Some(v) = row.val
                && v.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(v.as_str())?;
                tx.query("UPDATE vault_document_lifecycle_logs SET reason_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(rewrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
        }

        #[derive(FromRow)]
        struct DisposalReqEnc {
            id: i64,
            firm_id: i64,
            reason_encrypted: laravel::crypt::Encrypted<String>,
            decision_note_encrypted: Option<laravel::crypt::Encrypted<String>>,
        }
        let disposal_reqs = tx
            .query(
                "SELECT id, firm_id, reason_encrypted, decision_note_encrypted
                 FROM vault_disposal_requests
                 ORDER BY id FOR UPDATE",
            )
            .select_as::<DisposalReqEnc>()
            .await?;
        for row in disposal_reqs {
            if row.reason_encrypted.uses_previous_key() {
                let rewrapped = laravel::crypt::encrypt_string(row.reason_encrypted.as_str())?;
                tx.query(
                    "UPDATE vault_disposal_requests SET reason_encrypted = $1 WHERE firm_id = $2 AND id = $3",
                )
                .bind(rewrapped)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                rotated += 1;
            }
            if let Some(v) = row.decision_note_encrypted
                && v.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(v.as_str())?;
                tx.query(
                    "UPDATE vault_disposal_requests SET decision_note_encrypted = $1 WHERE firm_id = $2 AND id = $3",
                )
                .bind(rewrapped)
                .bind(row.firm_id)
                .bind(row.id)
                .update()
                .await?;
                rotated += 1;
            }
        }

        let disposal_terms = tx
            .query(
                "SELECT id, firm_id, reason_encrypted AS val
                 FROM vault_disposal_terms
                 ORDER BY id FOR UPDATE",
            )
            .select_as::<SingleEnc>()
            .await?;
        for row in disposal_terms {
            if let Some(v) = row.val
                && v.uses_previous_key()
            {
                let rewrapped = laravel::crypt::encrypt_string(v.as_str())?;
                tx.query("UPDATE vault_disposal_terms SET reason_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                    .bind(rewrapped)
                    .bind(row.firm_id)
                    .bind(row.id)
                    .update()
                    .await?;
                rotated += 1;
            }
        }

        tx.query("SELECT set_config('actaz.vault_key_rotation', $1, true)")
            .bind(prev_rotation)
            .statement()
            .await?;

        Ok(rotated)
    }))
    .await
}

fn wrap_data_key(firm_id: i64, id: i64, data_key: &[u8; 32]) -> laravel::Result<String> {
    let encrypter = laravel::crypt::Encrypter::from_config(&laravel::config().app)?;
    let wrap_key = derive_app_key(encrypter.key());
    let aad = associated_data(firm_id, id, b"wrapped-key");
    Ok(encode_database_envelope(encrypt_envelope(&wrap_key, &aad, data_key)?))
}

fn unwrap_data_key(firm_id: i64, id: i64, envelope: &str) -> laravel::Result<[u8; 32]> {
    unwrap_data_key_with_key_id(firm_id, id, envelope).map(|(key, _)| key)
}

fn unwrap_data_key_with_key_id(firm_id: i64, id: i64, envelope: &str) -> laravel::Result<([u8; 32], bool)> {
    let encrypted = decode_database_envelope(envelope)?;
    let aad = associated_data(firm_id, id, b"wrapped-key");
    let config = laravel::config();
    let mut app_keys = Vec::with_capacity(config.app.previous_keys.len() + 1);
    let current = laravel::crypt::Encrypter::from_config(&config.app)?;
    app_keys.push((derive_app_key(current.key()), false));
    for key in &config.app.previous_keys {
        let previous = laravel::crypt::Encrypter::new(key.as_bytes(), laravel::crypt::Cipher::Aes256Gcm)?;
        app_keys.push((derive_app_key(previous.key()), true));
    }
    for (key, previous) in app_keys {
        if let Some(plaintext) = try_decrypt_envelope(&key, &aad, &encrypted)
            && let Ok(data_key) = <[u8; 32]>::try_from(plaintext)
        {
            return Ok((data_key, previous));
        }
    }
    Err(laravel::abort(500))
}

fn derive_app_key(key: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(APP_KEY_DOMAIN);
    hash.update(key);
    hash.finalize().into()
}

fn associated_data(firm_id: i64, id: i64, purpose: &[u8]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(30 + purpose.len());
    aad.extend_from_slice(b"actaz-vault\0");
    aad.push(FORMAT_VERSION);
    aad.extend_from_slice(&firm_id.to_be_bytes());
    aad.extend_from_slice(&id.to_be_bytes());
    aad.extend_from_slice(&(purpose.len() as u16).to_be_bytes());
    aad.extend_from_slice(purpose);
    aad
}

fn encrypt_envelope(key: &[u8; 32], aad: &[u8], plaintext: &[u8]) -> laravel::Result<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| laravel::abort(500))?;
    let nonce = uuid::Uuid::new_v4();
    let nonce_bytes: [u8; NONCE_BYTES] = nonce.as_bytes()[..NONCE_BYTES]
        .try_into()
        .map_err(|_| laravel::abort(500))?;
    let nonce = Nonce::from(nonce_bytes);
    let ciphertext = cipher
        .encrypt(&nonce, Payload { msg: plaintext, aad })
        .map_err(|_| laravel::abort(500))?;
    let mut envelope = Vec::with_capacity(ENVELOPE_HEADER_BYTES + ciphertext.len());
    envelope.extend_from_slice(ENVELOPE_PREFIX);
    envelope.push(FORMAT_VERSION);
    envelope.extend_from_slice(&nonce_bytes);
    envelope.extend_from_slice(&ciphertext);
    Ok(envelope)
}

fn decrypt_envelope(key: &[u8; 32], aad: &[u8], envelope: Vec<u8>) -> laravel::Result<Vec<u8>> {
    try_decrypt_envelope(key, aad, &envelope).ok_or_else(|| laravel::abort(500))
}

fn try_decrypt_envelope(key: &[u8; 32], aad: &[u8], envelope: &[u8]) -> Option<Vec<u8>> {
    if envelope.len() < ENVELOPE_HEADER_BYTES + TAG_BYTES
        || &envelope[..ENVELOPE_PREFIX.len()] != ENVELOPE_PREFIX
        || envelope[ENVELOPE_PREFIX.len()] != FORMAT_VERSION
    {
        return None;
    }
    let nonce_start = ENVELOPE_PREFIX.len() + 1;
    let nonce_end = nonce_start + NONCE_BYTES;
    let nonce_bytes: [u8; NONCE_BYTES] = envelope[nonce_start..nonce_end].try_into().ok()?;
    let nonce = Nonce::from(nonce_bytes);
    let cipher = Aes256Gcm::new_from_slice(key).ok()?;
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: &envelope[nonce_end..],
                aad,
            },
        )
        .ok()
}

fn encode_database_envelope(envelope: Vec<u8>) -> String {
    format!(
        "{WRAPPED_KEY_PREFIX}{}",
        base64::engine::general_purpose::STANDARD.encode(envelope)
    )
}

fn decode_database_envelope(envelope: &str) -> laravel::Result<Vec<u8>> {
    let encoded = envelope
        .strip_prefix(WRAPPED_KEY_PREFIX)
        .ok_or_else(|| laravel::abort(500))?;
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| laravel::abort(500))
}
