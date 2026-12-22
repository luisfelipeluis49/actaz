use super::*;
use crate::common::finance::category;
use crate::common::members::member;

#[laravel::test]
async fn cross_firm_contact_entry_invoice_item_and_category_ids_are_not_resolvable(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let foreign = seed_foreign_invoice(&admin).await?;
    let local_entry = approved_entry(firm.id, admin.id, case.id, 50_000).await?;
    let local_draft = draft_of(firm.id, admin.id, client.id, &[local_entry], "2027-03-01").await?;

    app.post("/erp/financeiro/faturamento")
        .acting_as(&admin)
        .json(json!({"client_id":foreign.client,"time_entry_ids":[],"competence_month":"bad"}))
        .await
        .assert_status(404);
    app.post("/erp/financeiro/faturamento")
        .acting_as(&admin)
        .json(json!({"client_id":client.id,"time_entry_ids":[foreign.entry],"competence_month":"not-a-month"}))
        .await
        .assert_status(404);
    app.delete(format!("/erp/financeiro/faturamento/{}", foreign.draft))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.delete(format!(
        "/erp/financeiro/faturamento/{local_draft}/itens/{}",
        foreign.item
    ))
    .acting_as(&admin)
    .await
    .assert_status(404);
    app.post(format!("/erp/financeiro/faturamento/{local_draft}/emissao"))
        .acting_as(&admin)
        .json(json!({"category_id":foreign.category,"due_on":"invalid-date","issued_on":"2027-03-01"}))
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test]
async fn an_issued_invoice_of_another_firm_has_no_client_document(app: Application) -> laravel::Result<()> {
    let (_, admin, ..) = setup().await?;
    let foreign = seed_foreign_invoice(&admin).await?;
    let (firm, draft) = (foreign.firm, foreign.draft);
    invoicing::emit(firm, draft, foreign.category, "2027-03-30", "2027-03-01", admin.id).await?;
    for document in ["cliente", "cliente.pdf"] {
        app.get(format!("/erp/financeiro/faturamento/{draft}/{document}"))
            .acting_as(&admin)
            .await
            .assert_status(404);
    }
    Ok(())
}

/// A draft invoice in another firm where the administrator also has a membership.
struct ForeignInvoice {
    firm: i64,
    client: i64,
    entry: i64,
    draft: i64,
    item: i64,
    category: i64,
}

async fn seed_foreign_invoice(admin: &User) -> laravel::Result<ForeignInvoice> {
    let other_firm = Firm::factory().create().await?;
    let other_client = create!(Contact::factory() { firm_id: other_firm.id, contact_type: "client", status: "active", name: "Cliente externo" }).await?;
    let other_case = create!(LegalCase::factory() { firm_id: other_firm.id, contact_id: Some(other_client.id), responsible_user_id: Some(admin.id) }).await?;
    query!("INSERT INTO firm_user (firm_id,user_id,profile_id,active) SELECT {other_firm.id},{admin.id},id,true FROM profiles WHERE name='Administrator'")
        .insert().await?;
    let entry = approved_entry(other_firm.id, admin.id, other_case.id, 50_000).await?;
    let draft = draft_of(other_firm.id, admin.id, other_client.id, &[entry], "2027-03-01").await?;
    let item = query!("SELECT id FROM invoice_items WHERE firm_id={other_firm.id} AND invoice_id={draft}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let category = category(other_firm.id, "honorarios_contratuais").await?;
    Ok(ForeignInvoice {
        firm: other_firm.id,
        client: other_client.id,
        entry,
        draft,
        item,
        category,
    })
}

async fn draft_of(
    firm_id: i64,
    admin_id: i64,
    client_id: i64,
    entries: &[i64],
    competence: &str,
) -> laravel::Result<i64> {
    invoicing::create_draft(firm_id, client_id, entries, competence, false, None, None, admin_id).await
}

/// Ids shared by the client-view checks of one invoiced case.
struct Billing<'a> {
    firm_id: i64,
    admin: &'a User,
    client_id: i64,
    case_id: i64,
    category: i64,
}

#[laravel::test]
async fn client_invoice_view_uses_snapshotted_masking_and_band_subtotals(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let mut sealed_case = LegalCase::find_or_fail(case.id).await?;
    sealed_case.seal(admin.id).await?;
    let category = category(firm.id, "honorarios_contratuais").await?;
    query!("INSERT INTO case_billing_configs (firm_id,legal_case_id,billing_mode,mask_rates) VALUES ({firm.id},{case.id},'por_hora',false)")
        .insert().await?;
    let billing = Billing {
        firm_id: firm.id,
        admin: &admin,
        client_id: client.id,
        case_id: case.id,
        category,
    };
    let manual_id = assert_unmasked_client_view(&app, &billing).await?;
    assert_band_subtotals_view(&app, &billing).await?;
    assert_single_rate_view_is_masked(&app, &billing).await?;
    assert_masked_billing_modes(&app, &billing).await?;
    assert!(
        query!("SELECT id FROM invoice_items WHERE firm_id={firm.id} AND id={manual_id}")
            .scalar::<i64>()
            .await?
            .is_some()
    );
    Ok(())
}

/// Issues an unmasked invoice with a manual line and returns the manual item id.
async fn assert_unmasked_client_view(app: &Application, billing: &Billing<'_>) -> laravel::Result<i64> {
    let Billing {
        firm_id,
        admin,
        client_id,
        case_id,
        category,
    } = *billing;
    let unmasked_entry = approved_entry(firm_id, admin.id, case_id, 35_000).await?;
    let unmasked_draft = draft_of(firm_id, admin.id, client_id, &[unmasked_entry], "2027-04-01").await?;
    let manual_id =
        invoicing::add_manual_item(firm_id, unmasked_draft, "Consultoria contratual", "10,00", admin.id).await?;
    let unmasked_number =
        invoicing::emit(firm_id, unmasked_draft, category, "2027-04-30", "2027-04-01", admin.id).await?;
    let unmasked_view = app
        .get(format!("/erp/financeiro/faturamento/{unmasked_draft}/cliente"))
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(
        unmasked_view.prop("invoice.description").unwrap().as_str().unwrap(),
        format!("Honorários advocatícios — Fatura nº {unmasked_number} — Ref. 04/2027")
    );
    assert_eq!(unmasked_view.prop("items.0.member_name").unwrap(), "Administrador Demo");
    assert_eq!(unmasked_view.prop("items.0.amount_cents").unwrap(), "35000");
    assert_eq!(
        unmasked_view.prop("items.1.description").unwrap(),
        "Consultoria contratual"
    );
    assert_eq!(unmasked_view.prop("items.1.amount_cents").unwrap(), "1000");
    Ok(manual_id)
}

async fn assert_band_subtotals_view(app: &Application, billing: &Billing<'_>) -> laravel::Result<()> {
    let Billing {
        firm_id,
        admin,
        client_id,
        case_id,
        category,
    } = *billing;
    query!("UPDATE case_billing_configs SET mask_rates=true WHERE firm_id={firm_id} AND legal_case_id={case_id}")
        .update()
        .await?;
    let first_rate = approved_entry_with_snapshot(firm_id, admin.id, case_id, 35_000, "associado_pleno", true).await?;
    let second_rate = approved_entry_with_snapshot(firm_id, admin.id, case_id, 50_000, "socio", true).await?;
    let masked_hourly_draft = draft_of(firm_id, admin.id, client_id, &[first_rate, second_rate], "2027-04-01").await?;
    let masked_number = invoicing::emit(
        firm_id,
        masked_hourly_draft,
        category,
        "2027-04-30",
        "2027-04-02",
        admin.id,
    )
    .await?;
    query!("UPDATE case_billing_configs SET mask_rates=false WHERE firm_id={firm_id} AND legal_case_id={case_id}")
        .update()
        .await?;
    let masked_hourly = app
        .get(format!("/erp/financeiro/faturamento/{masked_hourly_draft}/cliente"))
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(
        masked_hourly.prop("invoice.description").unwrap().as_str().unwrap(),
        format!("Honorários advocatícios — Fatura nº {masked_number} — Ref. 04/2027")
    );
    let subtotals = masked_hourly.prop("items").unwrap().as_array().unwrap();
    assert_band_subtotals(subtotals);
    Ok(())
}

fn assert_band_subtotals(subtotals: &[serde_json::Value]) {
    assert_eq!(subtotals.len(), 2);
    assert!(subtotals.iter().all(|item| {
        item["kind"] == "subtotal"
            && item
                .as_object()
                .is_some_and(|fields| !fields.contains_key("member_name"))
            && item["amount_cents"].is_string()
    }));
}

async fn assert_single_rate_view_is_masked(app: &Application, billing: &Billing<'_>) -> laravel::Result<()> {
    let Billing {
        firm_id,
        admin,
        client_id,
        case_id,
        category,
    } = *billing;
    query!("UPDATE case_billing_configs SET mask_rates=true WHERE firm_id={firm_id} AND legal_case_id={case_id}")
        .update()
        .await?;
    let single_rate = approved_entry(firm_id, admin.id, case_id, 35_000).await?;
    let single_draft = draft_of(firm_id, admin.id, client_id, &[single_rate], "2027-04-01").await?;
    invoicing::emit(firm_id, single_draft, category, "2027-04-30", "2027-04-03", admin.id).await?;
    let single_view = app
        .get(format!("/erp/financeiro/faturamento/{single_draft}/cliente"))
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert!(single_view.prop("items.0.amount_cents").unwrap().is_null());
    assert!(single_view.prop("items.0.member_name").is_none());
    Ok(())
}

async fn assert_masked_billing_modes(app: &Application, billing: &Billing<'_>) -> laravel::Result<()> {
    let Billing {
        firm_id,
        admin,
        client_id,
        case_id,
        category,
    } = *billing;
    for (index, mode) in ["fixo", "mensal", "blended"].into_iter().enumerate() {
        let blended_rate: Option<i64> = (mode == "blended").then_some(25_000);
        query!("UPDATE case_billing_configs SET billing_mode={mode},blended_rate_cents={blended_rate},mask_rates=true WHERE firm_id={firm_id} AND legal_case_id={case_id}")
            .update().await?;
        let entry = approved_entry(firm_id, admin.id, case_id, 35_000).await?;
        let draft = draft_of(firm_id, admin.id, client_id, &[entry], "2027-04-01").await?;
        let issue_day = format!("2027-04-0{}", index + 4);
        invoicing::emit(firm_id, draft, category, "2027-04-30", &issue_day, admin.id).await?;
        let masked_view = app
            .get(format!("/erp/financeiro/faturamento/{draft}/cliente"))
            .acting_as(admin)
            .await
            .assert_ok()
            .assert_inertia();
        assert!(masked_view.prop("items.0.amount_cents").unwrap().is_null());
        assert!(masked_view.prop("items.0.member_name").is_none());
        assert_eq!(masked_view.prop("items.0.minutes").unwrap(), 60);
    }
    Ok(())
}

#[laravel::test]
async fn issued_invoice_receivable_gets_collection_defaults_and_safe_reminder_content(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let category = category(firm.id, "honorarios_contratuais").await?;
    let (_, invoice_number) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        category,
        "2027-01-01",
        "2027-01-15",
        100_000,
    )
    .await?;
    let title_id = title_id_for_number(firm.id, &invoice_number).await?;

    assert_eq!(
        query!(
            "SELECT multa_bps,encargos_mode FROM finance_title_charges WHERE firm_id={firm.id} AND title_id={title_id}"
        )
        .select_one_as::<(i32, String)>()
        .await?,
        Some((0, "legal".into()))
    );
    assert_eq!(
        query!("SELECT count(*) FROM collection_reminders WHERE firm_id={firm.id} AND title_id={title_id} AND active AND status='agendada' AND channel='email'")
            .scalar::<i64>()
            .await?
            .unwrap(),
        5
    );

    assert_reminders_hide_the_invoice_number(&app, firm.id, title_id, &invoice_number).await?;
    Ok(())
}

async fn assert_reminders_hide_the_invoice_number(
    app: &Application,
    firm_id: i64,
    title_id: i64,
    invoice_number: &str,
) -> laravel::Result<()> {
    app.travel_to("2028-01-05T15:00:00Z".parse::<Timestamp>()?);
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let messages = query!("SELECT subject,body FROM collection_outbox WHERE firm_id={firm_id} AND title_id={title_id}")
        .select_as::<(String, String)>()
        .await?;
    assert!(!messages.is_empty());
    for (subject, body) in messages {
        assert!(subject.contains(&format!("Título nº {title_id}")));
        assert!(body.contains(&format!("Título nº {title_id}")));
        assert!(!subject.contains(invoice_number));
        assert!(!body.contains(invoice_number));
    }
    Ok(())
}

#[laravel::test]
async fn invoice_title_foreign_key_survives_document_collision_and_reversal(_: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let category = category(firm.id, "honorarios_contratuais").await?;
    let member_id = member(firm.id, admin.id).await?;
    let manual_title = manual_receivable(firm.id, &admin, [category, client.id, member_id]).await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 50_000).await?;
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-01-01", false, None, None, admin.id).await?;
    let number = invoicing::emit(firm.id, draft, category, "2027-01-31", "2027-01-01", admin.id).await?;
    assert_eq!(number, "2027/000001");
    let invoice_title = query!("SELECT receivable_title_id FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert_ne!(invoice_title, manual_title);
    assert_eq!(
        finance::cancel_title(firm.id, invoice_title, "cancele pela fatura", admin.id)
            .await
            .unwrap_err()
            .status(),
        422
    );
    let direct_reason = laravel::crypt::encrypt_string("direto")?;
    assert!(query!("UPDATE finance_titles SET status='cancelado',cancellation_reason_encrypted={direct_reason} WHERE firm_id={firm.id} AND id={invoice_title}")
        .update().await.is_err(), "the title trigger must reject a standalone invoice-title cancellation");
    let settlement = settle_invoice_title(firm.id, &admin, member_id, invoice_title).await?;
    assert!(
        invoicing::cancel(firm.id, draft, "baixa ativa", admin.id)
            .await
            .is_err()
    );
    finance::undo_title_settlement(firm.id, settlement, member_id, admin.id, "2027-01-16").await?;
    invoicing::cancel(firm.id, draft, "baixa estornada", admin.id).await?;
    assert_titles_and_invoice_cancelled(firm.id, [invoice_title, manual_title, draft]).await?;
    Ok(())
}

async fn manual_receivable(firm_id: i64, admin: &User, ids: [i64; 3]) -> laravel::Result<i64> {
    Ok(finance::create_titles(
        firm_id,
        finance::NewTitle {
            kind: "receber",
            category_id: ids[0],
            default_account_id: None,
            contact_id: Some(ids[1]),
            legal_case_id: None,
            description: "Título manual",
            document_number: Some("2027/000001"),
            issued_on: "2027-01-01",
            due_on: "2027-02-01",
            competence_month: "2027-01-01",
            amount_cents: 5_000,
            installments: 1,
            created_by: ids[2],
            audit_user_id: admin.id,
        },
    )
    .await?[0])
}

/// Pays the whole invoice title and returns the settlement id.
async fn settle_invoice_title(firm_id: i64, admin: &User, member_id: i64, invoice_title: i64) -> laravel::Result<i64> {
    let net = query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm_id} AND id={invoice_title}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let account = finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta de teste",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-01-01",
            audit_user_id: admin.id,
        },
    )
    .await?;
    let settlement_entry = finance::settle_title(
        firm_id,
        invoice_title,
        finance::NewSettlement {
            account_id: account,
            principal_cents: net,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-01-15",
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let settlement =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm_id} AND entry_id={settlement_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    Ok(settlement)
}

async fn assert_titles_and_invoice_cancelled(firm_id: i64, ids: [i64; 3]) -> laravel::Result<()> {
    let [invoice_title, manual_title, draft] = ids;
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm_id} AND id={invoice_title}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelado")
    );
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm_id} AND id={manual_title}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm_id} AND id={draft}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancelada")
    );
    Ok(())
}
