use crate::common::finance::category_id;
use crate::common::members::membership_id;
use app::models::{Firm, LegalCase};
use app::services::bank_reconciliation as reconciliation;
use app::services::finance;
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::query;
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{
    OLD_KEY, PATH, account, app_with_previous_key, entry, grant_permission, import, one_line_statement, parsed_csv,
    setup,
};

#[laravel::test]
async fn unauthorized_user_and_cross_firm_ids_are_hidden(app: Application) -> laravel::Result<()> {
    let (firm, admin, viewer) = setup().await?;
    let account_id = account(firm.id, "Conta protegida", 0).await?;
    let member = membership_id(firm.id, admin.id).await?;
    let local_import = import(firm.id, account_id, member, admin.id).await?;
    let local_line = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {local_import.import_id} ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    let other = Firm::factory().create().await?;
    let other_account = account(other.id, "Conta de outra firma", 0).await?;
    let other_member = query!("INSERT INTO firm_user (firm_id, user_id, profile_id, active) SELECT {other.id}, {admin.id}, id, true FROM profiles WHERE name = 'Administrator' RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let other_import =
        reconciliation::import_statement(other.id, other_account, parsed_csv(), other_member, admin.id).await?;
    let other_line = query!("SELECT id FROM bank_statement_lines WHERE firm_id = {other.id} AND import_id = {other_import.import_id} ORDER BY id LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    let other_entry = entry(
        other.id,
        other_account,
        category_id(other.id, "honorarios_contratuais").await?,
        123_456,
        "entrada",
        "2027-04-03",
        "Externo",
        other_member,
        admin.id,
    )
    .await?;
    let other_category = category_id(other.id, "honorarios_contratuais").await?;

    app.get(format!("{PATH}?account_id={other_account}&from=2027-04&until=2027-04"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    let other_account_text = other_account.to_string();
    app.post(format!("{PATH}/importacoes"))
        .acting_as(&admin)
        .header("accept", "application/json")
        .attach(
            "statement",
            Attachment::from_data(include_bytes!("../fixtures/ofx/statement.csv").to_vec(), "valid.csv"),
        )
        .form([("account_id", other_account_text.as_str())])
        .await
        .assert_status(404);
    app.get(format!("{PATH}/importacoes/{}", other_import.import_id))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.post(format!("{PATH}/linhas/{other_line}/conciliar"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/linhas/{local_line}/conciliar"))
        .acting_as(&admin)
        .json(json!({"entry_id":other_entry}))
        .await
        .assert_status(404);
    app.post(format!("{PATH}/linhas/{local_line}/lancamento"))
        .acting_as(&admin)
        .json(json!({"category_id":other_category}))
        .await
        .assert_status(404);
    app.get(PATH).acting_as(&viewer).await.assert_status(403);
    grant_permission(firm.id, viewer.id, "finance.view").await?;
    let view_page = app
        .get(format!("{PATH}?account_id={account_id}&from=2027-04&until=2027-04"))
        .acting_as(&viewer)
        .await;
    view_page
        .assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_inertia()
        .component("Erp/Finance/Reconciliation")
        .equals("pending_lines.0.memo", "Compra fictícia")
        .equals("can_manage", false);
    assert!(view_page.assert_inertia().page().encrypt_history);
    app.post(format!("{PATH}/linhas/{local_line}/ignorar"))
        .acting_as(&viewer)
        .json(json!({"reason":"Não permitido"}))
        .await
        .assert_status(403);
    Ok(())
}

#[laravel::test]
async fn restricted_case_descriptions_are_redacted_in_suggestions_and_matches(app: Application) -> laravel::Result<()> {
    let (firm, admin, viewer) = setup().await?;
    grant_permission(firm.id, viewer.id, "finance.view").await?;
    let account_id = account(firm.id, "Conta processo restrito", 0).await?;
    let member = membership_id(firm.id, admin.id).await?;
    let mut sealed = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Segredo de família reservado",
        case_number: "1000123-35.2024.8.26.0100",
        description: "Texto privado inexistente fora deste teste",
    })
    .await?;
    sealed.seal(admin.id).await?;
    let first_import = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("sealed-pending", 12_345),
        member,
        admin.id,
    )
    .await?;
    let second_import = reconciliation::import_statement(
        firm.id,
        account_id,
        one_line_statement("sealed-matched", 12_345),
        member,
        admin.id,
    )
    .await?;
    let pending_id = query!(
        "SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {first_import.import_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let matched_id = query!(
        "SELECT id FROM bank_statement_lines WHERE firm_id = {firm.id} AND import_id = {second_import.import_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let category_id = category_id(firm.id, "honorarios_contratuais").await?;
    let legal_case_id = sealed.id;
    let firm_id = firm.id;
    let audit_user_id = admin.id;
    let make_case_entry = |date: &'static str| async move {
        finance::create_entry(
            firm_id,
            finance::NewEntry {
                account_id,
                category_id,
                amount_cents: 12_345,
                direction: "entrada",
                occurred_on: date,
                competence_month: "2027-04-01",
                description: "Lançamento com processo sigiloso",
                contact_id: None,
                legal_case_id: Some(legal_case_id),
                created_by: member,
                audit_user_id,
            },
        )
        .await
    };
    let suggested = make_case_entry("2027-04-04").await?;
    let matched = make_case_entry("2027-04-04").await?;
    reconciliation::confirm_match(firm.id, matched_id, matched, member, admin.id).await?;
    let response = app
        .get(format!("{PATH}?account_id={account_id}&from=2027-04&until=2027-04"))
        .acting_as(&viewer)
        .await;
    response.assert_ok();
    response
        .assert_inertia()
        .component("Erp/Finance/Reconciliation")
        .equals("pending_lines.0.suggestions.0.description", "Processo restrito")
        .equals("pending_lines.0.suggestions.0.case_reference", "Processo restrito")
        .equals("reconciled_lines.0.matched_entry_description", "Processo restrito")
        .equals("reconciled_lines.0.matched_entry_case_reference", "Processo restrito");
    assert!(pending_id < matched_id);
    assert_ne!(suggested, matched);
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn encrypted_memos_rotate_to_the_current_key(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let account_id = account(firm.id, "Conta com histórico protegido", 0).await?;
    let member = membership_id(firm.id, admin.id).await?;
    let old = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Anotação secreta do extrato")?;
    let import_id = query!("INSERT INTO bank_statement_imports (firm_id, account_id, period_from, period_to, file_kind, line_count, created_by) VALUES ({firm.id}, {account_id}, '2027-04-03', '2027-04-03', 'csv', 1, {member}) RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let line_id = query!("INSERT INTO bank_statement_lines (firm_id, import_id, account_id, posted_on, amount_cents, bank_txn_id, memo_encrypted) VALUES ({firm.id}, {import_id}, {account_id}, '2027-04-03', 100, 'rotation-1', {old}) RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let raw = query!("SELECT memo_encrypted FROM bank_statement_lines WHERE id = {line_id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!raw.contains("Anotação secreta"));
    let (_, _, rotated) = finance::rotate_encrypted_fields().await?;
    assert_eq!(rotated, 1);
    let encrypted = query!("SELECT memo_encrypted FROM bank_statement_lines WHERE id = {line_id}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    assert_eq!(encrypted.as_str(), "Anotação secreta do extrato");
    assert!(!encrypted.uses_previous_key());
    let current_key = app.config().app.key.clone().unwrap();
    let database = laravel::db::manager();
    let current_only = app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("GEMINI_API_KEY", "")
        .with_env("GEMINI_PAID_SERVICES", "false")
        .with_services(move |services| {
            services.instance_as::<laravel::db::DatabaseManager>(database.into());
        })
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_KEY", current_key)
        .with_env("APP_PREVIOUS_KEYS", "")
        .create();
    current_only
        .scope(async || {
            assert!(laravel::config().app.previous_keys.is_empty());
            let after = query!("SELECT memo_encrypted FROM bank_statement_lines WHERE id = {line_id}")
                .scalar::<Encrypted<String>>()
                .await?
                .unwrap();
            assert_eq!(after.as_str(), "Anotação secreta do extrato");
            assert!(!after.uses_previous_key());
            Ok::<(), laravel::Error>(())
        })
        .await?;
    Ok(())
}
