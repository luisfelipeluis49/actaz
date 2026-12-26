use laravel::crypt::{Cipher, Encrypter};
use laravel::db::Transaction;
use laravel::http::UploadedFile;
use laravel::{crypt, db, storage};
use serde_json::json;
use sha2::{Digest, Sha256};

use super::helpers::{audit, field_error};
use super::{RECEIPT_CIPHERTEXT_LIMIT, RECEIPT_MAX_BYTES, Receipt, StoredReceipt};
use crate::config::filesystems::CASE_EXPENSE_RECEIPTS_DISK;
use crate::support::key_rotation::rewrap;
use crate::support::lenient_encrypted::shown;

const RECEIPTS: &str = "case_expense_receipts";

pub async fn receipts(firm_id: i64, expense_id: i64) -> laravel::Result<Vec<Receipt>> {
    let rows = db::query!("SELECT id,original_name_encrypted AS original_name,sha256,size_bytes,mime_type,storage_key,data_key_encrypted FROM case_expense_receipts WHERE firm_id={firm_id} AND expense_id={expense_id} ORDER BY id")
        .select_as::<StoredReceipt>().await?;
    rows.into_iter()
        .map(|row| {
            Ok(Receipt {
                id: row.id,
                original_name: shown(&row.original_name, RECEIPTS, row.id),
                sha256: row.sha256,
                size_bytes: row.size_bytes,
                mime_type: row.mime_type,
            })
        })
        .collect()
}

pub async fn store_receipt(
    firm_id: i64,
    expense_id: i64,
    file: &UploadedFile,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    let bytes = file.bytes().await?;
    let mime =
        receipt_mime(&bytes).ok_or_else(|| field_error("receipt", "Envie um arquivo PDF, JPEG ou PNG válido."))?;
    if !receipt_size_valid(bytes.len()) {
        return Err(field_error("receipt", "O comprovante deve ter até 10 MB."));
    }
    let checksum = hex::encode(Sha256::digest(&bytes));
    let name = clean_filename(file.client_name());
    let encrypted_name = crypt::encrypt_string(&name)?;
    let (encrypted_bytes, encrypted_data_key) = encrypt_receipt_payload(&bytes)?;
    let key = new_receipt_storage_key(firm_id, expense_id).await?;
    // TODO(#59): migrate receipt objects and metadata into the Vault when it lands.
    let disk = storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?;
    disk.put(&key, encrypted_bytes).await?;
    let metadata = ReceiptMetadata {
        checksum,
        size_bytes: bytes.len() as i64,
        mime,
        name_encrypted: encrypted_name,
        data_key_encrypted: encrypted_data_key,
    };
    let result =
        db::transaction(async |tx| insert_receipt_tx(tx, firm_id, expense_id, audit_user_id, &key, metadata).await)
            .await;
    if result.is_err() && disk.delete(&key).await.is_err() {
        let _ = db::query!("INSERT INTO case_expense_receipt_deletion_outbox(firm_id,storage_key) VALUES ({firm_id},{key}) ON CONFLICT (firm_id,storage_key) DO NOTHING")
            .insert().await;
    }
    result
}

/// Encrypted receipt fields written next to the stored object.
struct ReceiptMetadata {
    checksum: String,
    size_bytes: i64,
    mime: &'static str,
    name_encrypted: String,
    data_key_encrypted: String,
}

/// Encrypts the receipt bytes under a fresh data key; returns the ciphertext and the encrypted data key.
fn encrypt_receipt_payload(bytes: &[u8]) -> laravel::Result<(Vec<u8>, String)> {
    let data_key = Encrypter::generate_key(Cipher::Aes256Gcm);
    let data_encrypter = Encrypter::new(data_key.as_bytes(), Cipher::Aes256Gcm)?;
    let encrypted_bytes = data_encrypter.encrypt(hex::encode(bytes))?.into_bytes();
    let encrypted_data_key = crypt::encrypt_string(&data_key)?;
    Ok((encrypted_bytes, encrypted_data_key))
}

async fn new_receipt_storage_key(firm_id: i64, expense_id: i64) -> laravel::Result<String> {
    let random = db::query!("SELECT gen_random_uuid()::text AS key")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    Ok(format!("case-expenses/{firm_id}/{expense_id}/{random}.enc"))
}

/// Receipts can only be attached while the expense is still registered (row locked for the insert).
async fn ensure_expense_registered_tx(tx: &mut Transaction<'_>, firm_id: i64, expense_id: i64) -> laravel::Result<()> {
    let status = tx
        .query("SELECT status FROM case_expenses WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(expense_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if status != "registrada" {
        return Err(field_error(
            "receipt",
            "Só é possível anexar comprovantes a despesas registradas.",
        ));
    }
    Ok(())
}

async fn insert_receipt_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
    audit_user_id: i64,
    key: &str,
    metadata: ReceiptMetadata,
) -> laravel::Result<i64> {
    ensure_expense_registered_tx(tx, firm_id, expense_id).await?;
    let id = tx
        .query("INSERT INTO case_expense_receipts (firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted) VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id")
        .bind(firm_id)
        .bind(expense_id)
        .bind(key)
        .bind(metadata.checksum)
        .bind(metadata.size_bytes)
        .bind(metadata.mime)
        .bind(metadata.name_encrypted)
        .bind(metadata.data_key_encrypted)
        .insert_returning_id()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    audit(
        tx,
        firm_id,
        audit_user_id,
        "finance.expense.receipt_added",
        "CaseExpenseReceipt",
        id,
        json!({"kind":"receipt","expense_id":expense_id}),
    )
    .await?;
    Ok(id)
}

pub async fn download_receipt(firm_id: i64, receipt_id: i64) -> laravel::Result<(Vec<u8>, String, String)> {
    let row = db::query!("SELECT id,original_name_encrypted AS original_name,sha256,size_bytes,mime_type,storage_key,data_key_encrypted FROM case_expense_receipts WHERE firm_id={firm_id} AND id={receipt_id}")
        .select_one_as::<StoredReceipt>().await?.ok_or_else(|| laravel::abort(404))?;
    let disk = storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?;
    let contents = disk.get_with_limit(&row.storage_key, RECEIPT_CIPHERTEXT_LIMIT).await?;
    let Ok(Some(data_key)) = row.data_key_encrypted.read(RECEIPTS, row.id) else {
        return Err(laravel::abort_with(
            422,
            "O arquivo do comprovante está ilegível. Fale com o suporte.",
        ));
    };
    let data_encrypter = Encrypter::new(data_key.as_bytes(), Cipher::Aes256Gcm)?;
    let encoded_bytes: String =
        data_encrypter.decrypt(std::str::from_utf8(&contents).map_err(|_| laravel::abort(500))?)?;
    let bytes = hex::decode(encoded_bytes).map_err(|_| laravel::abort(500))?;
    if bytes.len() as i64 != row.size_bytes || hex::encode(Sha256::digest(&bytes)) != row.sha256 {
        return Err(laravel::abort(500));
    }
    // The file itself is healthy, so it only gets a plain name.
    let name = row.original_name.read(RECEIPTS, row.id).ok().flatten().cloned();
    Ok((bytes, row.mime_type, name.unwrap_or_default()))
}

/// Removes a receipt after its shared finance retention date, unless a tax proceeding is open.
pub async fn delete_receipt(firm_id: i64, receipt_id: i64, audit_user_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        tx.query("SELECT e.id FROM case_expenses e JOIN case_expense_receipts r ON r.firm_id=e.firm_id AND r.expense_id=e.id WHERE e.firm_id=$1 AND r.id=$2 FOR UPDATE OF e")
            .bind(firm_id).bind(receipt_id).scalar::<i64>().await?
            .ok_or_else(|| laravel::abort(404))?;
        let row = tx.query("SELECT r.storage_key,r.expense_id,
            (NOT f.finance_tax_proceeding_open AND (now() AT TIME ZONE 'America/Sao_Paulo')::date >=
                finance_document_retention_until(r.firm_id,lc.contact_id,GREATEST(
                    (r.created_at AT TIME ZONE 'America/Sao_Paulo')::date,e.paid_on,
                    (SELECT max(o.received_on) FROM case_expense_opponent_reimbursements o WHERE o.firm_id=e.firm_id AND o.expense_id=e.id),
                    (SELECT max(s.paid_on) FROM case_expense_settlement_allocations a JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id WHERE a.firm_id=e.firm_id AND a.expense_id=e.id),
                    (SELECT max(i.issued_on) FROM invoices i WHERE i.firm_id=e.firm_id AND i.id=e.invoice_id)))) AS can_delete
            FROM case_expense_receipts r JOIN case_expenses e ON e.firm_id=r.firm_id AND e.id=r.expense_id
            JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
            JOIN firms f ON f.id=r.firm_id WHERE r.firm_id=$1 AND r.id=$2 FOR UPDATE OF r,e")
            .bind(firm_id).bind(receipt_id).select_one_as::<(String,i64,bool)>().await?
            .ok_or_else(||laravel::abort(404))?;
        if !row.2 { return Err(laravel::abort(422)); }
        tx.query("INSERT INTO case_expense_receipt_deletion_outbox(firm_id,storage_key) VALUES($1,$2) ON CONFLICT (firm_id,storage_key) DO NOTHING")
            .bind(firm_id).bind(&row.0).insert().await?;
        tx.query("DELETE FROM case_expense_receipts WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(receipt_id).delete().await?;
        audit(tx,firm_id,audit_user_id,"finance.expense.receipt_deleted","CaseExpenseReceipt",receipt_id,
            json!({"kind":"receipt","expense_id":row.1})).await?;
        Ok(())
    }).await?;
    let _ = retry_receipt_storage_deletions().await;
    Ok(())
}

pub async fn retry_receipt_storage_deletions() -> laravel::Result<u64> {
    let claimed = db::transaction(async |tx| {
        tx.query(
            "WITH pending AS (
            SELECT id FROM case_expense_receipt_deletion_outbox
            WHERE available_at <= now() AND (locked_until IS NULL OR locked_until < now())
            ORDER BY id FOR UPDATE SKIP LOCKED LIMIT 50
         ) UPDATE case_expense_receipt_deletion_outbox d SET locked_until=now()+interval '5 minutes'
           FROM pending p WHERE d.id=p.id RETURNING d.id,d.firm_id,d.storage_key",
        )
        .select_as::<(i64, i64, String)>()
        .await
    })
    .await?;
    let disk = storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?;
    let mut deleted = 0;
    for (id, firm_id, key) in claimed {
        if disk.delete(&key).await.is_ok() {
            db::query!("DELETE FROM case_expense_receipt_deletion_outbox WHERE firm_id={firm_id} AND id={id}")
                .delete()
                .await?;
            deleted += 1;
        } else {
            db::query!("UPDATE case_expense_receipt_deletion_outbox SET attempts=attempts+1,available_at=now()+LEAST(interval '1 day',interval '1 minute' * power(2,LEAST(attempts,10))),locked_until=NULL WHERE firm_id={firm_id} AND id={id}").update().await?;
        }
    }
    Ok(deleted)
}

pub async fn rotate_encrypted_fields() -> laravel::Result<(u64, u64)> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.case_expense_key_rotation='on'").statement().await?;
        let expenses = tx.query("SELECT id,firm_id,description_encrypted,supplier_encrypted,cancellation_reason_encrypted FROM case_expenses ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,String,Option<String>,Option<String>)>().await?;
        let mut expense_count = 0;
        for (id,firm_id,description,supplier,cancellation_reason) in expenses {
            let description = rewrap("case_expenses", id, Some(&description))?;
            let supplier = rewrap("case_expenses", id, supplier.as_deref())?;
            let cancellation_reason = rewrap("case_expenses", id, cancellation_reason.as_deref())?;
            if description.is_some() || supplier.is_some() || cancellation_reason.is_some() {
                tx.query("UPDATE case_expenses SET description_encrypted=COALESCE($1,description_encrypted),supplier_encrypted=COALESCE($2,supplier_encrypted),cancellation_reason_encrypted=COALESCE($3,cancellation_reason_encrypted) WHERE firm_id=$4 AND id=$5")
                    .bind(description).bind(supplier).bind(cancellation_reason).bind(firm_id).bind(id).update().await?;
                expense_count += 1;
            }
        }
        let receipts = tx.query("SELECT id,firm_id,original_name_encrypted,data_key_encrypted FROM case_expense_receipts ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,String,String)>().await?;
        let mut receipt_count = 0;
        for (id,firm_id,name,data_key) in receipts {
            let name = rewrap("case_expense_receipts", id, Some(&name))?;
            let data_key = rewrap("case_expense_receipts", id, Some(&data_key))?;
            if name.is_some() || data_key.is_some() {
                tx.query("UPDATE case_expense_receipts SET original_name_encrypted=COALESCE($1,original_name_encrypted),data_key_encrypted=COALESCE($2,data_key_encrypted) WHERE firm_id=$3 AND id=$4")
                    .bind(name).bind(data_key).bind(firm_id).bind(id).update().await?;
                receipt_count += 1;
            }
        }
        Ok((expense_count,receipt_count))
    }).await
}

pub fn receipt_mime(bytes: &[u8]) -> Option<&'static str> {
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

pub fn receipt_size_valid(size: usize) -> bool {
    (1..=RECEIPT_MAX_BYTES).contains(&size)
}

pub fn receipt_content_disposition(original_name: &str, mime: &str) -> String {
    let extension = match mime {
        "application/pdf" => "pdf",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        _ => "bin",
    };
    let cleaned = clean_filename(original_name);
    let stem = cleaned
        .rsplit_once('.')
        .map_or(cleaned.as_str(), |(stem, _)| stem)
        .trim();
    let stem = if stem.is_empty() { "comprovante" } else { stem };
    let filename = format!("{stem}.{extension}");
    let fallback = filename
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    let encoded = filename
        .as_bytes()
        .iter()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(byte) {
                char::from(*byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect::<String>();
    format!("attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}")
}

fn clean_filename(value: &str) -> String {
    let basename = value.rsplit(['/', '\\']).next().unwrap_or("comprovante");
    let cleaned = basename
        .chars()
        .filter(|character| !character.is_control() && *character != '"' && *character != '\\')
        .take(160)
        .collect::<String>();
    if cleaned.trim().is_empty() {
        "comprovante".to_owned()
    } else {
        cleaned
    }
}
