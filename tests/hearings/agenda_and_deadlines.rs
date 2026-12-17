use super::*;

// --- Agenda integration ------------------------------------------------------------------------------------------

#[laravel::test]
async fn hearings_and_examinations_appear_on_the_agenda_week_and_list_views(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let hearing = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        responsible_user_id: Some(fx.collaborator_a.id),
        // 23:30 in São Paulo on Thu 03/12/2026.
        starts_at: instant("2026-12-04T02:30:00Z"),
    })
    .await?;
    let cancelled = create!(Hearing::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        starts_at: instant("2026-12-02T13:00:00Z"),
        status: "cancelled",
    })
    .await?;
    let examination = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        examination_at: Some(instant("2026-12-01T17:00:00Z")),
        report_due_on: Some(date("2026-12-05")),
    })
    .await?;
    let concluded = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        report_due_on: Some(date("2026-12-05")),
        status: "concluded",
    })
    .await?;

    app.get("/erp/juridico/agenda?view=week&week=2026-12-03")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| {
            let hearing_ok = items.iter().any(|i| {
                i["kind"] == "hearing"
                    && i["id"] == hearing.id
                    && i["date"] == "2026-12-03"
                    && i["start_time"] == "23:30"
                    && i["title"] == "Audiência de conciliação/mediação"
                    && i["case_title"] == "Ação de indenização"
            });
            let exam_dates: Vec<(&str, &str)> = items
                .iter()
                .filter(|i| i["kind"] == "expert_examination" && i["id"] == examination.id)
                .map(|i| {
                    (
                        i["examination_event"].as_str().unwrap_or(""),
                        i["date"].as_str().unwrap_or(""),
                    )
                })
                .collect();
            hearing_ok
                && exam_dates == vec![("examination", "2026-12-01"), ("report_due", "2026-12-05")]
                && !ids_of(&items, "hearing").contains(&cancelled.id)
                && !ids_of(&items, "expert_examination").contains(&concluded.id)
        });

    app.get("/erp/juridico/agenda?view=list&from=2026-12-01&to=2026-12-07")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| {
            let dates: Vec<&str> = items.iter().map(|i| i["date"].as_str().unwrap_or("")).collect();
            dates.windows(2).all(|w| w[0] <= w[1])
                && ids_of(&items, "hearing") == vec![hearing.id]
                && ids_of(&items, "expert_examination") == vec![examination.id, examination.id]
        });

    // "Minhas tarefas" filters by the responsible member; other areas never show case events.
    app.get("/erp/juridico/agenda?view=list&from=2026-12-01&to=2026-12-07&assignee=me")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| {
            ids_of(&items, "hearing") == vec![hearing.id] && ids_of(&items, "expert_examination").is_empty()
        });
    app.get("/erp/crm/agenda?view=list&from=2026-12-01&to=2026-12-07")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| {
            ids_of(&items, "hearing").is_empty() && ids_of(&items, "expert_examination").is_empty()
        });

    let no_cases = member_with_permissions(&fx.firm_a, &["agenda.view"]).await?;
    app.get("/erp/juridico/agenda?view=list&from=2026-12-01&to=2026-12-07")
        .acting_as(&no_cases)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| {
            ids_of(&items, "hearing").is_empty() && ids_of(&items, "expert_examination").is_empty()
        });

    Ok(())
}

// --- Derived deadlines -------------------------------------------------------------------------------------------

#[laravel::test]
async fn art_465_deadline_is_created_through_the_engine(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let examination = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        appointment_order_date: Some(date("2026-09-01")),
    })
    .await?;

    let mut form = derived_deadline_form("art_465_1", "2026-09-04");
    form.push(("assignee_id", fx.collaborator_a.id.to_string()));
    app.post(format!("/erp/juridico/pericias/{}/prazos", examination.id))
        .acting_as(&fx.admin_a)
        .form(form)
        .await
        .assert_redirect();

    // Art. 465 §1º CPC: 15 days from the intimation of the appointment order, counted in business days
    // (Art. 219). The intimation was made available on Fri 04/09/2026; Mon 07/09 is a national holiday
    // (Lei 662/1949), so publication is Tue 08/09 (Art. 224 §2º) and the 15th business day is Tue 29/09/2026.
    // The internal target is 2 business days earlier, Fri 25/09/2026. Same scenario as tests/deadlines.rs.
    let deadline = Deadline::query()
        .filter(Deadline::legal_case_id.eq(fx.case_a.id))
        .first()
        .await?
        .expect("derived deadline stored");
    assert_eq!(deadline.firm_id, fx.firm_a.id);
    assert_eq!(deadline.kind, "procedural");
    assert_eq!(deadline.title, "Quesitos e assistente técnico (Art. 465 §1º CPC)");
    assert_eq!(deadline.length, Some(15));
    assert_eq!(deadline.trigger_date, Some(date("2026-09-04")));
    assert_eq!(deadline.publication_date, Some(date("2026-09-08")));
    assert_eq!(deadline.fatal_deadline, date("2026-09-29"));
    assert_eq!(deadline.soft_deadline, date("2026-09-25"));
    assert_eq!(deadline.court_ref.as_deref(), Some("8.26"));
    assert_eq!(deadline.assignee_id, Some(fx.collaborator_a.id));
    let calculation = deadline.calculation.expect("calculation stored");
    assert_eq!(calculation["rule_version"], app::support::deadlines::RULE_VERSION);
    assert!(calculation["trail"].as_array().is_some_and(|t| !t.is_empty()));

    app.assert_database_has(
        "activity_log",
        json!({ "action": "deadline.created", "subject_id": deadline.id }),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({
            "action": "expert_examination.deadline_created",
            "subject_id": examination.id,
            "metadata": {
                "legal_case_id": fx.case_a.id,
                "deadline_id": deadline.id,
                "rule": "art_465_1",
                "legal_basis": "Art. 465 §1º CPC",
            },
        }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn art_477_deadline_supports_doubling_and_keeps_its_citation(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let examination = create!(ExpertExamination::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: fx.case_a.id,
        status: "report_filed",
    })
    .await?;

    // Art. 477 §1º CPC: 15 days to comment on the report, doubled for the Fazenda Pública (Art. 183) when the user
    // chooses it. Published Mon 02/03/2026, 30 business days. The case is at TJSP (8.26), whose seeded calendar
    // (#25, Provimento CSM nº 2.813/2025) skips Quinta-feira Santa 02/04 and Sexta-feira da Paixão 03/04, so the
    // fatal date is Wed 15/04/2026 (13/04/2026 on the national calendar alone).
    app.post(format!("/erp/juridico/pericias/{}/prazos", examination.id))
        .acting_as(&fx.admin_a)
        .form([
            ("rule", "art_477_1".to_string()),
            ("title", "Manifestação sobre o laudo — Art. 477 §1º CPC".to_string()),
            ("trigger_kind", "publication".to_string()),
            ("trigger_date", "2026-03-02".to_string()),
            ("doubled_reason", "public_treasury".to_string()),
            ("soft_offset_days", "0".to_string()),
        ])
        .await
        .assert_redirect();

    let deadline = Deadline::query()
        .filter(Deadline::legal_case_id.eq(fx.case_a.id))
        .first()
        .await?
        .expect("derived deadline stored");
    assert_eq!(deadline.title, "Manifestação sobre o laudo — Art. 477 §1º CPC");
    assert_eq!(deadline.length, Some(15));
    assert_eq!(deadline.fatal_deadline, date("2026-04-15"));

    app.post(format!("/erp/juridico/pericias/{}/prazos", examination.id))
        .acting_as(&fx.admin_a)
        .form([("rule", "art_999".to_string()), ("soft_offset_days", "2".to_string())])
        .await
        .assert_invalid_messages(&[
            ("rule", "Selecione um prazo válido"),
            ("title", "Informe o título do prazo"),
            ("trigger_kind", "Selecione o marco inicial"),
            ("trigger_date", "Informe a data da intimação"),
        ]);

    Ok(())
}

#[laravel::test]
async fn a_firm_without_cases_gets_an_empty_page(app: Application) -> laravel::Result<()> {
    seed().await?;
    let empty_firm = create!(Firm::factory() {
        name: "Escritório Novo",
        slug: "escritorio-novo",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("seeded profile");
    let admin = User::factory().create().await?;
    add_member(&empty_firm, &admin, admin_profile.id).await?;

    app.get("/erp/juridico/audiencias-pericias")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies("hearings", |rows: Vec<Value>| rows.is_empty())
        .satisfies("examinations", |rows: Vec<Value>| rows.is_empty())
        .satisfies("cases", |rows: Vec<Value>| rows.is_empty());

    Ok(())
}
