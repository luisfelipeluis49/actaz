use super::*;

#[test]
fn withholding_uses_integer_rounding_and_the_month_threshold() {
    let calc = |gross, prior| {
        invoicing::calculate_withholding(gross, prior, 0, "sociedade", "lucro_presumido", true, 0, false)
    };
    let ten_thousand = calc(1_000_000, 0);
    assert_eq!((ten_thousand.irrf_cents, ten_thousand.csrf_cents), (15_000, 46_500));
    assert_eq!(1_000_000 - ten_thousand.irrf_cents - ten_thousand.csrf_cents, 938_500);
    let five_hundred = calc(50_000, 0);
    assert_eq!((five_hundred.irrf_cents, five_hundred.csrf_cents), (0, 2_325));
    assert_eq!(50_000 - five_hundred.irrf_cents - five_hundred.csrf_cents, 47_675);
    let two_hundred = calc(20_000, 0);
    assert_eq!((two_hundred.irrf_cents, two_hundred.csrf_cents), (0, 0));
    assert_eq!(20_000 - two_hundred.irrf_cents - two_hundred.csrf_cents, 20_000);
    let first_month_invoice = calc(15_000, 0);
    assert_eq!(
        (
            first_month_invoice.csrf_cumulative_cents,
            first_month_invoice.csrf_cents
        ),
        (698, 0)
    );
    let second_month_invoice =
        invoicing::calculate_withholding(15_000, 15_000, 0, "sociedade", "lucro_presumido", true, 0, false);
    assert_eq!(
        (
            second_month_invoice.csrf_cumulative_cents,
            second_month_invoice.csrf_cents
        ),
        (1_395, 1_395)
    );
    assert_withholding_exemptions();
}

fn assert_withholding_exemptions() {
    assert_eq!(
        invoicing::calculate_withholding(1_000_000, 0, 0, "sociedade", "simples_nacional", true, 500, false).iss_cents,
        0
    );
    assert_eq!(
        invoicing::calculate_withholding(1_000_000, 0, 0, "sociedade", "lucro_real", false, 500, false).irrf_cents,
        0
    );
    let autonomous = invoicing::calculate_withholding(1_000_000, 0, 0, "autonomo_pf", "lucro_real", true, 500, false);
    assert_eq!(
        (autonomous.irrf_cents, autonomous.csrf_cents, autonomous.iss_cents),
        (0, 0, 0)
    );
    assert_eq!(
        invoicing::calculate_withholding(1_000_000, 0, 0, "sociedade", "lucro_real", true, 500, true).iss_cents,
        0
    );
    assert_eq!(
        invoicing::calculate_withholding(1_000_000, 0, 0, "sociedade", "lucro_real", true, 500, false).iss_cents,
        50_000
    );
}

/// Ids shared by the phases of the invoice lifecycle test.
#[derive(Clone, Copy)]
struct Flow {
    firm_id: i64,
    admin_id: i64,
    client_id: i64,
    case_id: i64,
    entry: i64,
}

async fn assert_reservation_is_released_on_draft_deletion(f: &Flow) -> laravel::Result<i64> {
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

async fn assert_time_items_can_be_added_and_removed(f: &Flow, draft: i64) -> laravel::Result<()> {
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
    assert_eq!(invoicing::draft_items(firm_id, draft).await?.len(), 2);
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

async fn assert_manual_item_is_encrypted_and_removable(f: &Flow, draft: i64) -> laravel::Result<()> {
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
        invoicing::draft_items(firm_id, draft).await?[0].description,
        "Serviços advocatícios"
    );
    invoicing::remove_draft_item(firm_id, draft, manual_item, admin_id).await?;
    Ok(())
}

async fn emit_first_invoice(f: &Flow, draft: i64) -> laravel::Result<(i64, String)> {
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

async fn assert_invoice_listing_flags_free_text(app: &Application, admin: &User, draft: i64) {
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

async fn assert_invoice_amounts_and_texts(f: &Flow, draft: i64) -> laravel::Result<()> {
    let firm_id = f.firm_id;
    let invoice = query!(
        "SELECT gross_cents,irrf_cents,csrf_cents,net_cents FROM invoices WHERE firm_id={firm_id} AND id={draft}"
    )
    .select_one_as::<(i64, i64, i64, i64)>()
    .await?
    .unwrap();
    assert_eq!(invoice, (1_000_000, 15_000, 46_500, 938_500));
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

async fn assert_client_classification_and_ciphertext(f: &Flow, draft: i64) -> laravel::Result<()> {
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

async fn assert_title_and_billing_state(f: &Flow, number: &str) -> laravel::Result<()> {
    let (firm_id, entry) = (f.firm_id, f.entry);
    let title =
        query!("SELECT t.amount_cents FROM finance_titles t WHERE t.firm_id={firm_id} AND t.document_number={number}")
            .scalar::<i64>()
            .await?;
    assert_eq!(title, Some(938_500));
    let invoice_title_id = title_id_for_number(firm_id, &number).await?;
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

async fn assert_issued_invoice_is_immutable(f: &Flow, draft: i64) -> laravel::Result<()> {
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

async fn assert_unbilling_needs_the_cancellation_transaction(f: &Flow, draft: i64) -> laravel::Result<()> {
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
async fn assert_cancellation_exception_rejects(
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

async fn assert_cancellation_and_reissue(f: &Flow, draft: i64, category: i64, number: &str) -> laravel::Result<()> {
    let (firm_id, admin_id, client_id, entry) = (f.firm_id, f.admin_id, f.client_id, f.entry);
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
        json!({"kind":"invoice","title_id":title_id_for_number(firm_id,&number).await?})
    );
    Ok(())
}

async fn make_company_presumido(firm_id: i64, client_id: i64) -> laravel::Result<()> {
    query!("UPDATE contacts SET is_company=true WHERE firm_id={firm_id} AND id={client_id}")
        .update()
        .await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm_id}")
        .update()
        .await?;
    Ok(())
}

#[laravel::test]
async fn draft_reservation_deletion_emission_and_cancellation_preserve_the_invoice_number(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    make_company_presumido(firm.id, client.id).await?;
    let flow = Flow {
        firm_id: firm.id,
        admin_id: admin.id,
        client_id: client.id,
        case_id: case.id,
        entry: approved_entry(firm.id, admin.id, case.id, 1_000_000).await?,
    };
    let draft = assert_reservation_is_released_on_draft_deletion(&flow).await?;
    assert_time_items_can_be_added_and_removed(&flow, draft).await?;
    assert_manual_item_is_encrypted_and_removable(&flow, draft).await?;
    let (category, number) = emit_first_invoice(&flow, draft).await?;
    assert_invoice_listing_flags_free_text(&app, &admin, draft).await;
    assert_invoice_amounts_and_texts(&flow, draft).await?;
    assert_client_classification_and_ciphertext(&flow, draft).await?;
    assert_title_and_billing_state(&flow, &number).await?;
    assert_issued_invoice_is_immutable(&flow, draft).await?;
    let title_id = title_id_for_number(firm.id, &number).await?;
    assert_cancellation_exception_rejects(
        &flow,
        draft,
        title_id,
        "UPDATE time_entries SET status='aprovado',invoice_id=NULL,minutes=minutes+1 WHERE firm_id=$1 AND id=$2",
        "the cancellation exception must not permit minute changes",
    )
    .await;
    assert_cancellation_exception_rejects(
        &flow,
        draft,
        title_id,
        "UPDATE time_entries SET status='aprovado',invoice_id=NULL,rate_cents_snapshot=rate_cents_snapshot+1 WHERE firm_id=$1 AND id=$2",
        "the cancellation exception must not permit rate changes",
    )
    .await;
    assert_cancellation_and_reissue(&flow, draft, category, &number).await
}

#[laravel::test]
async fn invoice_routes_accept_select_strings_and_blank_optional_text(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let first_entry = approved_entry(firm.id, admin.id, case.id, 50_000).await?;
    let second_entry = approved_entry(firm.id, admin.id, case.id, 20_000).await?;
    app.post("/erp/financeiro/faturamento")
        .acting_as(&admin)
        .json(json!({"client_id":client.id,"time_entry_ids":[first_entry],"competence_month":"2027-05-01","free_text":""}))
        .await
        .assert_redirect();
    let draft = query!(
        "SELECT id FROM invoices WHERE firm_id={firm.id} AND client_contact_id={client.id} AND status='rascunho'"
    )
    .scalar::<i64>()
    .await?
    .expect("draft created through the UI route");
    assert_eq!(
        query!("SELECT free_text_encrypted FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<Option<String>>()
            .await?
            .flatten(),
        None
    );
    add_second_time_entry_through_the_route(&app, &admin, firm.id, draft, second_entry).await?;
    emit_and_set_nsfe_through_the_routes(&app, &admin, firm.id, draft).await
}

async fn add_second_time_entry_through_the_route(
    app: &Application,
    admin: &User,
    firm_id: i64,
    draft: i64,
    second_entry: i64,
) -> laravel::Result<()> {
    app.post(format!("/erp/financeiro/faturamento/{draft}/itens/tempo"))
        .acting_as(admin)
        .json(json!({"time_entry_id":second_entry.to_string()}))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT count(*)::bigint FROM invoice_items WHERE firm_id={firm_id} AND invoice_id={draft}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    Ok(())
}

async fn emit_and_set_nsfe_through_the_routes(
    app: &Application,
    admin: &User,
    firm_id: i64,
    draft: i64,
) -> laravel::Result<()> {
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm_id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    app.post(format!("/erp/financeiro/faturamento/{draft}/emissao"))
        .acting_as(admin)
        .json(json!({"category_id":category.to_string(),"issued_on":"2027-05-01","due_on":"2027-05-31"}))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm_id} AND id={draft}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("emitida")
    );
    app.patch(format!("/erp/financeiro/faturamento/{draft}/nsfe"))
        .acting_as(admin)
        .json(json!({"nsfe_number":"NFS-45-UI","nsfe_issued_on":"2027-05-10"}))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT nsfe_number,nsfe_issued_on::text FROM invoices WHERE firm_id={firm_id} AND id={draft}")
            .select_one_as::<(Option<String>, Option<String>)>()
            .await?
            .unwrap(),
        (Some("NFS-45-UI".to_owned()), Some("2027-05-10".to_owned()))
    );
    Ok(())
}
