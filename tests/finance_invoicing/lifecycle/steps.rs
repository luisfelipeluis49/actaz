use super::*;

/// Ids shared by the phases of the invoice lifecycle test.
#[derive(Clone, Copy)]
pub(super) struct Flow {
    pub(super) firm_id: i64,
    pub(super) admin_id: i64,
    pub(super) client_id: i64,
    pub(super) case_id: i64,
    pub(super) entry: i64,
}

pub(super) async fn assert_reservation_is_released_on_draft_deletion(f: &Flow) -> laravel::Result<i64> {
    let (firm_id, admin_id, client_id, entry) = (f.firm_id, f.admin_id, f.client_id, f.entry);
    let first =
        invoicing::create_draft(firm_id, client_id, &[entry], "2027-02-01", false, None, None, admin_id).await?;
    let reserved = query!("SELECT invoice_id FROM time_entries WHERE firm_id={firm_id} AND id={entry}")
        .scalar::<i64>()
        .await?;
    assert_eq!(reserved, Some(first));
    assert!(
        invoicing::create_draft(firm_id, client_id, &[entry], "2027-02-01", false, None, None, admin_id)
            .await
            .is_err()
    );
    invoicing::delete_draft(firm_id, first, admin_id).await?;
    assert_eq!(
        query!("SELECT invoice_id FROM time_entries WHERE firm_id={firm_id} AND id={entry}")
            .scalar::<Option<i64>>()
            .await?
            .flatten(),
        None
    );
    let draft = invoicing::create_draft(
        firm_id,
        client_id,
        &[entry],
        "2027-02-01",
        false,
        Some(true),
        Some("Observação adicional"),
        admin_id,
    )
    .await?;
    Ok(draft)
}

pub(super) async fn assert_time_items_can_be_added_and_removed(f: &Flow, draft: i64) -> laravel::Result<()> {
    let (firm_id, admin_id, case_id) = (f.firm_id, f.admin_id, f.case_id);
    let additional_entry = approved_entry(firm_id, admin_id, case_id, 20_000).await?;
    invoicing::add_time_entry(firm_id, draft, additional_entry, admin_id).await?;
    let additional_item = query!("SELECT id FROM invoice_items WHERE firm_id={firm_id} AND invoice_id={draft} AND time_entry_id={additional_entry}")
        .scalar::<i64>().await?.expect("additional time item");
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND subject_id={draft} AND action='finance.invoice.item_added'")
            .scalar::<serde_json::Value>().await?.unwrap(),
        json!({"kind":"tempo","item_id":additional_item})
    );
    assert_eq!(invoicing::draft_items(firm_id, draft, (0, false)).await?.len(), 2);
    invoicing::remove_draft_item(firm_id, draft, additional_item, admin_id).await?;
    assert_eq!(
        query!("SELECT invoice_id FROM time_entries WHERE firm_id={firm_id} AND id={additional_entry}")
            .scalar::<Option<i64>>()
            .await?
            .flatten(),
        None
    );
    Ok(())
}

pub(super) async fn assert_manual_item_is_encrypted_and_removable(f: &Flow, draft: i64) -> laravel::Result<()> {
    let (firm_id, admin_id) = (f.firm_id, f.admin_id);
    let manual_item = invoicing::add_manual_item(firm_id, draft, "Custas judiciais", "50,00", admin_id).await?;
    assert!(
        invoicing::invoices(firm_id)
            .await?
            .iter()
            .any(|invoice| invoice.id == draft && invoice.has_free_text)
    );
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND subject_id={draft} AND action='finance.invoice.item_added' ORDER BY id DESC LIMIT 1")
            .scalar::<serde_json::Value>().await?.unwrap(),
        json!({"kind":"manual","item_id":manual_item})
    );
    let manual_cipher = query!("SELECT description FROM invoice_items WHERE firm_id={firm_id} AND id={manual_item}")
        .scalar::<Encrypted<String>>()
        .await?
        .expect("manual item encryption");
    assert_eq!(manual_cipher.as_str(), "Custas judiciais");
    assert_eq!(
        invoicing::draft_items(firm_id, draft, (0, false)).await?[0].description,
        "Serviços advocatícios"
    );
    invoicing::remove_draft_item(firm_id, draft, manual_item, admin_id).await?;
    Ok(())
}

pub(super) async fn emit_first_invoice(f: &Flow, draft: i64) -> laravel::Result<(i64, String)> {
    let (firm_id, admin_id) = (f.firm_id, f.admin_id);
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let number = invoicing::emit(firm_id, draft, category, "2027-02-28", "2027-02-01", admin_id).await?;
    assert_eq!(number, "2027/000001");
    Ok((category, number))
}

pub(super) async fn assert_invoice_listing_flags_free_text(app: &Application, admin: &User, draft: i64) {
    let invoices_page = app
        .get("/erp/financeiro/faturamento")
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert!(
        invoices_page
            .prop("invoices")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|invoice| invoice["id"].as_i64() == Some(draft) && invoice["has_free_text"] == true)
    );
}

pub(super) async fn assert_invoice_amounts_and_texts(f: &Flow, draft: i64) -> laravel::Result<()> {
    let firm_id = f.firm_id;
    let invoice = query!(
        "SELECT gross_cents,irrf_cents,csll_cents,net_cents FROM invoices WHERE firm_id={firm_id} AND id={draft}"
    )
    .select_one_as::<(i64, i64, i64, i64)>()
    .await?
    .unwrap();
    assert_eq!(invoice, (1_000_000, 15_000, 0, 985_000));
    let description = query!("SELECT service_description FROM invoices WHERE firm_id={firm_id} AND id={draft}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    assert_eq!(
        description.as_str(),
        "Honorários advocatícios — Fatura nº 2027/000001 — Ref. 02/2027"
    );
    let free_text = query!("SELECT free_text_encrypted FROM invoices WHERE firm_id={firm_id} AND id={draft}")
        .scalar::<Encrypted<String>>()
        .await?
        .unwrap();
    assert_eq!(free_text.as_str(), "Observação adicional");
    Ok(())
}

pub(super) async fn assert_client_classification_and_ciphertext(f: &Flow, draft: i64) -> laravel::Result<()> {
    let (firm_id, client_id) = (f.firm_id, f.client_id);
    let classification = query!("SELECT subject_type,metadata FROM activity_log WHERE firm_id={firm_id} AND subject_id={client_id} AND action='finance.invoice.client_classified'")
        .select_one_as::<(String,serde_json::Value)>().await?.unwrap();
    assert_eq!(classification.0, "Contact");
    assert_eq!(classification.1, json!({"kind":"company_type"}));
    let cipher = query!("SELECT free_text_encrypted FROM invoices WHERE firm_id={firm_id} AND id={draft}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!cipher.contains("Observação adicional"));
    let item_description =
        query!("SELECT description FROM invoice_items WHERE firm_id={firm_id} AND invoice_id={draft}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert_eq!(item_description.as_str(), "Serviços advocatícios");
    Ok(())
}

pub(super) async fn assert_title_and_billing_state(f: &Flow, number: &str) -> laravel::Result<()> {
    let (firm_id, entry) = (f.firm_id, f.entry);
    let title =
        query!("SELECT t.amount_cents FROM finance_titles t WHERE t.firm_id={firm_id} AND t.document_number={number}")
            .scalar::<i64>()
            .await?;
    assert_eq!(title, Some(985_000));
    let invoice_title_id = title_id_for_number(firm_id, number).await?;
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND action='finance.title.created' AND subject_id={invoice_title_id}")
            .scalar::<serde_json::Value>()
            .await?
            .unwrap(),
        json!({"kind":"receber"})
    );
    assert_eq!(
        query!("SELECT status FROM time_entries WHERE firm_id={firm_id} AND id={entry}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("faturado")
    );
    Ok(())
}

pub(super) async fn assert_issued_invoice_is_immutable(f: &Flow, draft: i64) -> laravel::Result<()> {
    let (firm_id, entry) = (f.firm_id, f.entry);
    assert!(
        query!("UPDATE invoices SET gross_cents=gross_cents+1 WHERE firm_id={firm_id} AND id={draft}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("UPDATE invoice_items SET amount_cents=amount_cents+1 WHERE firm_id={firm_id} AND invoice_id={draft}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("UPDATE time_entries SET minutes=minutes+1 WHERE firm_id={firm_id} AND id={entry}")
            .update()
            .await
            .is_err()
    );
    assert_unbilling_needs_the_cancellation_transaction(f, draft).await
}

pub(super) async fn assert_unbilling_needs_the_cancellation_transaction(f: &Flow, draft: i64) -> laravel::Result<()> {
    let (firm_id, entry) = (f.firm_id, f.entry);
    let unbill_outside_cancellation = db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_cancel','on',true)")
            .statement()
            .await?;
        tx.query("UPDATE time_entries SET status='aprovado',invoice_id=NULL WHERE firm_id=$1 AND id=$2")
            .bind(firm_id)
            .bind(entry)
            .update()
            .await?;
        Ok(())
    })
    .await;
    assert!(
        unbill_outside_cancellation.is_err(),
        "unbilling must fail outside the cancellation transaction"
    );
    query!(
        "UPDATE invoices SET nsfe_number='NFS-45',nsfe_issued_on='2027-02-20' WHERE firm_id={firm_id} AND id={draft}"
    )
    .update()
    .await?;
    Ok(())
}

/// Runs a cancellation that also tampers with the billed time entry; the database must refuse it.
pub(super) async fn assert_cancellation_exception_rejects(
    f: &Flow,
    draft: i64,
    title_id: i64,
    tamper_sql: &'static str,
    message: &str,
) {
    let (firm_id, admin_id, entry) = (f.firm_id, f.admin_id, f.entry);
    let abuse = db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_cancel','on',true)")
            .statement()
            .await?;
        finance::cancel_title_in_transaction(tx, firm_id, title_id, "tentativa de abuso", admin_id).await?;
        let reason = tx
            .query("SELECT cancellation_reason_encrypted FROM finance_titles WHERE firm_id=$1 AND id=$2")
            .bind(firm_id)
            .bind(title_id)
            .scalar::<Encrypted<String>>()
            .await?
            .ok_or_else(|| laravel::abort(500))?;
        tx.query("UPDATE invoices SET status='cancelada',cancellation_reason_encrypted=$1 WHERE firm_id=$2 AND id=$3")
            .bind(reason)
            .bind(firm_id)
            .bind(draft)
            .update()
            .await?;
        tx.query("UPDATE invoice_items SET reservation_active=false WHERE firm_id=$1 AND invoice_id=$2")
            .bind(firm_id)
            .bind(draft)
            .update()
            .await?;
        tx.query(tamper_sql).bind(firm_id).bind(entry).update().await?;
        Ok(())
    })
    .await;
    assert!(abuse.is_err(), "{message}");
}

pub(super) async fn assert_cancellation_state_and_audit(f: &Flow, draft: i64) -> laravel::Result<()> {
    let (firm_id, admin_id, entry) = (f.firm_id, f.admin_id, f.entry);
    invoicing::cancel(firm_id, draft, "Cancelamento de teste", admin_id).await?;
    assert_eq!(
        query!("SELECT status FROM time_entries WHERE firm_id={firm_id} AND id={entry}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aprovado")
    );
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm_id} AND id={draft}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelada")
    );
    let cancel_metadata = query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND subject_id={draft} AND action='finance.invoice.cancelled'")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(cancel_metadata, json!({"kind":"invoice"}));
    let draft_metadata = query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND subject_id={draft} AND action='finance.invoice.draft_created'")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(draft_metadata, json!({"kind":"invoice"}));
    Ok(())
}

pub(super) async fn assert_reissue_after_cancel(
    f: &Flow,
    draft: i64,
    category: i64,
    number: &str,
) -> laravel::Result<()> {
    let (firm_id, admin_id, client_id, entry) = (f.firm_id, f.admin_id, f.client_id, f.entry);
    let next = invoicing::create_draft(firm_id, client_id, &[entry], "2027-02-01", false, None, None, admin_id).await?;
    assert_eq!(
        invoicing::emit(firm_id, next, category, "2027-02-28", "2027-02-01", admin_id).await?,
        "2027/000002"
    );
    let audits=query!("SELECT action,metadata FROM activity_log WHERE firm_id={firm_id} AND subject_id={draft} AND action='finance.invoice.issued'")
        .select_one_as::<(String,serde_json::Value)>().await?.unwrap();
    assert_eq!(audits.0, "finance.invoice.issued");
    assert_eq!(
        audits.1,
        json!({"kind":"invoice","title_id":title_id_for_number(firm_id,number).await?})
    );
    Ok(())
}
