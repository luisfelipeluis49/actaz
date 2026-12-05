//! Private, firm-scoped document storage. Objects are encrypted before they reach a filesystem disk.

use laravel::crypt::{self, Cipher, Encrypted, Encrypter};
use laravel::db::{self, AnyTransaction, FromRow};
use laravel::http::UploadedFile;
use laravel::storage;
use sha2::{Digest, Sha256};

use crate::config::filesystems::VAULT_DISK;
use crate::models::{VaultAccessLog, VaultDocument};
use crate::services::crm_funnel::field_error;

pub const MAX_DOCUMENT_BYTES: usize = 10 * 1024 * 1024;
const MAX_CIPHERTEXT_BYTES: u64 = 32 * 1024 * 1024;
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
    pub source_filing_proof_id: Option<i64>,
    pub record_upload: bool,
}

#[derive(FromRow)]
struct StoredKey {
    id: i64,
    firm_id: i64,
    title_encrypted: Encrypted<String>,
    data_key_encrypted: Encrypted<String>,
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

pub async fn store_upload(firm_id: i64, input: NewDocument<'_>, file: &UploadedFile) -> laravel::Result<VaultDocument> {
    let bytes = file.bytes().await?;
    store_bytes(firm_id, input, bytes).await
}

/// Saves plaintext bytes only after encrypting them with a fresh AES-256-GCM data key.
pub async fn store_bytes(firm_id: i64, input: NewDocument<'_>, bytes: Vec<u8>) -> laravel::Result<VaultDocument> {
    if input.title.trim().is_empty() || input.title.len() > 255 || !DOCUMENT_KINDS.contains(&input.kind) {
        return Err(field_error("title", "Informe um título e um tipo de documento válido."));
    }
    let Some(mime) = sniff_mime(&bytes) else {
        return Err(field_error("file", "Envie um arquivo PDF, JPEG ou PNG válido."));
    };
    if bytes.is_empty() || bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(field_error("file", "O documento deve ter até 10 MB."));
    }

    let data_key = Encrypter::generate_key(Cipher::Aes256Gcm);
    let data_encrypter = Encrypter::new(data_key.as_bytes(), Cipher::Aes256Gcm)?;
    let encrypted_bytes = data_encrypter.encrypt(hex::encode(&bytes))?.into_bytes();
    let data_key_encrypted = crypt::encrypt_string(&data_key)?;
    let title_encrypted = crypt::encrypt_string(input.title.trim())?;
    let sha256 = hex::encode(Sha256::digest(&bytes));
    let size_bytes = i64::try_from(bytes.len()).map_err(|_| field_error("file", "Arquivo muito grande."))?;
    let storage_path = format!(
        "firms/{firm_id}/documents/{}.enc",
        laravel::str::ulid().to_string().to_lowercase()
    );
    let disk = storage::disk(VAULT_DISK)?;
    disk.put(&storage_path, encrypted_bytes).await?;
    let kind = input.kind;
    let legal_case_id = input.legal_case_id;
    let contact_id = input.contact_id;
    let uploaded_by_id = input.uploaded_by_id;
    let source_filing_proof_id = input.source_filing_proof_id;

    let insert = db::transaction(async |tx| {
        let id = tx.query(
            "INSERT INTO vault_documents (firm_id,title_encrypted,kind,legal_case_id,contact_id,uploaded_by_id,disk,
                storage_path,data_key_encrypted,mime_type,size_bytes,sha256,source_filing_proof_id)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) RETURNING id",
        )
        .bind(firm_id)
        .bind(title_encrypted)
        .bind(kind)
        .bind(legal_case_id)
        .bind(contact_id)
        .bind(uploaded_by_id)
        .bind(VAULT_DISK)
        .bind(&storage_path)
        .bind(data_key_encrypted)
        .bind(mime)
        .bind(size_bytes)
        .bind(&sha256)
        .bind(source_filing_proof_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
        if input.record_upload
            && let Some(user_id) = uploaded_by_id
        {
            record_access_in(tx, firm_id, id, user_id, "upload").await?;
        }
        Ok(id)
    })
    .await;
    let id = match insert {
        Ok(id) => id,
        Err(error) => {
            let _ = disk.delete(&storage_path).await;
            return Err(error);
        }
    };
    VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(500))
}

pub async fn by_filing_proof(firm_id: i64, proof_id: i64) -> laravel::Result<Option<VaultDocument>> {
    VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::source_filing_proof_id.eq(Some(proof_id)))
        .first()
        .await
}

pub async fn contents(document: &VaultDocument) -> laravel::Result<Vec<u8>> {
    let encrypted = storage::disk(&document.disk)?
        .get_with_limit(&document.storage_path, MAX_CIPHERTEXT_BYTES)
        .await?;
    let key = document.data_key_encrypted.as_str();
    let encrypter = Encrypter::new(key.as_bytes(), Cipher::Aes256Gcm)?;
    let encoded: String = encrypter.decrypt(std::str::from_utf8(&encrypted).map_err(|_| laravel::abort(500))?)?;
    let bytes = hex::decode(encoded).map_err(|_| laravel::abort(500))?;
    if bytes.len() as i64 != document.size_bytes
        || hex::encode(Sha256::digest(&bytes)) != document.sha256
        || sniff_mime(&bytes) != Some(document.mime_type.as_str())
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

pub async fn link_filing_proof(document: &VaultDocument, proof_id: i64, user_id: i64) -> laravel::Result<()> {
    let firm_id = document.firm_id;
    let document_id = document.id;
    db::transaction(async |tx| {
        tx.query("UPDATE vault_documents SET source_filing_proof_id=$1 WHERE firm_id=$2 AND id=$3")
            .bind(proof_id)
            .bind(firm_id)
            .bind(document_id)
            .update()
            .await?;
        record_access_in(tx, firm_id, document_id, user_id, "upload").await
    })
    .await
}

pub async fn discard_orphan(document: &VaultDocument) -> laravel::Result<()> {
    storage::disk(&document.disk)?.delete(&document.storage_path).await?;
    let firm_id = document.firm_id;
    let document_id = document.id;
    db::query!(
        "DELETE FROM vault_documents WHERE firm_id={firm_id} AND id={document_id} AND source_filing_proof_id IS NULL"
    )
    .delete()
    .await?;
    Ok(())
}

pub async fn soft_delete(user_id: i64, document: &mut VaultDocument) -> laravel::Result<()> {
    if document.deleted_at.is_some() {
        return Err(laravel::abort(404));
    }
    let deleted_at = laravel::now().timestamp();
    db::transaction(async |tx| {
        let affected = tx.query("UPDATE vault_documents SET deleted_at=$1,updated_at=$1 WHERE firm_id=$2 AND id=$3 AND deleted_at IS NULL")
            .bind(deleted_at)
            .bind(document.firm_id)
            .bind(document.id)
            .update()
            .await?;
        if affected != 1 {
            return Err(laravel::abort(404));
        }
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

/// Re-wraps file keys and encrypted titles after APP_KEY rotation. File ciphertext is never rewritten.
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let rows = tx
            .query("SELECT id,firm_id,title_encrypted,data_key_encrypted FROM vault_documents ORDER BY firm_id,id FOR UPDATE")
            .select_as::<StoredKey>()
            .await?;
        let mut rotated = 0;
        for row in rows {
            let title = row
                .title_encrypted
                .uses_previous_key()
                .then(|| crypt::encrypt_string(row.title_encrypted.as_str()))
                .transpose()?;
            let data_key = row
                .data_key_encrypted
                .uses_previous_key()
                .then(|| crypt::encrypt_string(row.data_key_encrypted.as_str()))
                .transpose()?;
            if title.is_some() || data_key.is_some() {
                tx.query("UPDATE vault_documents SET title_encrypted=COALESCE($1,title_encrypted),data_key_encrypted=COALESCE($2,data_key_encrypted) WHERE firm_id=$3 AND id=$4")
                    .bind(title).bind(data_key).bind(row.firm_id).bind(row.id).update().await?;
                rotated += 1;
            }
        }
        Ok(rotated)
    })
    .await
}
