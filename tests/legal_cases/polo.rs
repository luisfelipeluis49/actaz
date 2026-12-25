use super::*;

#[laravel::test]
async fn create_and_update_case_with_client_polo_and_reject_invalid(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;

    app.get("/erp/juridico/processos/novo")
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("client_polos", json!(["ativo", "passivo", "terceiro"]));

    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(with(judicial_form("Polo inválido"), "client_polo", "autor"))
        .await
        .assert_invalid_messages(&[("client_polo", "polo válido")]);

    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(with(judicial_form("Caso Polo Ativo"), "client_polo", "ativo"))
        .await
        .assert_redirect();

    let created = LegalCase::query()
        .filter(LegalCase::title.eq("Caso Polo Ativo"))
        .first()
        .await?
        .expect("created case");
    assert_eq!(created.client_polo.as_deref(), Some("ativo"));

    assert_polo_update_and_activity(&app, &f, &created).await?;
    assert_blank_polo_normalizes_to_none(&app, &f).await?;
    Ok(())
}

async fn assert_polo_update_and_activity(app: &Application, f: &Fixture, created: &LegalCase) -> laravel::Result<()> {
    app.get(format!("/erp/juridico/cases/{}", created.id))
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("legal_case.client_polo", "ativo");

    app.put(format!("/erp/juridico/cases/{}", created.id))
        .acting_as(&f.admin_a)
        .form(with(judicial_form("Caso Polo Passivo"), "client_polo", "passivo"))
        .await
        .assert_redirect();

    let updated = LegalCase::find_or_fail(created.id).await?;
    assert_eq!(updated.client_polo.as_deref(), Some("passivo"));

    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("legal_case.updated") & ActivityLog::subject_id.eq(created.id))
        .first()
        .await?
        .expect("update log");
    let fields = log.metadata["fields"].as_array().expect("fields array");
    assert!(fields.iter().any(|v| v.as_str() == Some("client_polo")));
    assert!(!log.metadata.to_string().contains("passivo"));
    Ok(())
}

async fn assert_blank_polo_normalizes_to_none(app: &Application, f: &Fixture) -> laravel::Result<()> {
    let form = with(judicial_form("Extrajudicial Terceiro"), "case_type", "extrajudicial");
    let form = with(form, "subject", "Acordo extrajudicial");
    let form = with(form, "client_polo", "terceiro");
    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(form)
        .await
        .assert_redirect();
    let extra = LegalCase::query()
        .filter(LegalCase::title.eq("Extrajudicial Terceiro"))
        .first()
        .await?
        .expect("extrajudicial case");
    assert_eq!(extra.client_polo.as_deref(), Some("terceiro"));

    app.post("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .form(with(
            with(judicial_form("Sem Polo"), "client_polo", ""),
            "confirm_same_number",
            "1",
        ))
        .await
        .assert_redirect();
    let blank = LegalCase::query()
        .filter(LegalCase::title.eq("Sem Polo"))
        .first()
        .await?
        .expect("blank polo case");
    assert_eq!(blank.client_polo, None);
    Ok(())
}

#[laravel::test]
async fn index_filters_by_client_polo_and_isolates_tenants(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let case_b = seed_polo_filter_cases(&f).await?;

    app.get("/erp/juridico/processos?client_polo=passivo")
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("client_polos", json!(["ativo", "passivo", "terceiro"]))
        .equals("filters.client_polo", "passivo")
        .has_count("cases.data", 1)
        .equals("cases.data.0.title", "Caso Passivo A")
        .equals("cases.data.0.client_polo", "passivo");

    app.get("/erp/juridico/processos?client_polo=bogus")
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("cases.data", 2);

    app.get(format!("/erp/juridico/cases/{}", case_b.id))
        .acting_as(&f.admin_a)
        .await
        .assert_not_found();

    Ok(())
}

async fn seed_polo_filter_cases(f: &Fixture) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Caso Ativo A",
        client_polo: Some("ativo".to_owned()),
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Caso Passivo A",
        client_polo: Some("passivo".to_owned()),
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_b.id,
        title: "Caso Passivo B",
        client_polo: Some("passivo".to_owned()),
    })
    .await
}
