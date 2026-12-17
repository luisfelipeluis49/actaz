use crate::common::finance::category_id;
use app::config::filesystems::CASE_EXPENSE_RECEIPTS_DISK;
use app::services::case_expenses;
use laravel::crypt::Encrypted;
use laravel::db::query;
use laravel::http::client::Attachment;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;
use sha2::Digest;

use super::{expense, setup};

#[test]
fn receipt_magic_and_size_are_checked_from_bytes() {
    assert_eq!(case_expenses::receipt_mime(b"%PDF-1.7\n"), Some("application/pdf"));
    assert_eq!(case_expenses::receipt_mime(&[0xff, 0xd8, 0xff, 0]), Some("image/jpeg"));
    assert_eq!(case_expenses::receipt_mime(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
    assert_eq!(case_expenses::receipt_mime(b"not a PDF"), None);
    assert!(case_expenses::receipt_size_valid(1));
    assert!(case_expenses::receipt_size_valid(10 * 1024 * 1024));
    assert!(!case_expenses::receipt_size_valid(0));
    assert!(!case_expenses::receipt_size_valid(10 * 1024 * 1024 + 1));
}

#[test]
fn receipt_download_filename_is_safe_and_uses_the_detected_extension() {
    let disposition = case_expenses::receipt_content_disposition("../relatório\r\n悪意.exe", "application/pdf");
    assert!(disposition.starts_with("attachment; filename=\""));
    assert!(disposition.contains("filename*=UTF-8''relat%C3%B3rio%E6%82%AA%E6%84%8F.pdf"));
    assert!(!disposition.contains("\r"));
    assert!(!disposition.contains("\n"));
    assert!(!disposition.contains(".exe"));
    assert!(disposition.ends_with(".pdf"));
}

#[laravel::test]
async fn receipt_upload_rejects_fake_signatures_and_stores_valid_files(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, _, _) = setup().await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id(firm.id, "custas_adiantadas").await?,
        "paga_pelo_cliente",
        false,
    )
    .await?;
    app.post(format!("/erp/financeiro/despesas/{expense_id}/comprovantes"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach(
            "receipt",
            Attachment::from_data(b"not really a pdf".to_vec(), "fraude.pdf"),
        )
        .await
        .assert_status(422);
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_receipts WHERE firm_id={firm.id} AND expense_id={expense_id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );

    let pdf = b"%PDF-1.7\ncomprovante\n%%EOF".to_vec();
    app.post(format!("/erp/financeiro/despesas/{expense_id}/comprovantes"))
        .acting_as(&admin)
        .attach("receipt", Attachment::from_data(pdf.clone(), "nota fiscal.pdf"))
        .await
        .assert_redirect();
    let receipt = query!("SELECT id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted AS original_name FROM case_expense_receipts WHERE firm_id={firm.id} AND expense_id={expense_id}")
        .select_one_as::<(i64,String,String,i64,String,Encrypted<String>)>()
        .await?
        .unwrap();
    assert!(
        receipt
            .1
            .starts_with(&format!("case-expenses/{}/{expense_id}/", firm.id))
    );
    assert!(!receipt.1.contains("nota fiscal"));
    assert_eq!(receipt.2, hex::encode(sha2::Sha256::digest(&pdf)));
    assert_eq!(receipt.3, pdf.len() as i64);
    assert_eq!(receipt.4, "application/pdf");
    assert_eq!(receipt.5.as_str(), "nota fiscal.pdf");
    let stored = storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?.get(&receipt.1).await?;
    assert!(!stored.starts_with(b"%PDF-"));
    assert!(!String::from_utf8_lossy(&stored).contains("comprovante"));
    app.get(format!("/storage/{}", receipt.1)).await.assert_status(404);
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.expense.receipt_added' AND subject_id={receipt.0}")
            .scalar::<serde_json::Value>()
            .await?,
        Some(json!({"kind":"receipt","expense_id":expense_id}))
    );
    Ok(())
}

#[laravel::test]
async fn receipt_accepts_ten_mib_and_rejects_one_byte_over(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, _, _) = setup().await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id(firm.id, "custas_adiantadas").await?,
        "paga_pelo_cliente",
        false,
    )
    .await?;
    let mut ten_mib = vec![b'x'; 10 * 1024 * 1024];
    ten_mib[..8].copy_from_slice(b"%PDF-1.7");
    app.post(format!("/erp/financeiro/despesas/{expense_id}/comprovantes"))
        .acting_as(&admin)
        .attach("receipt", Attachment::from_data(ten_mib, "dez-megabytes.pdf"))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT size_bytes FROM case_expense_receipts WHERE firm_id={firm.id} AND expense_id={expense_id}")
            .scalar::<i64>()
            .await?,
        Some(10 * 1024 * 1024)
    );
    let mut too_large = vec![b'x'; 10 * 1024 * 1024 + 1];
    too_large[..8].copy_from_slice(b"%PDF-1.7");
    app.post(format!("/erp/financeiro/despesas/{expense_id}/comprovantes"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach("receipt", Attachment::from_data(too_large, "grande-demais.pdf"))
        .await
        .assert_status(422);
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_receipts WHERE firm_id={firm.id} AND expense_id={expense_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    Ok(())
}

#[laravel::test]
async fn failed_receipt_metadata_write_cleans_the_private_object(app: Application) -> laravel::Result<()> {
    use laravel::stream::TryStreamExt;

    let (firm, admin, _, legal_case, _, _) = setup().await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id(firm.id, "custas_adiantadas").await?,
        "paga_pelo_cliente",
        false,
    )
    .await?;
    query!("CREATE FUNCTION reject_case_receipt_audit() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN IF NEW.action='finance.expense.receipt_added' THEN RAISE EXCEPTION 'forced receipt audit failure'; END IF; RETURN NEW; END;
    $$").statement().await?;
    query!("CREATE TRIGGER reject_case_receipt_audit BEFORE INSERT ON activity_log FOR EACH ROW EXECUTE FUNCTION reject_case_receipt_audit()")
        .statement().await?;
    app.post(format!("/erp/financeiro/despesas/{expense_id}/comprovantes"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach(
            "receipt",
            Attachment::from_data(b"%PDF-1.7\ncleanup\n".to_vec(), "cleanup.pdf"),
        )
        .await
        .assert_status(500);
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_receipts WHERE firm_id={firm.id} AND expense_id={expense_id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    let disk = storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?;
    assert!(disk.all_files("").try_collect::<Vec<_>>().await?.is_empty());
    Ok(())
}
