use super::{
    account, approved_time_entry, entry, foreign_firm, grant_permission, issue_invoice, setup, setup_on, stored_receipt,
};
use crate::common::finance::{category, member_id};
use app::config::filesystems::CASE_EXPENSE_RECEIPTS_DISK;
use app::models::{Contact, Firm, LegalCase, User};
use app::services::{case_expenses, finance_books, invoicing};
use laravel::db::query;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn shared_retention_date_uses_last_activity_and_the_later_mandate_date(_: Application) -> laravel::Result<()> {
    let (firm, _, _) = setup().await?;
    let client =
        create!(Contact::factory() { firm_id: firm.id, contact_type: "client", name: "Cliente retenção" }).await?;
    let first = query!("SELECT finance_document_retention_until({firm.id},{client.id},DATE '2027-04-15')::text")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(first, "2033-01-01");
    query!("UPDATE contacts SET contract_mandate_ended_on='2031-01-01' WHERE firm_id={firm.id} AND id={client.id}")
        .update()
        .await?;
    let mandate = query!("SELECT finance_document_retention_until({firm.id},{client.id},DATE '2027-04-15')::text")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(mandate, "2036-01-01");
    Ok(())
}

#[laravel::test]
async fn receipt_retention_cutoff_is_first_day_after_year_plus_five_in_sao_paulo(
    _: Application,
) -> laravel::Result<()> {
    let cutoff = query!("SELECT
        ((TIMESTAMPTZ '2033-01-01 02:59:59+00' AT TIME ZONE 'America/Sao_Paulo')::date >
          (make_date(EXTRACT(YEAR FROM (TIMESTAMPTZ '2027-04-15 12:00:00+00' AT TIME ZONE 'America/Sao_Paulo'))::int+6,1,1)-1)),
        ((TIMESTAMPTZ '2033-01-01 03:00:00+00' AT TIME ZONE 'America/Sao_Paulo')::date >
          (make_date(EXTRACT(YEAR FROM (TIMESTAMPTZ '2027-04-15 12:00:00+00' AT TIME ZONE 'America/Sao_Paulo'))::int+6,1,1)-1))")
        .select_one_as::<(bool, bool)>().await?.unwrap();
    assert_eq!(cutoff, (false, true));
    Ok(())
}

#[laravel::test]
async fn tax_proceeding_and_financial_retention_block_recent_receipt_deletion(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (legal_case_id, invoice_draft) = draft_with_time_entry(&firm, &admin).await?;
    let (expense, fresh, old, expired) = seed_expense_receipts(&firm, &admin, legal_case_id).await?;
    assert_held_by_tax_proceeding(&app, &firm, &admin, invoice_draft, fresh, expired).await?;
    assert_released_after_proceeding_closed(&firm, &admin, (expense, invoice_draft), (fresh, old, expired)).await
}

async fn draft_with_time_entry(firm: &Firm, admin: &User) -> laravel::Result<(i64, i64)> {
    let client =
        create!(Contact::factory() { firm_id:firm.id,contact_type:"client",status:"active",name:"Cliente despesa" })
            .await?;
    let legal_case =
        create!(LegalCase::factory() { firm_id:firm.id,contact_id:Some(client.id),title:"Despesa" }).await?;
    let time_entry = approved_time_entry(firm.id, admin, legal_case.id, 10_000).await?;
    let invoice_draft = invoicing::create_draft(
        firm.id,
        client.id,
        &[time_entry],
        "2027-04-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    Ok((legal_case.id, invoice_draft))
}

async fn seed_expense_receipts(firm: &Firm, admin: &User, case_id: i64) -> laravel::Result<(i64, i64, i64, i64)> {
    let expense = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: case_id,
            incurred_on: "2027-04-01",
            amount_cents: 1000,
            category_id: category(firm.id, "custas_adiantadas").await?,
            description: "Custas",
            supplier: None,
            reimbursable: false,
            funding_state: "paga_pelo_cliente",
            paid_on: None,
            payment_account_id: None,
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let fresh = stored_receipt(firm.id, expense, 0).await?;
    let old = stored_receipt(firm.id, expense, 25).await?;
    let expired = stored_receipt(firm.id, expense, 100_000).await?;
    Ok((expense, fresh, old, expired))
}

async fn assert_held_by_tax_proceeding(
    app: &Application,
    firm: &Firm,
    admin: &User,
    invoice_draft: i64,
    fresh: i64,
    expired: i64,
) -> laravel::Result<()> {
    finance_books::set_tax_proceeding(firm.id, true, Some("Fiscalização em curso"), admin.id).await?;
    assert!(case_expenses::delete_receipt(firm.id, fresh, admin.id).await.is_err());
    assert!(case_expenses::delete_receipt(firm.id, expired, admin.id).await.is_err());
    assert!(invoicing::delete_draft(firm.id, invoice_draft, admin.id).await.is_err());
    let draft_item = query!(
        "SELECT id FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={invoice_draft} ORDER BY id LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    app.delete(format!(
        "/erp/financeiro/faturamento/{invoice_draft}/itens/{draft_item}"
    ))
    .acting_as(admin)
    .await
    .assert_status(500);
    let open_audit = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.retention.tax_proceeding_updated' ORDER BY id DESC LIMIT 1")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(
        open_audit,
        json!({"kind":"tax_proceeding","open":true,"note_recorded":true})
    );
    let stored_note = query!("SELECT finance_tax_proceeding_note_encrypted FROM firms WHERE id={firm.id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!stored_note.contains("Fiscalização em curso"));
    Ok(())
}

async fn assert_released_after_proceeding_closed(
    firm: &Firm,
    admin: &User,
    (expense, invoice_draft): (i64, i64),
    (fresh, old, expired): (i64, i64, i64),
) -> laravel::Result<()> {
    finance_books::rotate_encrypted_fields().await?;
    finance_books::set_tax_proceeding(firm.id, false, None, admin.id).await?;
    assert!(case_expenses::delete_receipt(firm.id, old, admin.id).await.is_err());
    invoicing::delete_draft(firm.id, invoice_draft, admin.id).await?;
    assert!(case_expenses::delete_receipt(firm.id, fresh, admin.id).await.is_err());
    case_expenses::delete_receipt(firm.id, expired, admin.id).await?;
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_receipts WHERE firm_id={firm.id} AND expense_id={expense}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    let receipt_audit = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.expense.receipt_deleted' AND subject_id={expired}")
        .scalar::<serde_json::Value>()
        .await?
        .unwrap();
    assert_eq!(receipt_audit, json!({"kind":"receipt","expense_id":expense}));
    let proceeding = finance_books::tax_proceeding(firm.id).await?;
    assert!(!proceeding.open && proceeding.note.is_none() && !proceeding.note_unreadable);
    let audit=query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.retention.tax_proceeding_updated' ORDER BY id DESC LIMIT 1")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(
        audit,
        json!({"kind":"tax_proceeding","open":false,"note_recorded":false})
    );
    Ok(())
}

#[laravel::test]
async fn concurrent_tax_hold_is_seen_before_receipt_deletion(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let receipt = seed_held_receipt(&firm, &admin).await?;
    let firm_id = firm.id;
    let user_id = admin.id;
    let hold = async move {
        laravel::db::transaction(async |tx| {
            tx.query("UPDATE firms SET finance_tax_proceeding_open=true,finance_tax_proceeding_note_encrypted='encrypted-test-note' WHERE id=$1")
                .bind(firm_id).update().await?;
            tx.query("SELECT pg_sleep(0.15)").statement().await?;
            Ok(())
        }).await
    };
    let delete = async move {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        case_expenses::delete_receipt(firm_id, receipt, user_id).await
    };
    let (hold_result, delete_result) = tokio::join!(hold, delete);
    hold_result?;
    assert!(delete_result.is_err());
    Ok(())
}

async fn seed_held_receipt(firm: &Firm, admin: &User) -> laravel::Result<i64> {
    let client = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",status:"active",name:"Cliente hold concorrente" }).await?;
    let legal_case =
        create!(LegalCase::factory() { firm_id:firm.id,contact_id:Some(client.id),title:"Despesa sob hold" }).await?;
    let expense = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-01",
            amount_cents: 1000,
            category_id: category(firm.id, "custas_adiantadas").await?,
            description: "Comprovante recente",
            supplier: None,
            reimbursable: false,
            funding_state: "paga_pelo_cliente",
            paid_on: None,
            payment_account_id: None,
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    stored_receipt(firm.id, expense, 100_000).await
}

#[laravel::test]
async fn receipt_storage_deletion_outbox_retries_pending_objects(_: Application) -> laravel::Result<()> {
    let (firm, _, _) = setup().await?;
    let disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let key = format!("case-expenses/{}/retry/orphan.pdf", firm.id);
    disk.put(&key, "%PDF-1.7\nretry\n%%EOF").await?;
    query!("INSERT INTO case_expense_receipt_deletion_outbox(firm_id,storage_key) VALUES ({firm.id},{key})")
        .insert()
        .await?;
    assert_eq!(case_expenses::retry_receipt_storage_deletions().await?, 1);
    disk.assert_missing(&key).await;
    assert_eq!(
        query!(
            "SELECT count(*) FROM case_expense_receipt_deletion_outbox WHERE firm_id={firm.id} AND storage_key={key}"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    Ok(())
}

#[laravel::test]
async fn client_retention_uses_the_later_basis_and_has_an_audited_write_path(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = setup().await?;
    let (first_id, second_id) = create_retention_clients(&firm, &admin).await?;
    let bank = account(firm.id, &admin, "Retenção clientes").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    seed_client_receipts(&firm, &admin, bank, revenue, first_id, second_id).await?;
    cancel_client_invoice(&firm, &admin, revenue, first_id).await?;
    assert_retention_rows(&firm, first_id, second_id).await?;
    assert_retention_write_path(&app, &firm, &admin, &collaborator, first_id).await
}

async fn create_retention_clients(firm: &Firm, admin: &User) -> laravel::Result<(i64, i64)> {
    let first = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",is_company:false,status:"active",name:"Cliente atividade" }).await?;
    let second = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",is_company:true,status:"active",name:"Cliente mandato" }).await?;
    finance_books::update_client_retention(firm.id, first.id, Some("2025-01-01"), Some("529.982.247-25"), admin.id)
        .await?;
    finance_books::update_client_retention(
        firm.id,
        second.id,
        Some("2026-08-15"),
        Some("11.222.333/0001-81"),
        admin.id,
    )
    .await?;
    Ok((first.id, second.id))
}

async fn seed_client_receipts(
    firm: &Firm,
    admin: &User,
    bank: i64,
    revenue: i64,
    first_id: i64,
    second_id: i64,
) -> laravel::Result<()> {
    entry(
        firm.id,
        admin,
        bank,
        revenue,
        "entrada",
        "2026-07-20",
        "2026-07-01",
        1000,
        "Pagamento direto",
        Some(first_id),
        None,
    )
    .await?;
    entry(
        firm.id,
        admin,
        bank,
        revenue,
        "entrada",
        "2024-03-01",
        "2024-03-01",
        1000,
        "Pagamento direto",
        Some(second_id),
        None,
    )
    .await?;
    Ok(())
}

async fn cancel_client_invoice(firm: &Firm, admin: &User, revenue: i64, client_id: i64) -> laravel::Result<()> {
    let invoice_case =
        create!(LegalCase::factory() { firm_id:firm.id,contact_id:Some(client_id),title:"Fatura cancelada" }).await?;
    let cancelled_invoice =
        issue_invoice(firm.id, admin, client_id, invoice_case.id, revenue, "2027-07-20", 1000).await?;
    invoicing::cancel(
        firm.id,
        cancelled_invoice,
        "Cancelamento para regra de retenção",
        admin.id,
    )
    .await?;
    Ok(())
}

async fn assert_retention_rows(firm: &Firm, first_id: i64, second_id: i64) -> laravel::Result<()> {
    let clients = finance_books::retention_clients(firm.id).await?;
    let first_row = clients.iter().find(|client| client.contact_id == first_id).unwrap();
    assert_eq!(first_row.last_billing_or_payment_on.as_deref(), Some("2027-07-20"));
    assert_eq!(first_row.retention_ends_on.as_deref(), Some("2033-01-01"));
    assert_eq!(first_row.tax_document_masked.as_deref(), Some("••••4725"));
    let second_row = clients.iter().find(|client| client.contact_id == second_id).unwrap();
    assert_eq!(second_row.last_billing_or_payment_on.as_deref(), Some("2024-03-01"));
    assert_eq!(second_row.retention_ends_on.as_deref(), Some("2031-08-15"));
    let encrypted_document = query!(
        "SELECT document_encrypted FROM finance_contact_documents WHERE firm_id={firm.id} AND contact_id={first_id}"
    )
    .scalar::<String>()
    .await?
    .unwrap();
    assert!(!encrypted_document.contains("52998224725"));
    let metadata = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.retention.client_updated' AND subject_id={first_id}")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(metadata, json!({"kind":"client_retention"}));
    Ok(())
}

async fn assert_retention_write_path(
    app: &Application,
    firm: &Firm,
    admin: &User,
    collaborator: &User,
    first_id: i64,
) -> laravel::Result<()> {
    app.post(format!("/erp/financeiro/retencao/clientes/{first_id}"))
        .acting_as(admin)
        .json(json!({"contract_mandate_ended_on":"2025-02-01","tax_document":""}))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT contract_mandate_ended_on::text FROM contacts WHERE firm_id={firm.id} AND id={first_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("2025-02-01")
    );
    assert_document_errors_at_the_field(app, admin, first_id).await?;
    grant_permission(firm.id, collaborator.id, "finance.view").await?;
    app.post(format!("/erp/financeiro/retencao/clientes/{first_id}"))
        .acting_as(collaborator)
        .json(json!({"contract_mandate_ended_on":"2025-02-01"}))
        .await
        .assert_forbidden();
    let (other, _) = foreign_firm(firm, admin).await?;
    let foreign_contact =
        create!(Contact::factory() { firm_id:other,contact_type:"client",status:"active",name:"Outro cliente" })
            .await?;
    app.post(format!("/erp/financeiro/retencao/clientes/{}", foreign_contact.id))
        .acting_as(admin)
        .json(json!({"contract_mandate_ended_on":"2025-02-01"}))
        .await
        .assert_not_found();
    Ok(())
}

/// A person, so no CNPJ fits. Before #519 each of these answers was a whole page with "422".
async fn assert_document_errors_at_the_field(app: &Application, admin: &User, client_id: i64) -> laravel::Result<()> {
    let path = format!("/erp/financeiro/retencao/clientes/{client_id}");
    for (field, value) in [
        ("tax_document", "111.111.111-11"),
        ("tax_document", "11.222.333/0001-00"),
        ("tax_document", "12ABC34501DE35"),
        ("contract_mandate_ended_on", "2025-02-31"),
    ] {
        app.post(&path)
            .acting_as(admin)
            .form([(field, value)])
            .await
            .assert_invalid(&[field]);
    }
    assert_eq!(stored_number(client_id).await?.as_deref(), Some("52998224725"));
    query!("UPDATE contacts SET is_company=true WHERE id={client_id}")
        .update()
        .await?;
    app.post(&path)
        .acting_as(admin)
        .form([("tax_document", "12.abc.345/01de-35")])
        .await
        .assert_redirect();
    assert_eq!(stored_number(client_id).await?.as_deref(), Some("12ABC34501DE35"));
    Ok(())
}

async fn stored_number(contact_id: i64) -> laravel::Result<Option<String>> {
    let stored = query!("SELECT document_encrypted FROM finance_contact_documents WHERE contact_id={contact_id}")
        .scalar::<String>()
        .await?;
    stored.map(|number| laravel::crypt::decrypt_string(&number)).transpose()
}

/// A company whose only number has wrong check digits, and a receipt of it.
async fn company_with_old_number(firm: &Firm, admin: &User) -> laravel::Result<i64> {
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}").update().await?;
    let company =
        create!(Contact::factory() { firm_id: firm.id, contact_type: "client", is_company: true, name: "Pagador PJ" })
            .await?;
    let wrong = laravel::crypt::encrypt_string("11222333000100")?;
    query!("UPDATE contacts SET tax_document_encrypted={wrong} WHERE id={company.id}")
        .update()
        .await?;
    let bank = account(firm.id, admin, "Caixa").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let (day, month) = ("2027-04-04", "2027-04-01");
    entry(
        firm.id,
        admin,
        bank,
        revenue,
        "entrada",
        day,
        month,
        30_000,
        "Receita PJ",
        Some(company.id),
        None,
    )
    .await?;
    Ok(company.id)
}

/// Such a number, kept until a person looks at it, does not take the client out of the books and is named on the
/// retention page. Saving another number there leaves it, because the page cannot settle it (ADR 0096).
#[laravel::test]
async fn an_old_number_to_check_keeps_the_classification(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_on(&app, "2027-05-05").await?;
    let company = company_with_old_number(&firm, &admin).await?;
    let report = finance_books::books_report(firm.id, admin.id, "2027-04", "2027-04").await?;
    let listed: Vec<_> = report
        .autonomo
        .iter()
        .map(|row| (row.payer_type.as_str(), row.total_cents.as_str()))
        .collect();
    assert_eq!(listed, [("PJ", "30000")]);

    let row = async || {
        let rows = finance_books::retention_clients(firm.id).await?;
        let row = rows.into_iter().find(|row| row.contact_id == company).unwrap();
        Ok::<_, laravel::Error>((row.tax_document_masked, row.tax_document_to_review))
    };
    assert_eq!(row().await?, (None, Some("••••0100".to_owned())));
    finance_books::update_client_retention(firm.id, company, None, Some("11.222.333/0001-81"), admin.id).await?;
    assert_eq!(row().await?, (Some("••••0181".to_owned()), Some("••••0100".to_owned())));
    Ok(())
}
