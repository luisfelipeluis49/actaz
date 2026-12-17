use super::*;

#[laravel::test]
async fn client_view_exposes_nonblocking_simples_public_payer_and_rpa_notices(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    query!("UPDATE contacts SET is_company=true WHERE firm_id={firm.id} AND id={client.id}")
        .update()
        .await?;
    query!("UPDATE firms SET tax_regime='simples_nacional' WHERE id={firm.id}")
        .update()
        .await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let draft = invoicing::create_draft(firm.id, client.id, &[entry], "2027-06-01", true, None, None, admin.id).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    invoicing::emit(firm.id, draft, category, "2027-06-30", "2027-06-01", admin.id).await?;
    let simples_view = app
        .get(format!("/erp/financeiro/faturamento/{draft}/cliente"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(simples_view.prop("invoice.status").unwrap(), "emitida");
    assert_eq!(simples_view.prop("invoice.public_body_payer").unwrap(), true);
    assert_eq!(simples_view.prop("invoice.simples_nacional").unwrap(), true);
    assert!(simples_view.prop("invoice.nsfe_number").unwrap().is_null());
    assert_eq!(simples_view.prop("invoice.irrf_cents").unwrap(), "0");
    assert_eq!(simples_view.prop("invoice.csrf_cents").unwrap(), "0");

    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}")
        .update()
        .await?;
    let second_entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let rpa_draft = invoicing::create_draft(
        firm.id,
        client.id,
        &[second_entry],
        "2027-06-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    invoicing::emit(firm.id, rpa_draft, category, "2027-06-30", "2027-06-02", admin.id).await?;
    let rpa_view = app
        .get(format!("/erp/financeiro/faturamento/{rpa_draft}/cliente"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(rpa_view.prop("invoice.autonomous").unwrap(), true);
    assert_eq!(rpa_view.prop("invoice.status").unwrap(), "emitida");
    assert_eq!(rpa_view.prop("invoice.irrf_cents").unwrap(), "0");
    assert_eq!(rpa_view.prop("invoice.csrf_cents").unwrap(), "0");
    Ok(())
}

#[laravel::test]
async fn concurrent_emissions_receive_gapless_firm_year_numbers(_: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let first_entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let second_entry = approved_entry(firm.id, admin.id, case.id, 10_000).await?;
    let first = invoicing::create_draft(
        firm.id,
        client.id,
        &[first_entry],
        "2027-03-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let second = invoicing::create_draft(
        firm.id,
        client.id,
        &[second_entry],
        "2027-03-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let (first_result, second_result) = tokio::join!(
        invoicing::emit(firm.id, first, category, "2027-03-31", "2027-03-01", admin.id),
        invoicing::emit(firm.id, second, category, "2027-03-31", "2027-03-01", admin.id),
    );
    let mut numbers = [first_result?, second_result?];
    numbers.sort();
    assert_eq!(numbers, ["2027/000001", "2027/000002"]);
    Ok(())
}

#[laravel::test]
async fn csrf_waiver_accumulates_across_emitted_invoices_in_the_same_month(_: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    query!("UPDATE contacts SET is_company=true WHERE firm_id={firm.id} AND id={client.id}")
        .update()
        .await?;
    query!("UPDATE firms SET tax_regime='lucro_real' WHERE id={firm.id}")
        .update()
        .await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let mut invoice_ids = Vec::new();
    for _ in 0..2 {
        let entry = approved_entry(firm.id, admin.id, case.id, 15_000).await?;
        let draft =
            invoicing::create_draft(firm.id, client.id, &[entry], "2027-03-01", false, None, None, admin.id).await?;
        invoicing::emit(firm.id, draft, category, "2027-03-31", "2027-03-01", admin.id).await?;
        invoice_ids.push(draft);
    }
    let first_invoice = invoice_ids[0];
    let second_invoice = invoice_ids[1];
    let taxes = query!("SELECT csrf_cumulative_cents,csrf_cents,irrf_cents,net_cents FROM invoices WHERE firm_id={firm.id} AND id={first_invoice}")
        .select_one_as::<(i64,i64,i64,i64)>().await?.unwrap();
    assert_eq!(taxes, (698, 0, 0, 15_000));
    let taxes = query!("SELECT csrf_cumulative_cents,csrf_cents,irrf_cents,net_cents FROM invoices WHERE firm_id={firm.id} AND id={second_invoice}")
        .select_one_as::<(i64,i64,i64,i64)>().await?.unwrap();
    assert_eq!(taxes, (1_395, 1_395, 0, 13_605));
    Ok(())
}

#[laravel::test]
async fn invoices_with_active_settlements_cannot_be_cancelled(_: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 50_000).await?;
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-03-01", false, None, None, admin.id).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let number = invoicing::emit(firm.id, draft, category, "2027-03-31", "2027-03-01", admin.id).await?;
    let title_id = title_id_for_number(firm.id, &number).await?;
    let account_id = finance::create_account(
        firm.id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta de teste",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-03-01",
            audit_user_id: admin.id,
        },
    )
    .await?;
    let membership_id = query!("SELECT id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 50_000,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-15",
            created_by: membership_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert!(
        invoicing::cancel(firm.id, draft, "Há baixa ativa", admin.id)
            .await
            .is_err()
    );
    assert_eq!(
        query!("SELECT status FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("emitida")
    );
    assert_eq!(
        query!("SELECT status FROM time_entries WHERE firm_id={firm.id} AND id={entry}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("faturado")
    );
    Ok(())
}

#[laravel::test]
async fn invoice_csv_escapes_formula_prefixes_in_client_names(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, case) = setup().await?;
    let client =
        create!(Contact::factory() { firm_id: firm.id, contact_type: "client", status: "active", name: "=1+1" })
            .await?;
    query!("UPDATE legal_cases SET contact_id={client.id} WHERE firm_id={firm.id} AND id={case.id}")
        .update()
        .await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 50_000).await?;
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-06-01", false, None, None, admin.id).await?;
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    invoicing::emit(firm.id, draft, category, "2027-06-30", "2027-06-01", admin.id).await?;
    let response = app.get("/erp/financeiro/faturamento.csv").acting_as(&admin).await;
    response.assert_ok().assert_download("faturas.csv");
    assert!(response.text().contains("\"'=1+1\""));
    Ok(())
}

#[laravel::test]
async fn queue_includes_only_approved_billable_entries_linked_to_client_cases(_: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let valid_for_client = approved_entry(firm.id, admin.id, case.id, 30_000).await?;
    let non_billable =
        approved_entry_with_snapshot(firm.id, admin.id, case.id, 35_000, "associado_senior", false).await?;
    let other_client = create!(Contact::factory() { firm_id: firm.id, contact_type: "client", status: "active", name: "Outro cliente" }).await?;
    let other_case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(other_client.id), responsible_user_id: Some(admin.id) }).await?;
    let valid_for_other_client = approved_entry(firm.id, admin.id, other_case.id, 40_000).await?;
    let membership_id = query!("SELECT id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let draft_description = timesheets::encrypt_description("Ainda não aprovada")?;
    let draft = query!(
        "INSERT INTO time_entries (firm_id,membership_id,legal_case_id,worked_on,minutes,description,status)
        VALUES ({firm.id},{membership_id},{case.id},'2027-02-01',30,{draft_description},'rascunho') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let queue = invoicing::queue(firm.id).await?;
    let ids = queue.iter().map(|row| row.time_entry_id).collect::<Vec<_>>();
    assert_eq!(ids, vec![valid_for_client, valid_for_other_client]);
    assert!(!ids.contains(&non_billable));
    assert!(!ids.contains(&draft));
    assert_eq!(
        queue
            .iter()
            .find(|row| row.time_entry_id == valid_for_client)
            .unwrap()
            .client_id,
        client.id
    );
    assert_eq!(
        queue
            .iter()
            .find(|row| row.time_entry_id == valid_for_other_client)
            .unwrap()
            .client_id,
        other_client.id
    );
    Ok(())
}

#[laravel::test]
async fn inaccessible_sealed_queue_entries_are_aggregated_as_restricted(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    grant_finance_permission(firm.id, collaborator.id, "finance.view").await?;
    grant_finance_permission(firm.id, collaborator.id, "finance.manage").await?;
    let mut sealed_case = LegalCase::find_or_fail(case.id).await?;
    sealed_case.seal(admin.id).await?;
    let entry = approved_entry(firm.id, admin.id, sealed_case.id, 32_500).await?;
    let response = app
        .get("/erp/financeiro/faturamento")
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(response.prop("queue").unwrap().as_array().unwrap().len(), 0);
    let restricted = response.prop("restricted.0").unwrap();
    assert_eq!(restricted["client_id"], client.id);
    assert_eq!(restricted["client_name"], client.name);
    assert_eq!(restricted["case_label"], "Processo restrito");
    assert_eq!(restricted["count"], 1);
    assert_eq!(restricted["amount_cents"], "32500");
    assert!(restricted.get("legal_case_id").is_none());
    let category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-03-01", false, None, None, admin.id).await?;
    invoicing::emit(firm.id, draft, category, "2027-03-31", "2027-03-01", admin.id).await?;
    let client_view = app
        .get(format!("/erp/financeiro/faturamento/{draft}/cliente"))
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(client_view.prop("items.0.case_label").unwrap(), "Processo restrito");
    assert!(client_view.prop("items.0.minutes").unwrap().is_null());
    assert!(client_view.prop("items.0.amount_cents").unwrap().is_null());
    assert!(client_view.prop("items.0.member_name").is_none());
    Ok(())
}

#[laravel::test]
async fn finance_authorization_hides_routes_and_limits_mutations_to_managers_and_admins(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let supervised = User::query()
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    app.get("/erp/financeiro/faturamento")
        .acting_as(&collaborator)
        .await
        .assert_status(403);
    grant_finance_permission(firm.id, supervised.id, "finance.view").await?;
    app.get("/erp/financeiro/faturamento")
        .acting_as(&supervised)
        .await
        .assert_ok()
        .assert_inertia();
    let entry = approved_entry(firm.id, admin.id, case.id, 50_000).await?;
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-03-01", false, None, None, admin.id).await?;
    app.post("/erp/financeiro/faturamento")
        .acting_as(&supervised)
        .json(json!({"client_id":client.id,"time_entry_ids":[entry],"competence_month":"2027-03-01"}))
        .await
        .assert_status(403);
    grant_finance_permission(firm.id, supervised.id, "finance.manage").await?;
    app.post(format!("/erp/financeiro/faturamento/{draft}/itens/manuais"))
        .acting_as(&supervised)
        .json(json!({"description":"Item administrativo","amount_brl":"10,00"}))
        .await
        .assert_status(403);
    Ok(())
}

#[laravel::test]
async fn iss_settings_store_basis_points_and_audit_only_the_setting_kind(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = setup().await?;
    app.patch("/erp/financeiro/faturamento/configuracoes")
        .acting_as(&admin)
        .json(json!({"iss_retention_percent":"5.25","iss_fixo":true}))
        .await
        .assert_redirect();
    assert_eq!(
        query!("SELECT iss_retention_bps,iss_fixo FROM firms WHERE id={firm.id}")
            .select_one_as::<(i32, bool)>()
            .await?
            .unwrap(),
        (525, true)
    );
    assert_eq!(
        query!("SELECT subject_type,metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.invoice.iss_settings_updated'")
            .select_one_as::<(String,serde_json::Value)>().await?.unwrap(),
        ("Firm".to_owned(),json!({"kind":"iss_retention"}))
    );
    app.patch("/erp/financeiro/faturamento/configuracoes")
        .acting_as(&admin)
        .json(json!({"iss_retention_percent":"100.01","iss_fixo":false}))
        .await
        .assert_status(422);
    Ok(())
}
