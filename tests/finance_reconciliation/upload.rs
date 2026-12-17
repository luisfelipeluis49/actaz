use crate::common::members::membership_id;
use app::services::bank_reconciliation as reconciliation;
use app::services::finance;
use laravel::db::query;
use laravel::http::client::Attachment;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{PATH, account, import, parsed_csv, setup};

#[laravel::test]
async fn malformed_upload_returns_422_and_stores_nothing(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta CSV inválido", 0).await?;
    let account_text = account_id.to_string();
    app.post(format!("{PATH}/importacoes"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach(
            "statement",
            Attachment::from_data("arquivo inválido".as_bytes().to_vec(), "invalid.csv"),
        )
        .form([("account_id", account_text.as_str())])
        .await
        .assert_status(422);
    let malformed_late = "data;descricao;valor\n01/04/2027;Linha válida;1,00\n31/02/2027;Linha inválida;2,00";
    app.post(format!("{PATH}/importacoes"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach(
            "statement",
            Attachment::from_data(malformed_late.as_bytes().to_vec(), "late.csv"),
        )
        .form([("account_id", account_text.as_str())])
        .await
        .assert_status(422);
    assert_eq!(
        query!("SELECT count(*) FROM bank_statement_imports WHERE firm_id = {firm.id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    assert_eq!(
        query!("SELECT count(*) FROM bank_statement_lines WHERE firm_id = {firm.id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    Ok(())
}

#[laravel::test]
async fn multipart_upload_accepts_ofx_sgml_xml_and_csv_and_deduplicates_fitid(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta multipart", 0).await?;
    let account_text = account_id.to_string();
    for (name, bytes) in [
        (
            "statement.ofx",
            include_bytes!("../fixtures/ofx/statement-1x.ofx").as_slice(),
        ),
        (
            "statement.xml",
            include_bytes!("../fixtures/ofx/statement-2x.ofx").as_slice(),
        ),
        (
            "statement.csv",
            include_bytes!("../fixtures/ofx/statement.csv").as_slice(),
        ),
        (
            "statement-again.ofx",
            include_bytes!("../fixtures/ofx/statement-1x.ofx").as_slice(),
        ),
    ] {
        app.post(format!("{PATH}/importacoes"))
            .acting_as(&admin)
            .header("accept", "application/json")
            .attach("statement", Attachment::from_data(bytes.to_vec(), name))
            .form([("account_id", account_text.as_str())])
            .await
            .assert_status(302);
    }
    let imported =
        query!("SELECT count(*) FROM bank_statement_lines WHERE firm_id = {firm.id} AND account_id = {account_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(imported, 6);
    let latest = query!("SELECT skipped FROM (SELECT i.id, (i.line_count - count(l.id))::bigint AS skipped FROM bank_statement_imports i LEFT JOIN bank_statement_lines l ON l.firm_id = i.firm_id AND l.import_id = i.id WHERE i.firm_id = {firm.id} AND i.account_id = {account_id} GROUP BY i.id ORDER BY i.id DESC LIMIT 1) t")
        .scalar::<i64>().await?.unwrap();
    assert_eq!(latest, 2, "re-imported FITIDs should be skipped");
    Ok(())
}

#[laravel::test]
async fn account_number_and_multiple_statement_checks_do_not_store_imports(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta com final", 0).await?;
    query!("UPDATE finance_accounts SET account_number_last4 = '1234' WHERE firm_id = {firm.id} AND id = {account_id}")
        .update()
        .await?;
    let source = std::str::from_utf8(include_bytes!("../fixtures/ofx/statement-1x.ofx")).unwrap();
    let mismatch = source.replace(
        "<BANKMSGSRSV1>",
        "<BANKMSGSRSV1><BANKACCTFROM><ACCTID>00009999</ACCTID></BANKACCTFROM>",
    );
    let member = membership_id(firm.id, admin.id).await?;
    let parsed = reconciliation::parse_statement(mismatch.as_bytes()).unwrap();
    assert!(
        reconciliation::import_statement(firm.id, account_id, parsed, member, admin.id)
            .await
            .is_err()
    );
    assert_eq!(
        query!("SELECT count(*) FROM bank_statement_imports WHERE firm_id = {firm.id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    let matching = source.replace(
        "<BANKMSGSRSV1>",
        "<BANKMSGSRSV1><BANKACCTFROM><ACCTID>00001234</ACCTID></BANKACCTFROM>",
    );
    let parsed = reconciliation::parse_statement(matching.as_bytes()).unwrap();
    assert_eq!(
        reconciliation::import_statement(firm.id, account_id, parsed, member, admin.id)
            .await?
            .imported,
        2
    );

    let account_text = account_id.to_string();
    let multiple = source.replace("<OFX>", "<OFX><STMTRS><STMTRS>");
    let response = app
        .post(format!("{PATH}/importacoes"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach(
            "statement",
            Attachment::from_data(multiple.into_bytes(), "multiple.ofx"),
        )
        .form([("account_id", account_text.as_str())])
        .await;
    response.assert_status(422);
    assert!(response.text().contains("mais de uma conta"));
    Ok(())
}

#[laravel::test]
async fn imports_skip_duplicates_and_keep_encrypted_memos(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta de importação", 0).await?;
    let member = membership_id(firm.id, admin.id).await?;
    let first = import(firm.id, account_id, member, admin.id).await?;
    let second = import(firm.id, account_id, member, admin.id).await?;
    assert_eq!((first.imported, first.skipped), (3, 0));
    assert_eq!((second.imported, second.skipped), (0, 3));
    assert_eq!(
        query!("SELECT count(*) FROM bank_statement_lines WHERE firm_id = {firm.id} AND account_id = {account_id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        3
    );
    let stored = query!("SELECT memo_encrypted FROM bank_statement_lines WHERE firm_id = {firm.id} AND account_id = {account_id} ORDER BY id LIMIT 1")
        .scalar::<String>().await?.unwrap();
    assert!(!stored.contains("Honorário de exemplo"));
    let details = query!("SELECT metadata FROM activity_log WHERE firm_id = {firm.id} AND action = 'bank_reconciliation.imported' ORDER BY id DESC LIMIT 1")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(
        details,
        json!({"kind":"csv", "line_count":3, "imported":0, "skipped":3})
    );
    Ok(())
}

#[laravel::test]
async fn inactive_account_is_rejected_before_import_storage(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta inativa", 0).await?;
    let member = membership_id(firm.id, admin.id).await?;
    finance::deactivate_account(firm.id, account_id, admin.id).await?;
    assert!(
        reconciliation::import_statement(firm.id, account_id, parsed_csv(), member, admin.id)
            .await
            .is_err()
    );
    assert_eq!(
        query!("SELECT count(*) FROM bank_statement_imports WHERE firm_id = {firm.id}")
            .scalar::<i64>()
            .await?
            .unwrap(),
        0
    );
    Ok(())
}
