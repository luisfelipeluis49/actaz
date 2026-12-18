use crate::common::finance::category;
use app::config::filesystems::CASE_EXPENSE_RECEIPTS_DISK;
use app::models::{Contact, Firm, FirmUser, LegalCase, User};
use app::services::case_expenses;
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use laravel::{db, storage};
use serde_json::json;

use super::{OLD_KEY, account, add_receipt, custas_expense, expense, previous_key_app, setup};

#[laravel::test]
async fn case_visibility_permissions_and_receipt_download_headers_are_enforced(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, supervised, legal_case, _, client_id) = setup().await?;
    let category = category(firm.id, "custas_adiantadas").await?;
    let expense_id = expense(firm.id, &admin, legal_case.id, category, "paga_pelo_cliente", false).await?;
    let receipt_id = add_receipt(firm.id, expense_id).await?;
    let scene = Scene {
        firm_id: firm.id,
        admin: &admin,
        supervised: &supervised,
        case_id: legal_case.id,
        category,
        expense_id,
        receipt_id,
    };
    assert_supervised_permissions(&app, &scene).await?;
    assert_foreign_firm_records_are_not_found(&app, &scene).await?;
    assert_sealed_case_expenses_are_hidden(&app, &scene, client_id).await?;
    Ok(())
}

/// Ids and users shared by the expense access checks.
struct Scene<'a> {
    firm_id: i64,
    admin: &'a User,
    supervised: &'a User,
    case_id: i64,
    category: i64,
    expense_id: i64,
    receipt_id: i64,
}

async fn assert_supervised_permissions(app: &Application, scene: &Scene<'_>) -> laravel::Result<()> {
    let receipt_id = scene.receipt_id;
    app.get(format!("/erp/juridico/cases/{}/despesas", scene.case_id))
        .acting_as(scene.supervised)
        .await
        .assert_ok();
    app.post("/erp/financeiro/despesas")
        .acting_as(scene.supervised)
        .json(json!({
            "legal_case_id": scene.case_id,
            "incurred_on": "2027-04-15",
            "amount_brl": "25,00",
            "category_id": scene.category,
            "description": "Despesa da advogada supervisionada",
            "reimbursable": false,
            "funding_state": "paga_pelo_cliente"
        }))
        .await
        .assert_redirect();
    assert_receipt_download_headers(app, scene.admin, receipt_id).await;
    app.post("/erp/financeiro/despesas/reembolsos")
        .acting_as(scene.supervised)
        .json(json!({}))
        .await
        .assert_status(403);
    let active_account_id = account(scene.firm_id, scene.admin).await?;
    app.post("/erp/financeiro/despesas")
        .acting_as(scene.supervised)
        .json(json!({
            "legal_case_id": scene.case_id,
            "category_id": scene.category,
            "payment_account_id": active_account_id
        }))
        .await
        .assert_status(403);
    Ok(())
}

async fn assert_receipt_download_headers(app: &Application, admin: &User, receipt_id: i64) {
    app.get(format!("/erp/financeiro/comprovantes/{receipt_id}"))
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_header("x-content-type-options", "nosniff")
        .assert_header("cache-control", "private, no-store")
        .assert_header_contains("content-disposition", "attachment")
        .assert_header_contains("content-disposition", "filename*=UTF-8''nota%20fiscal.pdf")
        .assert_header("content-type", "application/pdf");
}

/// A second firm where the administrator also has a membership, with one case, expense and receipt.
struct ForeignExpenseFirm {
    client_id: i64,
    case_id: i64,
    category_id: i64,
    account_id: i64,
    expense_id: i64,
    receipt_id: i64,
}

async fn seed_foreign_expense_firm(admin: &User) -> laravel::Result<ForeignExpenseFirm> {
    let foreign = create!(Firm::factory() { name: "Outro Escritório", slug: "outro-escritorio" }).await?;
    let profile_id = query!("SELECT id FROM profiles WHERE name='Administrator'")
        .scalar::<i64>()
        .await?
        .unwrap();
    create!(FirmUser {
        firm_id: foreign.id,
        user_id: admin.id,
        profile_id,
        active: true
    })
    .await?;
    let foreign_case = create!(LegalCase::factory() { firm_id: foreign.id, title: "Caso de outra empresa" }).await?;
    let foreign_client = create!(Contact::factory() { firm_id: foreign.id, contact_type: "client", name: "Cliente de outro escritório" }).await?;
    let foreign_category_id = category(foreign.id, "custas_adiantadas").await?;
    let foreign_account_id = account(foreign.id, admin).await?;
    let foreign_expense = expense(
        foreign.id,
        admin,
        foreign_case.id,
        foreign_category_id,
        "paga_pelo_cliente",
        false,
    )
    .await?;
    let receipt_id = add_receipt(foreign.id, foreign_expense).await?;
    Ok(ForeignExpenseFirm {
        client_id: foreign_client.id,
        case_id: foreign_case.id,
        category_id: foreign_category_id,
        account_id: foreign_account_id,
        expense_id: foreign_expense,
        receipt_id,
    })
}

async fn assert_foreign_firm_records_are_not_found(app: &Application, scene: &Scene<'_>) -> laravel::Result<()> {
    let expense_id = scene.expense_id;
    let foreign = seed_foreign_expense_firm(scene.admin).await?;
    app.get(format!("/erp/financeiro/despesas?contact_id={}", foreign.client_id))
        .acting_as(scene.admin)
        .await
        .assert_status(404);
    app.get(format!("/erp/juridico/cases/{}/despesas", foreign.case_id))
        .acting_as(scene.admin)
        .await
        .assert_status(404);
    app.post("/erp/financeiro/despesas")
        .acting_as(scene.admin)
        .json(json!({"legal_case_id": scene.case_id, "category_id": foreign.category_id}))
        .await
        .assert_status(404);
    app.post("/erp/financeiro/despesas")
        .acting_as(scene.admin)
        .json(json!({"legal_case_id": scene.case_id, "category_id": scene.category, "payment_account_id": foreign.account_id}))
        .await
        .assert_status(404);
    app.put(format!("/erp/financeiro/despesas/{}", foreign.expense_id))
        .acting_as(scene.admin)
        .json(json!({}))
        .await
        .assert_status(404);
    app.get(format!("/erp/financeiro/comprovantes/{}", foreign.receipt_id))
        .acting_as(scene.admin)
        .await
        .assert_status(404);
    app.post(format!(
        "/erp/financeiro/despesas/{expense_id}/reembolso-parte-contraria"
    ))
    .acting_as(scene.admin)
    .json(json!({"account_id": foreign.account_id, "amount_brl": "10,00", "received_on": "2027-05-01"}))
    .await
    .assert_status(404);
    Ok(())
}

async fn assert_sealed_case_expenses_are_hidden(
    app: &Application,
    scene: &Scene<'_>,
    client_id: i64,
) -> laravel::Result<()> {
    let (firm_id, receipt_id, admin_id) = (scene.firm_id, scene.receipt_id, scene.admin.id);
    let mut sealed_case = LegalCase::find(scene.case_id).await?.unwrap();
    sealed_case.seal(scene.admin.id).await?;
    app::models::CaseMember::add(scene.firm_id, sealed_case.id, scene.admin.id, Some(scene.admin.id)).await?;
    let hidden = case_expenses::list(scene.firm_id, scene.supervised.id, None, Some(client_id), None, None, 1).await?;
    assert!(hidden.items.is_empty());
    assert_eq!(hidden.total, 0);
    app.get(format!("/erp/juridico/cases/{}/despesas", sealed_case.id))
        .acting_as(scene.supervised)
        .await
        .assert_status(404);
    app.get(format!("/erp/financeiro/comprovantes/{receipt_id}"))
        .acting_as(scene.supervised)
        .await
        .assert_status(404);
    app.post("/erp/financeiro/despesas")
        .acting_as(scene.supervised)
        .json(json!({"legal_case_id":sealed_case.id}))
        .await
        .assert_status(404);
    app.get(format!("/erp/financeiro/comprovantes/{receipt_id}"))
        .acting_as(scene.admin)
        .await
        .assert_ok();
    assert_eq!(query!("SELECT count(*) FROM sealed_case_views WHERE firm_id={firm_id} AND legal_case_id={sealed_case.id} AND user_id={admin_id} AND surface='case_expense_receipt'")
        .scalar::<i64>().await?, Some(1));
    Ok(())
}

async fn age_expense_text_to_previous_key(firm_id: i64, expense_id: i64, receipt_id: i64) -> laravel::Result<()> {
    let old_description = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Descrição confidencial")?;
    let old_supplier = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Fornecedor confidencial")?;
    let old_name = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("Arquivo antigo.pdf")?;
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.case_expense_key_rotation='on'")
            .statement()
            .await?;
        tx.query("UPDATE case_expenses SET description_encrypted=$1,supplier_encrypted=$2 WHERE firm_id=$3 AND id=$4")
            .bind(old_description)
            .bind(old_supplier)
            .bind(firm_id)
            .bind(expense_id)
            .update()
            .await?;
        tx.query("UPDATE case_expense_receipts SET original_name_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_name)
            .bind(firm_id)
            .bind(receipt_id)
            .update()
            .await?;
        Ok(())
    })
    .await
}

#[laravel::test(app=previous_key_app)]
async fn description_supplier_and_receipt_name_rotate_from_previous_key(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, _, _) = setup().await?;
    let expense_id = custas_expense(firm.id, &admin, legal_case.id, "paga_pelo_cliente", false).await?;
    let receipt_id = add_receipt(firm.id, expense_id).await?;
    age_expense_text_to_previous_key(firm.id, expense_id, receipt_id).await?;
    app.command("sealed:rotate-keys").await.assert_successful();
    let expense_text = query!(
        "SELECT description_encrypted,supplier_encrypted FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}"
    )
    .select_one_as::<(Encrypted<String>, Encrypted<String>)>()
    .await?
    .unwrap();
    let receipt_text =
        query!("SELECT original_name_encrypted FROM case_expense_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert!(!expense_text.0.uses_previous_key());
    assert!(!expense_text.1.uses_previous_key());
    assert_eq!(expense_text.0.as_str(), "Descrição confidencial");
    assert_eq!(expense_text.1.as_str(), "Fornecedor confidencial");
    assert!(!receipt_text.uses_previous_key());
    assert_eq!(receipt_text.as_str(), "Arquivo antigo.pdf");
    Ok(())
}

async fn wrap_receipt_key_with_previous(
    firm_id: i64,
    receipt_id: i64,
    previous_wrapper: String,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.case_expense_key_rotation='on'")
            .statement()
            .await?;
        tx.query("UPDATE case_expense_receipts SET data_key_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(previous_wrapper)
            .bind(firm_id)
            .bind(receipt_id)
            .update()
            .await?;
        Ok(())
    })
    .await
}

#[laravel::test(app=previous_key_app)]
async fn receipt_data_key_rotation_keeps_ciphertext_and_download_uses_current_key(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, _, _) = setup().await?;
    let expense_id = custas_expense(firm.id, &admin, legal_case.id, "paga_pelo_cliente", false).await?;
    let receipt_id = add_receipt(firm.id, expense_id).await?;
    let stored_row = query!(
        "SELECT storage_key,data_key_encrypted FROM case_expense_receipts WHERE firm_id={firm.id} AND id={receipt_id}"
    )
    .select_one_as::<(String, Encrypted<String>)>()
    .await?
    .unwrap();
    let data_key = stored_row.1.as_str().to_owned();
    let file_before = storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?.get(&stored_row.0).await?;
    let previous_wrapper = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string(&data_key)?;
    wrap_receipt_key_with_previous(firm.id, receipt_id, previous_wrapper).await?;

    app.command("sealed:rotate-keys").await.assert_successful();

    let wrapped =
        query!("SELECT data_key_encrypted FROM case_expense_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .scalar::<String>()
            .await?
            .unwrap();
    let current_key = app.config().app.key.as_deref().unwrap();
    let current_only = Encrypter::new(current_key, Cipher::Aes256Cbc)?.decrypt_string(&wrapped)?;
    assert_eq!(current_only, data_key);
    let file_after = storage::disk(CASE_EXPENSE_RECEIPTS_DISK)?.get(&stored_row.0).await?;
    assert_eq!(file_after, file_before);
    let encrypted_text = std::str::from_utf8(&file_after).unwrap();
    let encoded_pdf: String = Encrypter::new(current_only.as_bytes(), Cipher::Aes256Gcm)?.decrypt(encrypted_text)?;
    assert_eq!(hex::decode(encoded_pdf).unwrap(), b"%PDF-1.7\nfixture\n%%EOF");
    let (downloaded, _, _) = case_expenses::download_receipt(firm.id, receipt_id).await?;
    assert_eq!(downloaded, b"%PDF-1.7\nfixture\n%%EOF");
    Ok(())
}

#[laravel::test]
async fn contact_merge_keeps_expense_and_reimbursement_title_links_consistent(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, source_client_id) = setup().await?;
    let target = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "client",
        name: "Cliente de destino",
    })
    .await?;
    let expense_id = custas_expense(firm.id, &admin, legal_case.id, "adiantada_escritorio_pendente", true).await?;
    add_receipt(firm.id, expense_id).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;

    app::services::contact_merge::merge(&admin, firm.id, source_client_id, target.id).await?;

    assert_eq!(
        query!("SELECT contact_id FROM legal_cases WHERE firm_id={firm.id} AND id={legal_case.id}")
            .scalar::<i64>()
            .await?,
        Some(target.id)
    );
    assert_eq!(
        query!("SELECT contact_id FROM finance_title_links WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?,
        Some(target.id)
    );
    assert!(query!("SELECT EXISTS(SELECT 1 FROM case_expense_title_links WHERE firm_id={firm.id} AND expense_id={expense_id} AND title_id={title_id} AND active)")
        .scalar::<bool>().await?.unwrap_or(false));
    assert_eq!(case_expenses::one(firm.id, expense_id).await?.status, "em_reembolso");
    Ok(())
}

#[laravel::test]
async fn client_erasure_defers_while_reimbursement_title_is_open(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, client_id) = setup().await?;
    query!(
        "UPDATE legal_cases SET status='closed',closed_on='2020-01-01' WHERE firm_id={firm.id} AND id={legal_case.id}"
    )
    .update()
    .await?;
    let expense_id = custas_expense(firm.id, &admin, legal_case.id, "adiantada_escritorio_pendente", true).await?;
    add_receipt(firm.id, expense_id).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;

    assert_eq!(
        app::services::crm_retention::sweep_firm(firm.id, date(2025, 1, 2)).await?,
        0
    );

    assert!(
        !query!("SELECT anonymized_at IS NOT NULL FROM contacts WHERE firm_id={firm.id} AND id={client_id}")
            .scalar::<bool>()
            .await?
            .unwrap_or(false)
    );
    assert!(query!("SELECT EXISTS(SELECT 1 FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id} AND status='em_reembolso')")
        .scalar::<bool>().await?.unwrap_or(false));
    assert!(
        query!("SELECT EXISTS(SELECT 1 FROM finance_titles WHERE firm_id={firm.id} AND id={title_id})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false)
    );
    assert!(query!("SELECT EXISTS(SELECT 1 FROM finance_title_links WHERE firm_id={firm.id} AND title_id={title_id} AND contact_id={client_id})")
        .scalar::<bool>().await?.unwrap_or(false));
    Ok(())
}
