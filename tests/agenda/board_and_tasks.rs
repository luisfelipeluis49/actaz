use super::*;

// --- Board page -----------------------------------------------------------------------------

#[laravel::test]
async fn each_area_route_opens_the_shared_board_with_its_area_preselected(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;

    for (path, area) in [
        ("/erp/crm/agenda", "crm"),
        ("/erp/juridico/agenda", "law"),
        ("/erp/adm/agenda", "adm"),
    ] {
        app.get(path)
            .acting_as(&fx.collaborator_a)
            .await
            .assert_ok()
            .assert_inertia()
            .component("Erp/Agenda/Index")
            .equals("route_area", area)
            .equals("filters.area", area)
            .has("tasks")
            .has("items")
            .has("members");
    }

    app.get("/erp/crm/agenda?area=all")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .equals("route_area", "crm")
        .equals("filters.area", "all");

    Ok(())
}

#[laravel::test]
async fn the_board_requires_agenda_view(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let outsider = member_with_permissions(&fx.firm_a, &["crm.contacts.view"]).await?;

    app.get("/erp/juridico/agenda")
        .acting_as(&outsider)
        .await
        .assert_forbidden();

    app.get("/erp/juridico/agenda").await.assert_redirect();

    Ok(())
}

struct BoardRows {
    case_a: LegalCase,
    law_mine: Task,
    law_admin: Task,
    crm_task: Task,
    other_firm: Task,
}

async fn seed_board_rows(fx: &Fixture) -> laravel::Result<BoardRows> {
    let case_a = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;

    let law_mine = create!(Task::factory() {
        firm_id: fx.firm_a.id,
        area: "law",
        assignee_id: Some(fx.collaborator_a.id),
        due_on: Some(date("2026-12-10")),
        legal_case_id: Some(case_a.id),
    })
    .await?;
    let law_admin = create!(Task::factory() {
        firm_id: fx.firm_a.id,
        area: "law",
        assignee_id: Some(fx.admin_a.id),
        due_on: Some(date("2027-02-01")),
    })
    .await?;
    let crm_task = create!(Task::factory() {
        firm_id: fx.firm_a.id,
        area: "crm",
    })
    .await?;
    let other_firm = create!(Task::factory() {
        firm_id: fx.firm_b.id,
        area: "law",
    })
    .await?;
    Ok(BoardRows {
        case_a,
        law_mine,
        law_admin,
        crm_task,
        other_firm,
    })
}

async fn assert_area_filters(app: &Application, fx: &Fixture, rows: &BoardRows) {
    let by_area = task_ids(app, &fx.collaborator_a, "/erp/juridico/agenda").await;
    assert!(by_area.contains(&rows.law_mine.id) && by_area.contains(&rows.law_admin.id));
    assert!(!by_area.contains(&rows.crm_task.id), "area filter keeps CRM tasks out");
    assert!(
        !by_area.contains(&rows.other_firm.id),
        "never lists another firm's task"
    );

    let all_areas = task_ids(app, &fx.collaborator_a, "/erp/juridico/agenda?area=all").await;
    assert!(all_areas.contains(&rows.crm_task.id));
    assert!(!all_areas.contains(&rows.other_firm.id));
}

async fn assert_assignee_range_and_case_filters(app: &Application, fx: &Fixture, rows: &BoardRows) {
    let mine = task_ids(app, &fx.collaborator_a, "/erp/juridico/agenda?assignee=me").await;
    assert_eq!(mine, vec![rows.law_mine.id]);

    let in_range = task_ids(
        app,
        &fx.collaborator_a,
        "/erp/juridico/agenda?from=2026-12-01&to=2026-12-31",
    )
    .await;
    assert_eq!(in_range, vec![rows.law_mine.id]);

    let by_case = task_ids(
        app,
        &fx.collaborator_a,
        &format!("/erp/juridico/agenda?legal_case_id={}", rows.case_a.id),
    )
    .await;
    assert_eq!(by_case, vec![rows.law_mine.id]);
}

#[laravel::test]
async fn the_board_filters_tasks_by_area_assignee_due_range_and_case(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let rows = seed_board_rows(&fx).await?;
    assert_area_filters(&app, &fx, &rows).await;
    assert_assignee_range_and_case_filters(&app, &fx, &rows).await;

    Ok(())
}

// --- Tasks ----------------------------------------------------------------------------------

async fn post_new_task(app: &Application, fx: &Fixture, case_id: i64) {
    app.post("/erp/agenda/tasks")
        .acting_as(&fx.collaborator_a)
        .form([
            ("title", "Protocolar petição inicial".to_string()),
            ("description", "Conferir documentos".to_string()),
            ("area", "law".to_string()),
            ("priority", "high".to_string()),
            ("assignee_id", fx.admin_a.id.to_string()),
            ("due_on", "2026-12-15".to_string()),
            ("legal_case_id", case_id.to_string()),
        ])
        .await
        .assert_redirect();
}

#[laravel::test]
async fn members_create_tasks_in_their_firm_and_the_creation_is_logged(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let case_a = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;

    post_new_task(&app, &fx, case_a.id).await;

    let task = Task::query()
        .filter(Task::title.eq("Protocolar petição inicial"))
        .first()
        .await?
        .expect("task created");
    assert_eq!(task.firm_id, fx.firm_a.id);
    assert_eq!(task.status, "todo");
    assert_eq!(task.priority, "high");
    assert_eq!(task.assignee_id, Some(fx.admin_a.id));
    assert_eq!(task.legal_case_id, Some(case_a.id));
    assert_eq!(task.created_by_id, Some(fx.collaborator_a.id));
    assert_eq!(task.due_on, Some(date("2026-12-15")));

    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": fx.firm_a.id,
            "user_id": fx.collaborator_a.id,
            "action": "task.created",
            "subject_type": "Task",
            "subject_id": task.id,
        }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn task_validation_errors_are_in_portuguese(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;

    app.post("/erp/agenda/tasks")
        .acting_as(&fx.admin_a)
        .form([
            ("title", "".to_string()),
            ("area", "marketing".to_string()),
            ("priority", "urgent".to_string()),
        ])
        .await
        .assert_invalid(&["title", "area", "priority"])
        .assert_invalid_messages(&[
            ("title", "Informe o título"),
            ("area", "Selecione uma área válida"),
            ("priority", "Selecione uma prioridade válida"),
        ]);

    Ok(())
}

#[laravel::test]
async fn tasks_reject_a_case_or_assignee_from_another_firm(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let case_b = create!(LegalCase::factory() { firm_id: fx.firm_b.id }).await?;

    app.post("/erp/agenda/tasks")
        .acting_as(&fx.admin_a)
        .form([
            ("title", "Tarefa invasora".to_string()),
            ("area", "law".to_string()),
            ("priority", "normal".to_string()),
            ("legal_case_id", case_b.id.to_string()),
        ])
        .await
        .assert_invalid(&["legal_case_id"]);

    app.post("/erp/agenda/tasks")
        .acting_as(&fx.admin_a)
        .form([
            ("title", "Tarefa invasora".to_string()),
            ("area", "law".to_string()),
            ("priority", "normal".to_string()),
            ("assignee_id", fx.admin_b.id.to_string()),
        ])
        .await
        .assert_invalid(&["assignee_id"]);

    app.assert_database_missing("tasks", json!({ "title": "Tarefa invasora" }))
        .await;

    Ok(())
}

async fn assert_writes_forbidden(app: &Application, viewer: &User, task_id: i64, appointment_id: i64) {
    app.post("/erp/agenda/tasks")
        .acting_as(viewer)
        .form([
            ("title", "Sem permissão".to_string()),
            ("area", "law".to_string()),
            ("priority", "normal".to_string()),
        ])
        .await
        .assert_forbidden();

    app.patch(format!("/erp/agenda/tasks/{}/status", task_id))
        .acting_as(viewer)
        .form([("status", "done".to_string())])
        .await
        .assert_forbidden();

    app.delete(format!("/erp/agenda/appointments/{}", appointment_id))
        .acting_as(viewer)
        .await
        .assert_forbidden();
}

#[laravel::test]
async fn members_without_agenda_manage_cannot_write(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let viewer = member_with_permissions(&fx.firm_a, &["agenda.view", "law.cases.view"]).await?;
    let task = create!(Task::factory() { firm_id: fx.firm_a.id }).await?;
    let appointment = create!(Appointment::factory() { firm_id: fx.firm_a.id }).await?;

    app.get("/erp/juridico/agenda")
        .acting_as(&viewer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("permissions.can_manage", false);

    assert_writes_forbidden(&app, &viewer, task.id, appointment.id).await;

    app.assert_database_missing("tasks", json!({ "title": "Sem permissão" }))
        .await;
    app.assert_database_has("tasks", json!({ "id": task.id, "status": "todo" }))
        .await;

    Ok(())
}

async fn update_task_form(app: &Application, fx: &Fixture, task_id: i64) {
    app.put(format!("/erp/agenda/tasks/{}", task_id))
        .acting_as(&fx.admin_a)
        .form([
            ("title", "Ligar para cliente (retorno)".to_string()),
            ("area", "crm".to_string()),
            ("priority", "low".to_string()),
            ("assignee_id", fx.collaborator_a.id.to_string()),
            ("due_on", "2026-12-20".to_string()),
        ])
        .await
        .assert_redirect();
}

#[laravel::test]
async fn updating_and_deleting_a_task_are_logged(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let task = create!(Task::factory() {
        firm_id: fx.firm_a.id,
        title: "Ligar para cliente",
    })
    .await?;

    update_task_form(&app, &fx, task.id).await;

    let updated = Task::find_or_fail(task.id).await?;
    assert_eq!(updated.title, "Ligar para cliente (retorno)");
    assert_eq!(updated.area, "crm");
    assert_eq!(updated.priority, "low");
    assert_eq!(updated.assignee_id, Some(fx.collaborator_a.id));
    assert_eq!(updated.status, "todo", "editing never moves the card");

    app.assert_database_has(
        "activity_log",
        json!({ "action": "task.updated", "subject_id": task.id, "user_id": fx.admin_a.id }),
    )
    .await;

    app.delete(format!("/erp/agenda/tasks/{}", task.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_redirect();

    app.assert_database_missing("tasks", json!({ "id": task.id })).await;
    app.assert_database_has(
        "activity_log",
        json!({ "action": "task.deleted", "subject_id": task.id, "firm_id": fx.firm_a.id }),
    )
    .await;

    Ok(())
}

async fn move_card(app: &Application, fx: &Fixture, task_id: i64, status: &str) -> laravel::Result<Task> {
    app.patch(format!("/erp/agenda/tasks/{}/status", task_id))
        .acting_as(&fx.collaborator_a)
        .form([("status", status.to_string())])
        .await
        .assert_redirect();
    Task::find_or_fail(task_id).await
}

#[laravel::test]
async fn moving_a_card_tracks_completion_and_logs_the_move(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let task = create!(Task::factory() { firm_id: fx.firm_a.id }).await?;

    let moved = move_card(&app, &fx, task.id, "in_progress").await?;
    assert_eq!(moved.status, "in_progress");
    assert!(moved.completed_at.is_none());

    let done = move_card(&app, &fx, task.id, "done").await?;
    assert_eq!(done.status, "done");
    assert!(done.completed_at.is_some());

    let reopened = move_card(&app, &fx, task.id, "todo").await?;
    assert_eq!(reopened.status, "todo");
    assert!(reopened.completed_at.is_none(), "reopening clears completed_at");

    app.assert_database_has(
        "activity_log",
        json!({
            "action": "task.status_changed",
            "subject_id": task.id,
            "metadata": { "from": "in_progress", "to": "done" },
        }),
    )
    .await;

    app.patch(format!("/erp/agenda/tasks/{}/status", task.id))
        .acting_as(&fx.collaborator_a)
        .form([("status", "archived".to_string())])
        .await
        .assert_invalid(&["status"]);

    Ok(())
}
