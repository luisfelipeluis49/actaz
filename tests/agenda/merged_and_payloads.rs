use super::*;

// --- Merged agenda items and case visibility ------------------------------------------------

struct MergedRows {
    task: Task,
    appointment: Appointment,
    deadline: Deadline,
    completed_deadline: Deadline,
}

async fn seed_merged_rows(fx: &Fixture) -> laravel::Result<MergedRows> {
    let case_a = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;
    let task = create!(Task::factory() {
        firm_id: fx.firm_a.id,
        area: "law",
        due_on: Some(date("2026-12-04")),
    })
    .await?;
    let appointment = create!(Appointment::factory() {
        firm_id: fx.firm_a.id,
        area: "law",
        starts_at: "2026-12-02T13:00:00Z".parse::<Timestamp>().expect("timestamp"),
        ends_at: "2026-12-02T14:00:00Z".parse::<Timestamp>().expect("timestamp"),
    })
    .await?;
    let deadline = create!(Deadline::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: case_a.id,
        soft_deadline: date("2026-12-01"),
        fatal_deadline: date("2026-12-03"),
    })
    .await?;
    let completed_deadline = create!(Deadline::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: case_a.id,
        soft_deadline: date("2026-12-01"),
        fatal_deadline: date("2026-12-03"),
        completed_at: Some(laravel::now().timestamp()),
    })
    .await?;
    Ok(MergedRows {
        task,
        appointment,
        deadline,
        completed_deadline,
    })
}

async fn assert_merged_law_list(app: &Application, fx: &Fixture, rows: &MergedRows) {
    app.get("/erp/juridico/agenda?view=list&from=2026-12-01&to=2026-12-07")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .equals("filters.view", "list")
        .satisfies("items", |items: Vec<Value>| {
            let kinds: Vec<(&str, &str)> = items
                .iter()
                .map(|i| (i["kind"].as_str().unwrap_or(""), i["date"].as_str().unwrap_or("")))
                .collect();
            let sorted = kinds.windows(2).all(|w| w[0].1 <= w[1].1);
            sorted
                && ids_of(&items, "task") == vec![rows.task.id]
                && ids_of(&items, "appointment") == vec![rows.appointment.id]
                && ids_of(&items, "deadline") == vec![rows.deadline.id, rows.deadline.id]
                && !ids_of(&items, "deadline").contains(&rows.completed_deadline.id)
                && items
                    .iter()
                    .any(|i| i["kind"] == "deadline" && i["deadline_date"] == "soft" && i["date"] == "2026-12-01")
                && items
                    .iter()
                    .any(|i| i["kind"] == "deadline" && i["deadline_date"] == "fatal" && i["date"] == "2026-12-03")
        });
}

#[laravel::test]
async fn the_agenda_merges_appointments_task_due_dates_and_deadline_dates(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let rows = seed_merged_rows(&fx).await?;
    assert_merged_law_list(&app, &fx, &rows).await;

    app.get("/erp/crm/agenda?view=list&from=2026-12-01&to=2026-12-07")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| items.is_empty());

    Ok(())
}

struct CaseAccessRows {
    no_cases: User,
    case_a: LegalCase,
    linked: Task,
    unlinked: Task,
}

async fn seed_case_access_rows(fx: &Fixture) -> laravel::Result<CaseAccessRows> {
    let no_cases = member_with_permissions(&fx.firm_a, &["agenda.view", "agenda.manage"]).await?;
    let case_a = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;
    let linked = create!(Task::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: Some(case_a.id),
        due_on: Some(date("2026-12-03")),
    })
    .await?;
    let unlinked = create!(Task::factory() {
        firm_id: fx.firm_a.id,
        due_on: Some(date("2026-12-03")),
    })
    .await?;
    create!(Deadline::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: case_a.id,
        soft_deadline: date("2026-12-02"),
        fatal_deadline: date("2026-12-03"),
    })
    .await?;
    Ok(CaseAccessRows {
        no_cases,
        case_a,
        linked,
        unlinked,
    })
}

async fn assert_case_items_hidden(app: &Application, rows: &CaseAccessRows) {
    app.get("/erp/juridico/agenda?view=list&from=2026-12-01&to=2026-12-07")
        .acting_as(&rows.no_cases)
        .await
        .assert_inertia()
        .equals("permissions.can_view_cases", false)
        .has_count("cases", 0)
        .satisfies("tasks", |tasks: Vec<Value>| {
            let ids: Vec<i64> = tasks.iter().map(|t| t["id"].as_i64().expect("id")).collect();
            ids.contains(&rows.unlinked.id) && !ids.contains(&rows.linked.id)
        })
        .satisfies("items", |items: Vec<Value>| {
            ids_of(&items, "deadline").is_empty() && ids_of(&items, "task") == vec![rows.unlinked.id]
        });
}

async fn assert_case_links_rejected(app: &Application, rows: &CaseAccessRows) {
    app.post("/erp/agenda/tasks")
        .acting_as(&rows.no_cases)
        .form([
            ("title", "Vincular processo".to_string()),
            ("area", "law".to_string()),
            ("priority", "normal".to_string()),
            ("legal_case_id", rows.case_a.id.to_string()),
        ])
        .await
        .assert_invalid(&["legal_case_id"]);

    app.patch(format!("/erp/agenda/tasks/{}/status", rows.linked.id))
        .acting_as(&rows.no_cases)
        .form([("status", "done".to_string())])
        .await
        .assert_not_found();

    app.patch(format!("/erp/agenda/tasks/{}/status", rows.unlinked.id))
        .acting_as(&rows.no_cases)
        .form([("status", "done".to_string())])
        .await
        .assert_redirect();
}

#[laravel::test]
async fn users_without_case_access_cannot_link_cases_or_see_case_linked_items(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let rows = seed_case_access_rows(&fx).await?;
    assert_case_items_hidden(&app, &rows).await;
    assert_case_links_rejected(&app, &rows).await;

    Ok(())
}

// --- Payloads exactly as the Inertia dialogs send them (JSON, string IDs, "" blanks) ---------

/// Posts the task dialog with blank optional fields and checks the stored defaults.
async fn create_blank_task_via_dialog(app: &Application, fx: &Fixture) -> laravel::Result<Task> {
    app.post("/erp/agenda/tasks")
        .acting_as(&fx.admin_a)
        .json(json!({
            "title": "Tarefa sem vínculos",
            "description": "",
            "area": "adm",
            "priority": "normal",
            "assignee_id": "",
            "due_on": "",
            "legal_case_id": "",
        }))
        .await
        .assert_redirect();

    let blank = Task::query()
        .filter(Task::title.eq("Tarefa sem vínculos"))
        .first()
        .await?
        .expect("task created");
    assert_eq!(blank.assignee_id, None);
    assert_eq!(blank.due_on, None);
    assert_eq!(blank.legal_case_id, None);
    assert_eq!(blank.description, None);
    Ok(blank)
}

async fn link_task_via_dialog(app: &Application, fx: &Fixture, task_id: i64, case_id: i64) -> laravel::Result<Task> {
    app.put(format!("/erp/agenda/tasks/{}", task_id))
        .acting_as(&fx.admin_a)
        .json(json!({
            "title": "Tarefa com vínculos",
            "description": "Detalhes",
            "area": "law",
            "priority": "high",
            "assignee_id": fx.collaborator_a.id.to_string(),
            "due_on": "2026-12-15",
            "legal_case_id": case_id.to_string(),
        }))
        .await
        .assert_redirect();

    let linked = Task::find_or_fail(task_id).await?;
    assert_eq!(linked.assignee_id, Some(fx.collaborator_a.id));
    assert_eq!(linked.legal_case_id, Some(case_id));
    assert_eq!(linked.due_on, Some(date("2026-12-15")));
    Ok(linked)
}

#[laravel::test]
async fn the_task_dialog_json_payload_is_accepted(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let case_a = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;

    let blank = create_blank_task_via_dialog(&app, &fx).await?;
    let linked = link_task_via_dialog(&app, &fx, blank.id, case_a.id).await?;

    app.patch(format!("/erp/agenda/tasks/{}/status", linked.id))
        .acting_as(&fx.admin_a)
        .json(json!({ "status": "in_progress" }))
        .await
        .assert_redirect();
    assert_eq!(Task::find_or_fail(linked.id).await?.status, "in_progress");

    Ok(())
}

/// Posts the appointment dialog with blank optional fields and checks the stored defaults.
async fn create_appointment_via_dialog(app: &Application, fx: &Fixture, case_id: i64) -> laravel::Result<Appointment> {
    app.post("/erp/agenda/appointments")
        .acting_as(&fx.admin_a)
        .json(json!({
            "title": "Reunião pelo diálogo",
            "area": "law",
            "starts_at": "2026-12-03T09:00",
            "ends_at": "2026-12-03T10:00",
            "all_day": false,
            "location": "",
            "responsible_user_id": fx.collaborator_a.id.to_string(),
            "legal_case_id": case_id.to_string(),
            "notes": "",
        }))
        .await
        .assert_redirect();

    let appointment = Appointment::query()
        .filter(Appointment::title.eq("Reunião pelo diálogo"))
        .first()
        .await?
        .expect("appointment created");
    assert_eq!(appointment.responsible_user_id, Some(fx.collaborator_a.id));
    assert_eq!(appointment.legal_case_id, Some(case_id));
    assert_eq!(appointment.location, None);
    assert!(!appointment.all_day);
    Ok(appointment)
}

async fn update_appointment_via_dialog(app: &Application, fx: &Fixture, appointment_id: i64) -> laravel::Result<()> {
    app.put(format!("/erp/agenda/appointments/{}", appointment_id))
        .acting_as(&fx.admin_a)
        .json(json!({
            "title": "Reunião pelo diálogo",
            "area": "law",
            "starts_at": "2026-12-03T09:00",
            "ends_at": "2026-12-03T10:00",
            "all_day": true,
            "location": "Sala 1",
            "responsible_user_id": "",
            "legal_case_id": "",
            "notes": "",
        }))
        .await
        .assert_redirect();

    let updated = Appointment::find_or_fail(appointment_id).await?;
    assert!(updated.all_day);
    assert_eq!(updated.responsible_user_id, None);
    assert_eq!(updated.legal_case_id, None);
    Ok(())
}

#[laravel::test]
async fn the_appointment_dialog_json_payload_is_accepted(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let case_a = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;

    let appointment = create_appointment_via_dialog(&app, &fx, case_a.id).await?;
    update_appointment_via_dialog(&app, &fx, appointment.id).await?;

    Ok(())
}

struct CaseStates {
    open_case: LegalCase,
    closed_case: LegalCase,
    archived_case: LegalCase,
    linked: Task,
}

async fn seed_case_states(fx: &Fixture) -> laravel::Result<CaseStates> {
    let open_case = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;
    let closed_case = create!(LegalCase::factory() {
        firm_id: fx.firm_a.id,
        status: "closed",
    })
    .await?;
    let archived_case = create!(LegalCase::factory() {
        firm_id: fx.firm_a.id,
        status: "archived",
    })
    .await?;
    let linked = create!(Task::factory() {
        firm_id: fx.firm_a.id,
        legal_case_id: Some(closed_case.id),
    })
    .await?;
    Ok(CaseStates {
        open_case,
        closed_case,
        archived_case,
        linked,
    })
}

#[laravel::test]
async fn closed_and_archived_cases_are_not_offered_for_new_links(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let states = seed_case_states(&fx).await?;

    let page = app
        .get("/erp/juridico/agenda")
        .acting_as(&fx.admin_a)
        .await
        .assert_inertia();
    let offered: Vec<i64> = page
        .prop("cases")
        .and_then(Value::as_array)
        .map(|cases| cases.iter().filter_map(|c| c["id"].as_i64()).collect())
        .unwrap_or_default();
    assert!(offered.contains(&states.open_case.id));
    assert!(!offered.contains(&states.closed_case.id));
    assert!(!offered.contains(&states.archived_case.id));

    let card = page
        .prop("tasks")
        .and_then(Value::as_array)
        .and_then(|tasks| tasks.iter().find(|t| t["id"] == states.linked.id).cloned())
        .expect("linked task listed");
    assert_eq!(card["case_title"], states.closed_case.title.as_str());

    Ok(())
}
