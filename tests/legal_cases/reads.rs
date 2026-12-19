use super::*;

#[laravel::test]
async fn guests_are_redirected_to_login(app: Application) -> laravel::Result<()> {
    app.get("/erp/juridico/processos").await.assert_redirect();

    Ok(())
}

#[laravel::test]
async fn index_lists_only_the_current_firms_cases(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Processo do Escritório A",
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_b.id,
        title: "Processo Sigiloso B",
    })
    .await?;

    app.get("/erp/juridico/processos")
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Cases/Index")
        .has_count("cases.data", 1)
        .equals("cases.data.0.title", "Processo do Escritório A")
        .equals("cases.total", 1);

    app.get("/erp/juridico/processos")
        .acting_as(&f.admin_b)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("cases.data", 1)
        .equals("cases.data.0.title", "Processo Sigiloso B");

    Ok(())
}

#[laravel::test]
async fn index_searches_by_cnj_number_title_and_client_name(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    seed_search_cases(&f).await?;

    assert_queries_find_their_cases(&app, &f).await;

    app.get("/erp/juridico/processos?q=1234567")
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("cases.data", 0);

    Ok(())
}

#[laravel::test]
async fn index_filters_by_status_type_area_and_responsible(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    seed_filter_cases(&f).await?;

    assert_filters_find_their_cases(&app, &f).await;

    app.get("/erp/juridico/processos?status=bogus")
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("cases.data", 3);

    Ok(())
}

#[laravel::test]
async fn viewing_cases_requires_the_view_permission(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let outsider = member_without_permissions(&f.firm_a).await?;
    let legal_case = create!(LegalCase::factory() { firm_id: f.firm_a.id }).await?;

    app.get("/erp/juridico/processos")
        .acting_as(&outsider)
        .await
        .assert_forbidden();
    app.get(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&outsider)
        .await
        .assert_forbidden();

    app.get(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&f.collaborator_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Cases/Show")
        .equals("can_manage", false);

    Ok(())
}

#[laravel::test]
async fn other_firms_cases_are_not_found(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let case_b = create!(LegalCase::factory() {
        firm_id: f.firm_b.id,
        title: "Processo Sigiloso B",
    })
    .await?;

    app.get(format!("/erp/juridico/cases/{}", case_b.id))
        .acting_as(&f.admin_a)
        .await
        .assert_not_found();
    app.get(format!("/erp/juridico/cases/{}/editar", case_b.id))
        .acting_as(&f.admin_a)
        .await
        .assert_not_found();
    app.put(format!("/erp/juridico/cases/{}", case_b.id))
        .acting_as(&f.admin_a)
        .form(judicial_form("Tentativa"))
        .await
        .assert_not_found();

    app.assert_database_has(
        "legal_cases",
        json!({ "id": case_b.id, "title": "Processo Sigiloso B" }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn dossier_shows_client_deadlines_tasks_and_timeline_of_the_case(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let legal_case = seed_dossier_case(&f).await?;
    record_creation_activity(&f, &legal_case).await?;

    assert_dossier_page(&app, &f, &legal_case).await;

    Ok(())
}

async fn seed_search_cases(f: &Fixture) -> laravel::Result<()> {
    let client = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Maria Cliente",
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Cobrança contratual",
        case_number: "1000123-35.2024.8.26.0100",
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Reclamação trabalhista",
        contact_id: client.id,
    })
    .await?;
    let other_client = create!(Contact::factory() {
        firm_id: f.firm_b.id,
        name: "Maria Outra Firma",
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_b.id,
        title: "Cobrança da firma B",
        contact_id: other_client.id,
        case_number: "1234567-33.2019.8.26.0053",
    })
    .await?;
    Ok(())
}

async fn assert_queries_find_their_cases(app: &Application, f: &Fixture) {
    for (query, expected) in [
        ("1000123-35", "Cobrança contratual"),
        ("10001233520248260100", "Cobrança contratual"),
        ("trabalhista", "Reclamação trabalhista"),
        ("maria", "Reclamação trabalhista"),
    ] {
        app.get(format!("/erp/juridico/processos?q={query}"))
            .acting_as(&f.admin_a)
            .await
            .assert_ok()
            .assert_inertia()
            .has_count("cases.data", 1)
            .equals("cases.data.0.title", expected);
    }
}

async fn seed_filter_cases(f: &Fixture) -> laravel::Result<()> {
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Ativo judicial",
        practice_area: "direito-tributario",
        responsible_user_id: f.admin_a.id,
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Arquivado",
        status: "archived",
    })
    .await?;
    create!(LegalCase::factory().extrajudicial() {
        firm_id: f.firm_a.id,
        title: "Consultoria",
    })
    .await?;
    Ok(())
}

async fn assert_filters_find_their_cases(app: &Application, f: &Fixture) {
    for (query, expected) in [
        ("status=archived", "Arquivado"),
        ("case_type=extrajudicial", "Consultoria"),
        ("practice_area=direito-tributario", "Ativo judicial"),
        (&*format!("responsible_user_id={}", f.admin_a.id), "Ativo judicial"),
    ] {
        app.get(format!("/erp/juridico/processos?{query}"))
            .acting_as(&f.admin_a)
            .await
            .assert_ok()
            .assert_inertia()
            .has_count("cases.data", 1)
            .equals("cases.data.0.title", expected);
    }
}

async fn seed_dossier_case(f: &Fixture) -> laravel::Result<LegalCase> {
    let client = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Cliente Dossiê",
    })
    .await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        contact_id: client.id,
        responsible_user_id: f.admin_a.id,
        cause_value_cents: 150_000,
    })
    .await?;
    let other_case = create!(LegalCase::factory() { firm_id: f.firm_a.id }).await?;
    create!(Deadline::factory() {
        firm_id: f.firm_a.id,
        legal_case_id: legal_case.id,
        title: "Contestação",
    })
    .await?;
    create!(Deadline::factory() {
        firm_id: f.firm_a.id,
        legal_case_id: other_case.id,
        title: "Prazo de outro processo",
    })
    .await?;
    create!(Task::factory() {
        firm_id: f.firm_a.id,
        legal_case_id: legal_case.id,
        title: "Juntar procuração",
    })
    .await?;
    Ok(legal_case)
}

async fn record_creation_activity(f: &Fixture, legal_case: &LegalCase) -> laravel::Result<()> {
    app::models::record_activity(
        Some(f.firm_a.id),
        Some(f.admin_a.id),
        "legal_case.created",
        Some("LegalCase"),
        Some(legal_case.id),
        json!({}),
    )
    .await?;
    Ok(())
}

async fn assert_dossier_page(app: &Application, f: &Fixture, legal_case: &LegalCase) {
    app.get(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Cases/Show")
        .equals("legal_case.id", legal_case.id)
        .equals("legal_case.cause_value_cents", 150_000)
        .equals("client.name", "Cliente Dossiê")
        .equals("responsible.name", f.admin_a.name.clone())
        .has_count("deadlines", 1)
        .equals("deadlines.0.title", "Contestação")
        .has_count("tasks", 1)
        .equals("tasks.0.title", "Juntar procuração")
        .has_count("activity", 1)
        .equals("activity.0.action", "legal_case.created")
        .equals("can_manage", true)
        .equals("legal_case.is_sealed", false);
}
