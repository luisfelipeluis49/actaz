use super::*;

struct ForeignRecords {
    foreign_hearing: Hearing,
    foreign_examination: ExpertExamination,
    own_hearing: Hearing,
}

struct PeriodItems {
    conciliation: Hearing,
    instruction: Hearing,
    past: Hearing,
    examination: ExpertExamination,
    undated: ExpertExamination,
}

// --- Permissions and tenancy -------------------------------------------------------------------------------------

#[laravel::test]
async fn members_without_case_management_can_read_but_not_write(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let hearing = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
    })
    .await?;
    let examination = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
    })
    .await?;

    app.get("/erp/juridico/audiencias-pericias")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Hearings/Index")
        .equals("permissions.can_manage", false);

    assert_collaborator_cannot_write(&app, &fx, &hearing, &examination).await;

    let no_cases = member_with_permissions(&fx.firm_a, &["agenda.view"]).await?;
    app.get("/erp/juridico/audiencias-pericias")
        .acting_as(&no_cases)
        .await
        .assert_forbidden();

    app.get("/erp/juridico/audiencias-pericias").await.assert_redirect();

    Ok(())
}

#[laravel::test]
async fn another_firms_records_return_404_and_are_never_listed(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let records = seed_foreign_records(&fx).await?;

    assert_foreign_records_return_404(&app, &fx, &records).await;

    assert_foreign_references_are_rejected(&app, &fx).await;

    assert_firm_a_listings_hide_foreign(&app, &fx, &records).await;

    assert_firm_b_lists_only_own(&app, &fx, &records).await;

    Ok(())
}

// --- Pages -------------------------------------------------------------------------------------------------------

#[laravel::test]
async fn the_page_lists_upcoming_items_across_cases_with_filters(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let other_case = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;
    let items = seed_period_items(&fx, &other_case).await?;

    assert_period_listing(&app, &fx, &items).await;

    assert_period_filters(&app, &fx, &items, &other_case).await;

    Ok(())
}

#[laravel::test]
async fn the_case_dossier_shows_its_hearings_and_examinations(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let other_case = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;
    let hearing = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
    })
    .await?;
    create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: other_case.id,
    })
    .await?;
    let examination = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        fee_cents: Some(250_000),
    })
    .await?;

    assert_admin_sees_case_dossier(&app, &fx, &hearing, &examination).await;

    app.get(format!("/erp/juridico/cases/{}", fx.case_a.id))
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .equals("court_events.can_manage", false);

    Ok(())
}

async fn assert_collaborator_cannot_write(
    app: &Application,
    fx: &Fixture,
    hearing: &Hearing,
    examination: &ExpertExamination,
) {
    app.post("/erp/juridico/audiencias")
        .acting_as(&fx.collaborator_a)
        .form(hearing_form(fx.case_a.id))
        .await
        .assert_forbidden();
    app.put(format!("/erp/juridico/audiencias/{}", hearing.id))
        .acting_as(&fx.collaborator_a)
        .form(hearing_form(fx.case_a.id))
        .await
        .assert_forbidden();
    app.delete(format!("/erp/juridico/audiencias/{}", hearing.id))
        .acting_as(&fx.collaborator_a)
        .await
        .assert_forbidden();
    app.post("/erp/juridico/pericias")
        .acting_as(&fx.collaborator_a)
        .form(examination_form(fx.case_a.id))
        .await
        .assert_forbidden();
    app.delete(format!("/erp/juridico/pericias/{}", examination.id))
        .acting_as(&fx.collaborator_a)
        .await
        .assert_forbidden();
    app.post(format!("/erp/juridico/pericias/{}/prazos", examination.id))
        .acting_as(&fx.collaborator_a)
        .form(derived_deadline_form("art_465_1", "2026-09-04"))
        .await
        .assert_forbidden();
}

async fn seed_foreign_records(fx: &Fixture) -> laravel::Result<ForeignRecords> {
    let foreign_hearing = create!(Hearing::factory() {
        firm_id: fx.case_b.firm_id,
        legal_case_id: fx.case_b.id,
        starts_at: instant("2026-12-10T13:00:00Z"),
    })
    .await?;
    let foreign_examination = create!(ExpertExamination::factory() {
        firm_id: fx.case_b.firm_id,
        legal_case_id: fx.case_b.id,
        report_due_on: Some(date("2026-12-11")),
    })
    .await?;
    let own_hearing = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        starts_at: instant("2026-12-10T13:00:00Z"),
    })
    .await?;
    Ok(ForeignRecords {
        foreign_hearing,
        foreign_examination,
        own_hearing,
    })
}

async fn assert_foreign_records_return_404(app: &Application, fx: &Fixture, records: &ForeignRecords) {
    let foreign_hearing = &records.foreign_hearing;
    let foreign_examination = &records.foreign_examination;
    app.put(format!("/erp/juridico/audiencias/{}", foreign_hearing.id))
        .acting_as(&fx.admin_a)
        .form(hearing_form(fx.case_a.id))
        .await
        .assert_not_found();
    app.delete(format!("/erp/juridico/audiencias/{}", foreign_hearing.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_not_found();
    app.put(format!("/erp/juridico/pericias/{}", foreign_examination.id))
        .acting_as(&fx.admin_a)
        .form(examination_form(fx.case_a.id))
        .await
        .assert_not_found();
    app.delete(format!("/erp/juridico/pericias/{}", foreign_examination.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_not_found();
    app.post(format!("/erp/juridico/pericias/{}/prazos", foreign_examination.id))
        .acting_as(&fx.admin_a)
        .form(derived_deadline_form("art_465_1", "2026-09-04"))
        .await
        .assert_not_found();
}

async fn assert_foreign_references_are_rejected(app: &Application, fx: &Fixture) {
    app.post("/erp/juridico/audiencias")
        .acting_as(&fx.admin_a)
        .form(hearing_form(fx.case_b.id))
        .await
        .assert_invalid_messages(&[("legal_case_id", "Selecione um processo do escritório")]);
    app.post("/erp/juridico/pericias")
        .acting_as(&fx.admin_a)
        .form(examination_form(fx.case_b.id))
        .await
        .assert_invalid_messages(&[("legal_case_id", "Selecione um processo do escritório")]);

    let mut form = hearing_form(fx.case_a.id);
    form.push(("responsible_user_id", fx.admin_b.id.to_string()));
    app.post("/erp/juridico/audiencias")
        .acting_as(&fx.admin_a)
        .form(form)
        .await
        .assert_invalid_messages(&[("responsible_user_id", "Selecione um membro ativo do escritório")]);
}

async fn assert_firm_a_listings_hide_foreign(app: &Application, fx: &Fixture, records: &ForeignRecords) {
    let own_hearing = &records.own_hearing;
    app.get("/erp/juridico/audiencias-pericias?from=2026-12-01&to=2026-12-31")
        .acting_as(&fx.admin_a)
        .await
        .assert_inertia()
        .satisfies("hearings", |rows: Vec<Value>| {
            rows.len() == 1 && rows[0]["id"] == own_hearing.id
        })
        .satisfies("examinations", |rows: Vec<Value>| rows.is_empty())
        .satisfies("cases", |rows: Vec<Value>| rows.iter().all(|c| c["id"] != fx.case_b.id));

    app.get("/erp/juridico/agenda?view=list&from=2026-12-01&to=2026-12-31")
        .acting_as(&fx.admin_a)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| {
            ids_of(&items, "hearing") == vec![own_hearing.id] && ids_of(&items, "expert_examination").is_empty()
        });

    app.get(format!("/erp/juridico/cases/{}", fx.case_b.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_not_found();
}

async fn assert_firm_b_lists_only_own(app: &Application, fx: &Fixture, records: &ForeignRecords) {
    let foreign_hearing = &records.foreign_hearing;
    let foreign_examination = &records.foreign_examination;
    // Firm B sees its own records and never firm A's.
    app.get("/erp/juridico/audiencias-pericias?from=2026-12-01&to=2026-12-31")
        .acting_as(&fx.admin_b)
        .await
        .assert_inertia()
        .satisfies("hearings", |rows: Vec<Value>| {
            rows.len() == 1 && rows[0]["id"] == foreign_hearing.id
        })
        .satisfies("examinations", |rows: Vec<Value>| {
            rows.len() == 1 && rows[0]["id"] == foreign_examination.id
        });
}

async fn seed_period_items(fx: &Fixture, other_case: &LegalCase) -> laravel::Result<PeriodItems> {
    let conciliation = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        starts_at: instant("2026-12-10T13:00:00Z"),
    })
    .await?;
    let instruction = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: other_case.id,
        hearing_type: "instruction",
        starts_at: instant("2026-12-20T13:00:00Z"),
        status: "postponed",
    })
    .await?;
    let past = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        starts_at: instant("2026-11-01T13:00:00Z"),
    })
    .await?;
    let examination = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: other_case.id,
        report_due_on: Some(date("2026-12-18")),
    })
    .await?;
    let undated = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
    })
    .await?;
    Ok(PeriodItems {
        conciliation,
        instruction,
        past,
        examination,
        undated,
    })
}

async fn assert_period_listing(app: &Application, fx: &Fixture, items: &PeriodItems) {
    let conciliation = &items.conciliation;
    let instruction = &items.instruction;
    let past = &items.past;
    let examination = &items.examination;
    let undated = &items.undated;
    app.get("/erp/juridico/audiencias-pericias?from=2026-12-01&to=2026-12-31")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Hearings/Index")
        .equals("period.start", "2026-12-01")
        .satisfies("hearings", |rows: Vec<Value>| {
            let ids: Vec<i64> = rows.iter().filter_map(|r| r["id"].as_i64()).collect();
            ids == vec![conciliation.id, instruction.id]
                && !ids.contains(&past.id)
                && rows[0]["date"] == "2026-12-10"
                && rows[0]["start_time"] == "10:00"
                && rows[0]["case_title"] == "Ação de indenização"
        })
        .satisfies("examinations", |rows: Vec<Value>| {
            let ids: Vec<i64> = rows.iter().filter_map(|r| r["id"].as_i64()).collect();
            ids.contains(&examination.id) && ids.contains(&undated.id)
        });
}

async fn assert_period_filters(app: &Application, fx: &Fixture, items: &PeriodItems, other_case: &LegalCase) {
    let instruction = &items.instruction;
    app.get(format!(
        "/erp/juridico/audiencias-pericias?from=2026-12-01&to=2026-12-31&kind=hearing&legal_case_id={}",
        other_case.id
    ))
    .acting_as(&fx.collaborator_a)
    .await
    .assert_inertia()
    .satisfies("hearings", |rows: Vec<Value>| {
        rows.len() == 1 && rows[0]["id"] == instruction.id
    })
    .satisfies("examinations", |rows: Vec<Value>| rows.is_empty());

    app.get("/erp/juridico/audiencias-pericias?from=2026-12-01&to=2026-12-31&status=postponed")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .satisfies("hearings", |rows: Vec<Value>| {
            rows.len() == 1 && rows[0]["id"] == instruction.id
        });
}

async fn assert_admin_sees_case_dossier(
    app: &Application,
    fx: &Fixture,
    hearing: &Hearing,
    examination: &ExpertExamination,
) {
    app.get(format!("/erp/juridico/cases/{}", fx.case_a.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Cases/Show")
        .equals("court_events.can_manage", true)
        .equals("court_events.can_create_deadlines", true)
        .satisfies("court_events.hearings", |rows: Vec<Value>| {
            rows.len() == 1 && rows[0]["id"] == hearing.id
        })
        .satisfies("court_events.examinations", |rows: Vec<Value>| {
            rows.len() == 1 && rows[0]["id"] == examination.id && rows[0]["fee_cents"] == 250_000
        })
        .satisfies("court_events.derived_rules", |rules: Vec<Value>| {
            rules
                .iter()
                .any(|r| r["code"] == "art_465_1" && r["legal_basis"] == "Art. 465 §1º CPC")
                && rules
                    .iter()
                    .any(|r| r["code"] == "art_477_1" && r["legal_basis"] == "Art. 477 §1º CPC")
        });
}
