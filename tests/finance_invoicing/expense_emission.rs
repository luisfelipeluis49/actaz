use super::*;
use crate::common::finance::{category, invoice_draft_with_expenses};
use crate::common::members::member;

#[laravel::test]
async fn expense_title_creation_racing_invoice_reservation_has_one_winner(_: Application) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup().await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 8_000).await?;
    add_expense_receipt(firm.id, expense_id).await?;
    let expense_ids = [expense_id];
    let member_id = member(firm.id, admin.id).await?;
    let draft = invoice_draft_with_expenses(firm.id, admin.id, client.id, &expense_ids);
    let reimbursement = case_expenses::request_reimbursement(firm.id, &expense_ids, "2027-02-28", member_id, admin.id);
    let (draft, reimbursement) = tokio::join!(draft, reimbursement);
    assert_ne!(
        draft.is_ok(),
        reimbursement.is_ok(),
        "exactly one reservation path may commit"
    );
    assert_race_loser_left_no_reservation(firm.id, admin.id, expense_id, draft).await?;
    Ok(())
}

async fn assert_race_loser_left_no_reservation(
    firm_id: i64,
    admin_id: i64,
    expense_id: i64,
    draft: laravel::Result<i64>,
) -> laravel::Result<()> {
    if let Ok(draft) = draft {
        assert_eq!(
            query!("SELECT invoice_id FROM case_expenses WHERE firm_id={firm_id} AND id={expense_id}")
                .scalar::<i64>()
                .await?,
            Some(draft),
        );
        invoicing::delete_draft(firm_id, draft, admin_id).await?;
    } else {
        assert!(
            query!("SELECT active FROM case_expense_title_links WHERE firm_id={firm_id} AND expense_id={expense_id}")
                .scalar::<bool>()
                .await?
                .unwrap_or(false)
        );
    }
    Ok(())
}

#[laravel::test]
async fn emission_rejects_an_expense_without_a_receipt(_: Application) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup().await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 8_000).await?;
    let receipt_id = add_expense_receipt(firm.id, expense_id).await?;
    let draft = invoice_draft_with_expenses(firm.id, admin.id, client.id, &[expense_id]).await?;
    let receipt = query!(
        "SELECT id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted
        FROM case_expense_receipts WHERE firm_id={firm.id} AND id={receipt_id}"
    )
    .select_one_as::<(i64, String, String, i64, String, String, String)>()
    .await?
    .unwrap();
    let fee_category = category(firm.id, "honorarios_contratuais").await?;
    let error = db::transaction(async |tx| {
        tx.query("ALTER TABLE case_expense_receipts DISABLE TRIGGER case_expense_receipts_guard").statement().await?;
        tx.query("DELETE FROM case_expense_receipts WHERE firm_id=$1 AND id=$2")
            .bind(firm.id).bind(receipt_id).delete().await?;
        let result = invoicing::emit_in_transaction(
            tx, firm.id, draft, Some(fee_category), Some("2027-02-28"), Some("2027-02-01"), admin.id,
        ).await;
        tx.query("INSERT INTO case_expense_receipts(id,firm_id,expense_id,storage_key,sha256,size_bytes,mime_type,original_name_encrypted,data_key_encrypted)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)")
            .bind(receipt.0).bind(firm.id).bind(expense_id).bind(receipt.1).bind(receipt.2).bind(receipt.3)
            .bind(receipt.4).bind(receipt.5).bind(receipt.6).insert().await?;
        tx.query("ALTER TABLE case_expense_receipts ENABLE TRIGGER case_expense_receipts_guard").statement().await?;
        match result {
            Ok(_) => Ok("emission unexpectedly accepted the missing receipt".to_owned()),
            Err(error) => Ok(format!("{error:?}")),
        }
    }).await?;
    assert!(error.contains("Cada despesa reembolsável precisa de ao menos um comprovante."));
    Ok(())
}

#[laravel::test]
async fn mixed_invoice_keeps_fee_and_expense_subtotals_separate_and_masks_sealed_expense(
    app: Application,
) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup().await?;
    make_client_a_lucro_presumido_company(firm.id, client.id).await?;
    let mut sealed_case = LegalCase::find_or_fail(case.id).await?;
    sealed_case.seal(admin.id).await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 25_000).await?;
    add_expense_receipt(firm.id, expense_id).await?;
    assert_queue_masks_sealed_case(&app, &admin).await;
    let entry = approved_entry(firm.id, admin.id, case.id, 1_000_000).await?;
    let draft = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[entry],
        &[expense_id],
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    assert_expense_item_added(firm.id, draft).await?;
    let fee_category = category(firm.id, "honorarios_contratuais").await?;
    let reimbursement_category = category(firm.id, "reembolso_despesas").await?;
    app.post(format!("/erp/financeiro/faturamento/{draft}/emissao"))
        .acting_as(&admin)
        .json(json!({"category_id":reimbursement_category,"issued_on":"2027-02-01","due_on":"2027-02-28"}))
        .await
        .assert_status(422);
    invoicing::emit(firm.id, draft, fee_category, "2027-02-28", "2027-02-01", admin.id).await?;
    assert_mixed_invoice_titles(firm.id, draft).await?;
    assert_client_view_masks_sealed_expense(&app, &admin, draft).await;
    Ok(())
}

async fn make_client_a_lucro_presumido_company(firm_id: i64, client_id: i64) -> laravel::Result<()> {
    query!("UPDATE contacts SET is_company=true WHERE firm_id={firm_id} AND id={client_id}")
        .update()
        .await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm_id}")
        .update()
        .await?;
    Ok(())
}

async fn assert_queue_masks_sealed_case(app: &Application, admin: &User) {
    let queue_page = app
        .get("/erp/financeiro/faturamento")
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(
        queue_page.prop("expense_queue.0.case_label").unwrap(),
        "Processo restrito"
    );
    assert!(queue_page.prop("expense_queue.0.legal_case_id").is_none());
}

async fn assert_expense_item_added(firm_id: i64, draft: i64) -> laravel::Result<()> {
    let expense_item = query!(
        "SELECT id,description FROM invoice_items WHERE firm_id={firm_id} AND invoice_id={draft} AND kind='despesa'"
    )
    .select_one_as::<(i64, Encrypted<String>)>()
    .await?
    .unwrap();
    assert_eq!(expense_item.1.as_str(), "Reembolso de despesas");
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND subject_id={draft} AND action='finance.invoice.item_added'")
        .scalar::<serde_json::Value>().await?.unwrap(),json!({"kind":"despesa","item_id":expense_item.0}));
    Ok(())
}

async fn assert_mixed_invoice_titles(firm_id: i64, draft: i64) -> laravel::Result<()> {
    assert_eq!(query!("SELECT gross_cents,expense_cents,irrf_cents,csrf_cents,net_cents FROM invoices WHERE firm_id={firm_id} AND id={draft}")
        .select_one_as::<(i64,i64,i64,i64,i64)>().await?.unwrap(),(1_000_000,25_000,15_000,46_500,963_500));
    let titles=query!("SELECT i.receivable_title_id,i.expense_receivable_title_id FROM invoices i WHERE i.firm_id={firm_id} AND i.id={draft}")
        .select_one_as::<(Option<i64>,Option<i64>)>().await?.unwrap();
    let (fee_title, expense_title) = (titles.0.unwrap(), titles.1.unwrap());
    assert_eq!(
        query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm_id} AND id={fee_title}")
            .scalar::<i64>()
            .await?,
        Some(938_500)
    );
    assert_eq!(
        query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm_id} AND id={expense_title}")
            .scalar::<i64>()
            .await?,
        Some(25_000)
    );
    assert_eq!(query!("SELECT fc.code FROM finance_titles ft JOIN finance_categories fc ON fc.firm_id=ft.firm_id AND fc.id=ft.category_id WHERE ft.firm_id={firm_id} AND ft.id={fee_title}")
        .scalar::<String>().await?.as_deref(),Some("honorarios_contratuais"));
    assert_eq!(query!("SELECT fc.code FROM finance_titles ft JOIN finance_categories fc ON fc.firm_id=ft.firm_id AND fc.id=ft.category_id WHERE ft.firm_id={firm_id} AND ft.id={expense_title}")
        .scalar::<String>().await?.as_deref(),Some("reembolso_despesas"));
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND subject_id={draft} AND action='finance.invoice.issued'")
        .scalar::<serde_json::Value>().await?.unwrap(),json!({"kind":"invoice","fee_title_id":fee_title,"expense_title_id":expense_title}));
    let service_description = query!("SELECT service_description FROM invoices WHERE firm_id={firm_id} AND id={draft}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    assert_eq!(
        service_description.as_str(),
        "Honorários advocatícios — Fatura nº 2027/000001 — Ref. 02/2027"
    );
    Ok(())
}

async fn assert_client_view_masks_sealed_expense(app: &Application, admin: &User, draft: i64) {
    let client_view = app
        .get(format!("/erp/financeiro/faturamento/{draft}/cliente"))
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia();
    let expense_line = client_view
        .prop("items")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "despesa")
        .unwrap();
    assert_eq!(expense_line["case_label"], "Processo restrito");
    assert!(expense_line["amount_cents"].is_null());
    assert!(expense_line.get("legal_case_id").is_none());
}

#[laravel::test]
async fn emission_returns_not_found_for_a_hidden_expense_case(app: Application) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup().await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 8_000).await?;
    add_expense_receipt(firm.id, expense_id).await?;
    let draft = invoice_draft_with_expenses(firm.id, admin.id, client.id, &[expense_id]).await?;
    let mut sealed_case = LegalCase::find_or_fail(case.id).await?;
    sealed_case.seal(admin.id).await?;
    let collaborator = finance_collaborator(firm.id).await?;
    let fee_category = category(firm.id, "honorarios_contratuais").await?;
    app.post(format!("/erp/financeiro/faturamento/{draft}/emissao"))
        .acting_as(&collaborator)
        .json(json!({"category_id":fee_category,"issued_on":"2027-02-01","due_on":"2027-02-28"}))
        .await
        .assert_status(404);
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("rascunho"),
    );
    Ok(())
}

#[laravel::test]
async fn invoice_expense_routes_hide_foreign_and_inaccessible_ids_and_authorize_first(
    app: Application,
) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup().await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 12_000).await?;
    let collaborator = finance_collaborator(firm.id).await?;
    let mut sealed_case = LegalCase::find_or_fail(case.id).await?;
    sealed_case.seal(admin.id).await?;
    app.post("/erp/financeiro/faturamento")
        .acting_as(&collaborator)
        .json(json!({"client_id":client.id,"time_entry_ids":[],"expense_ids":[expense_id],"competence_month":"bad"}))
        .await
        .assert_status(404);

    let foreign_expense = seed_foreign_expense(&admin).await?;
    app.post("/erp/financeiro/faturamento")
        .acting_as(&admin)
        .json(
            json!({"client_id":client.id,"time_entry_ids":[],"expense_ids":[foreign_expense],"competence_month":"bad"}),
        )
        .await
        .assert_status(404);

    let entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-02-01", false, None, None, admin.id).await?;
    app.post(format!("/erp/financeiro/faturamento/{draft}/itens/despesas"))
        .acting_as(
            &User::query()
                .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
                .first_or_fail()
                .await?,
        )
        .json(json!({"expense_id":"invalid"}))
        .await
        .assert_status(403);
    Ok(())
}

async fn seed_foreign_expense(admin: &User) -> laravel::Result<i64> {
    let other_firm = Firm::factory().create().await?;
    let other_client =
        create!(Contact::factory(){firm_id:other_firm.id,contact_type:"client",status:"active",name:"Cliente externo"})
            .await?;
    let other_case=create!(LegalCase::factory(){firm_id:other_firm.id,contact_id:Some(other_client.id),responsible_user_id:Some(admin.id)}).await?;
    query!("INSERT INTO firm_user(firm_id,user_id,profile_id,active) SELECT {other_firm.id},{admin.id},id,true FROM profiles WHERE name='Administrator'").insert().await?;
    reimbursable_expense(other_firm.id, admin.id, other_case.id, 9_000).await
}

async fn finance_collaborator(firm_id: i64) -> laravel::Result<User> {
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    grant_finance_permission(firm_id, collaborator.id, "finance.view").await?;
    grant_finance_permission(firm_id, collaborator.id, "finance.manage").await?;
    Ok(collaborator)
}
