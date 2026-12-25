use super::*;

#[laravel::test]
async fn a_deadline_from_a_publication_runs_the_engine_from_the_availability_date(
    app: Application,
) -> laravel::Result<()> {
    let w = world().await?;
    let (case, publication) = seed_unlinked_publication(&w).await?;
    file_deadline_for(&app, &w, &publication).await;

    assert_engine_dates(&app, &w, &case).await;
    let deadline = assert_deadline_linked(&app, &w, &case, &publication).await?;

    app.get(path(&publication))
        .acting_as(&w.admin_a)
        .await
        .assert_inertia()
        .has_count("deadlines", 1)
        .equals("deadlines.0.id", deadline.id);

    Ok(())
}

/// A case with no CNJ number, so no court: the dates rely on the national calendar only, independent of the
/// per-court calendars of #25.
async fn seed_unlinked_publication(w: &World) -> laravel::Result<(LegalCase, Publication)> {
    let case = create!(LegalCase::factory() {
        firm_id: w.firm_a.id,
        title: "Consulta pré-processual",
    })
    .await?;
    let publication = create!(Publication::factory() {
        firm_id: w.firm_a.id,
        source_id: "900000007",
        availability_date: date(2026, 9, 4),
        legal_case_id: Some(case.id),
        match_reason: Some("manual".to_string()),
        status: "matched",
    })
    .await?;
    Ok((case, publication))
}

async fn file_deadline_for(app: &Application, w: &World, publication: &Publication) {
    let mut form = deadline_form();
    form.push(("assignee_id", w.admin_a.id.to_string()));

    app.post(format!("{}/prazos", path(publication)))
        .acting_as(&w.admin_a)
        .form(form)
        .await
        .assert_redirect();
}

/// Availability Fri 04/09/2026, Mon 07/09 holiday → publication Tue 08/09 → 15 business days → Tue 29/09/2026
/// (Art. 219, Art. 224 §§2º-3º CPC). Soft target: 2 business days before → Fri 25/09/2026.
async fn assert_engine_dates(app: &Application, w: &World, case: &LegalCase) {
    app.assert_database_has(
        "deadlines",
        json!({
            "firm_id": w.firm_a.id,
            "legal_case_id": case.id,
            "title": "Manifestação",
            "trigger_kind": "availability",
            "trigger_date": "2026-09-04",
            "availability_date": "2026-09-04",
            "publication_date": "2026-09-08",
            "fatal_deadline": "2026-09-29",
            "soft_deadline": "2026-09-25",
        }),
    )
    .await;
}

/// The deadline is linked to the publication, which is processed and logged. Returns the deadline.
async fn assert_deadline_linked(
    app: &Application,
    w: &World,
    case: &LegalCase,
    publication: &Publication,
) -> laravel::Result<Deadline> {
    let deadline = Deadline::query()
        .filter(Deadline::legal_case_id.eq(case.id))
        .first()
        .await?
        .expect("deadline");
    // Neither the publication nor the case has a number: the tribunal that published is the court (#519).
    assert_eq!(deadline.court_ref.as_deref(), Some("8.26"));
    let link = PublicationDeadline::query()
        .filter(PublicationDeadline::publication_id.eq(publication.id))
        .first()
        .await?
        .expect("link");
    assert_eq!(link.deadline_id, deadline.id);
    assert_eq!(link.created_by_id, Some(w.admin_a.id));
    assert_eq!(Publication::find_or_fail(publication.id).await?.status, "processed");
    app.assert_database_has("activity_log", json!({ "action": "deadline.created" }))
        .await;
    app.assert_database_has(
        "activity_log",
        json!({ "action": "publication.deadline_created", "subject_id": publication.id }),
    )
    .await;
    Ok(deadline)
}

#[laravel::test]
async fn deadlines_need_a_linked_active_publication(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    app.post(format!("{}/prazos", path(&w.unmatched_a)))
        .acting_as(&w.admin_a)
        .form(deadline_form())
        .await
        .assert_invalid_messages(&[("legal_case_id", "Vincule a publicação a um processo")]);

    let cancelled = create!(Publication::factory() {
        firm_id: w.firm_a.id,
        source_id: "900000006",
        legal_case_id: Some(w.case_a.id),
        status: "matched",
        source_active: false,
        cancelled_on: Some(date(2026, 12, 2)),
    })
    .await?;
    app.post(format!("{}/prazos", path(&cancelled)))
        .acting_as(&w.admin_a)
        .form(deadline_form())
        .await
        .assert_invalid_messages(&[("title", "cancelada na fonte")]);

    app.post(format!("{}/prazos", path(&w.matched_a)))
        .acting_as(&w.admin_a)
        .form([("title", ""), ("kind", "procedural"), ("unit", "business_days")])
        .await
        .assert_invalid_messages(&[
            ("title", "Informe o título do prazo."),
            ("length", "Informe a duração do prazo."),
        ]);

    assert_eq!(Deadline::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn viewers_cannot_triage(app: Application) -> laravel::Result<()> {
    let w = world().await?;

    app.post(format!("{}/descarte", path(&w.unmatched_a)))
        .acting_as(&w.collaborator_a)
        .form([("reason", "teste")])
        .await
        .assert_forbidden();
    app.post(format!("{}/processo", path(&w.unmatched_a)))
        .acting_as(&w.collaborator_a)
        .form([("legal_case_id", w.case_a.id.to_string())])
        .await
        .assert_forbidden();
    app.post(format!("{}/prazos", path(&w.matched_a)))
        .acting_as(&w.collaborator_a)
        .form(deadline_form())
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn the_inbox_works_for_a_firm_without_cases(app: Application) -> laravel::Result<()> {
    let (admin, publication) = seed_firm_without_cases().await?;

    app.get("/erp/juridico/publicacoes")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("publications.data", 1)
        .equals("publications.data.0.id", publication.id);
    app.get(path(&publication)).acting_as(&admin).await.assert_ok();

    Ok(())
}

/// A new firm with an administrator and one publication. The OAB numbers are registered but no cases exist yet, so
/// every publication arrives unmatched.
async fn seed_firm_without_cases() -> laravel::Result<(User, Publication)> {
    let firm = create!(Firm::factory() {
        name: "Escritório Novo",
        slug: "escritorio-novo",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let admin = create!(User::factory() {
        name: "Admin Novo",
        email: "admin@novo.com.br",
    })
    .await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: admin.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    let publication = create!(Publication::factory() {
        firm_id: firm.id,
        source_id: "900000010",
        match_reason: Some("oab".to_string()),
    })
    .await?;
    Ok((admin, publication))
}
