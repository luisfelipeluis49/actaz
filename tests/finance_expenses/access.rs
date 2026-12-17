use crate::common::finance::category_id;
use app::config::filesystems::CASE_EXPENSE_RECEIPTS_DISK;
use app::models::{Contact, Firm, FirmUser, LegalCase};
use app::services::case_expenses;
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use laravel::{db, storage};
use serde_json::json;

use super::{OLD_KEY, account, add_receipt, expense, previous_key_app, setup};

#[laravel::test]
async fn case_visibility_permissions_and_receipt_download_headers_are_enforced(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, supervised, legal_case, _, client_id) = setup().await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id(firm.id, "custas_adiantadas").await?,
        "paga_pelo_cliente",
        false,
    )
    .await?;
    let receipt_id = add_receipt(firm.id, expense_id).await?;
    app.get(format!("/erp/juridico/cases/{}/despesas", legal_case.id))
        .acting_as(&supervised)
        .await
        .assert_ok();
    app.post("/erp/financeiro/despesas")
        .acting_as(&supervised)
        .json(json!({
            "legal_case_id": legal_case.id,
            "incurred_on": "2027-04-15",
            "amount_brl": "25,00",
            "category_id": category_id(firm.id, "custas_adiantadas").await?,
            "description": "Despesa da advogada supervisionada",
            "reimbursable": false,
            "funding_state": "paga_pelo_cliente"
        }))
        .await
        .assert_redirect();
    app.get(format!("/erp/financeiro/comprovantes/{receipt_id}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_header("x-content-type-options", "nosniff")
        .assert_header("cache-control", "private, no-store")
        .assert_header_contains("content-disposition", "attachment")
        .assert_header_contains("content-disposition", "filename*=UTF-8''nota%20fiscal.pdf")
        .assert_header("content-type", "application/pdf");
    app.post("/erp/financeiro/despesas/reembolsos")
        .acting_as(&supervised)
        .json(json!({}))
        .await
        .assert_status(403);
    let active_account_id = account(firm.id, &admin).await?;
    app.post("/erp/financeiro/despesas")
        .acting_as(&supervised)
        .json(json!({
            "legal_case_id": legal_case.id,
            "category_id": category_id(firm.id, "custas_adiantadas").await?,
            "payment_account_id": active_account_id
        }))
        .await
        .assert_status(403);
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
    let foreign_category_id = category_id(foreign.id, "custas_adiantadas").await?;
    let foreign_account_id = account(foreign.id, &admin).await?;
    let foreign_expense = expense(
        foreign.id,
        &admin,
        foreign_case.id,
        category_id(foreign.id, "custas_adiantadas").await?,
        "paga_pelo_cliente",
        false,
    )
    .await?;
    app.get(format!("/erp/financeiro/despesas?contact_id={}", foreign_client.id))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.get(format!("/erp/juridico/cases/{}/despesas", foreign_case.id))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.post("/erp/financeiro/despesas")
        .acting_as(&admin)
        .json(json!({"legal_case_id": legal_case.id, "category_id": foreign_category_id}))
        .await
        .assert_status(404);
    app.post("/erp/financeiro/despesas")
        .acting_as(&admin)
        .json(json!({"legal_case_id": legal_case.id, "category_id": category_id(firm.id, "custas_adiantadas").await?, "payment_account_id": foreign_account_id}))
        .await
        .assert_status(404);
    app.put(format!("/erp/financeiro/despesas/{foreign_expense}"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(404);
    let foreign_receipt = add_receipt(foreign.id, foreign_expense).await?;
    app.get(format!("/erp/financeiro/comprovantes/{foreign_receipt}"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.post(format!(
        "/erp/financeiro/despesas/{expense_id}/reembolso-parte-contraria"
    ))
    .acting_as(&admin)
    .json(json!({"account_id": foreign_account_id, "amount_brl": "10,00", "received_on": "2027-05-01"}))
    .await
    .assert_status(404);
    let mut sealed_case = LegalCase::find(legal_case.id).await?.unwrap();
    sealed_case.seal(admin.id).await?;
    app::models::CaseMember::add(firm.id, sealed_case.id, admin.id, Some(admin.id)).await?;
    let hidden = case_expenses::list(firm.id, supervised.id, None, Some(client_id), None, None, 1).await?;
    assert!(hidden.items.is_empty());
    assert_eq!(hidden.total, 0);
    app.get(format!("/erp/juridico/cases/{}/despesas", sealed_case.id))
        .acting_as(&supervised)
        .await
        .assert_status(404);
    app.get(format!("/erp/financeiro/comprovantes/{receipt_id}"))
        .acting_as(&supervised)
        .await
        .assert_status(404);
    app.post("/erp/financeiro/despesas")
        .acting_as(&supervised)
        .json(json!({"legal_case_id":sealed_case.id}))
        .await
        .assert_status(404);
    app.get(format!("/erp/financeiro/comprovantes/{receipt_id}"))
        .acting_as(&admin)
        .await
        .assert_ok();
    assert_eq!(query!("SELECT count(*) FROM sealed_case_views WHERE firm_id={firm.id} AND legal_case_id={sealed_case.id} AND user_id={admin.id} AND surface='case_expense_receipt'")
        .scalar::<i64>().await?, Some(1));
    Ok(())
}

#[laravel::test(app=previous_key_app)]
async fn description_supplier_and_receipt_name_rotate_from_previous_key(app: Application) -> laravel::Result<()> {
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
    let receipt_id = add_receipt(firm.id, expense_id).await?;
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
            .bind(firm.id)
            .bind(expense_id)
            .update()
            .await?;
        tx.query("UPDATE case_expense_receipts SET original_name_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(old_name)
            .bind(firm.id)
            .bind(receipt_id)
            .update()
            .await?;
        Ok(())
    })
    .await?;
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

#[laravel::test(app=previous_key_app)]
async fn receipt_data_key_rotation_keeps_ciphertext_and_download_uses_current_key(
    app: Application,
) -> laravel::Result<()> {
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
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.case_expense_key_rotation='on'")
            .statement()
            .await?;
        tx.query("UPDATE case_expense_receipts SET data_key_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(previous_wrapper)
            .bind(firm.id)
            .bind(receipt_id)
            .update()
            .await?;
        Ok(())
    })
    .await?;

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
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id(firm.id, "custas_adiantadas").await?,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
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
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id(firm.id, "custas_adiantadas").await?,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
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
