use app::models::{
    Appointment, Deadline, Firm, FirmUser, LegalCase, Permission, Profile, ProfilePermission, Task, User,
};
use app::seeders;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, civil};
use serde_json::Value;

struct Fixture {
    firm_a: Firm,
    firm_b: Firm,
    admin_a: User,
    admin_b: User,
    collaborator_a: User,
}

async fn seed(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;

    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = seeded_user("admin@gammarogoncalves.com.br").await?;
    let collaborator_a = seeded_user("colaborador@gammarogoncalves.com.br").await?;

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_profile = profile_named("Administrator").await?;
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@outro.com.br",
    })
    .await?;
    add_member(&firm_b, &admin_b, admin_profile.id).await?;

    Ok(Fixture {
        firm_a,
        firm_b,
        admin_a,
        admin_b,
        collaborator_a,
    })
}

async fn seeded_user(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

async fn profile_named(name: &str) -> laravel::Result<Profile> {
    Ok(Profile::query()
        .filter(Profile::name.eq(name))
        .first()
        .await?
        .expect("seeded profile"))
}

async fn add_member(firm: &Firm, user: &User, profile_id: i64) -> laravel::Result<()> {
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id,
        active: true,
    })
    .await?;
    Ok(())
}

/// A member of `firm` whose profile holds exactly `keys`.
async fn member_with_permissions(firm: &Firm, keys: &[&str]) -> laravel::Result<User> {
    let profile = Profile::factory().create().await?;
    for key in keys {
        let permission = Permission::query()
            .filter(Permission::key.eq(*key))
            .first()
            .await?
            .expect("seeded permission");
        create!(ProfilePermission {
            profile_id: profile.id,
            permission_id: permission.id,
        })
        .await?;
    }
    let user = User::factory().create().await?;
    add_member(firm, &user, profile.id).await?;
    Ok(user)
}

fn date(text: &str) -> civil::Date {
    text.parse().expect("valid date")
}

async fn task_ids(app: &Application, user: &User, url: &str) -> Vec<i64> {
    let page = app.get(url).acting_as(user).await.assert_inertia();
    page.prop("tasks")
        .and_then(Value::as_array)
        .map(|tasks| tasks.iter().filter_map(|t| t["id"].as_i64()).collect())
        .unwrap_or_default()
}

fn ids_of(items: &[Value], kind: &str) -> Vec<i64> {
    items
        .iter()
        .filter(|item| item["kind"] == kind)
        .map(|item| item["id"].as_i64().expect("id"))
        .collect()
}

// --- Board page -----------------------------------------------------------------------------

#[laravel::test]
async fn each_area_route_opens_the_shared_board_with_its_area_preselected(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;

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
    let fx = seed(&app).await?;
    let outsider = member_with_permissions(&fx.firm_a, &["crm.contacts.view"]).await?;

    app.get("/erp/juridico/agenda")
        .acting_as(&outsider)
        .await
        .assert_forbidden();

    app.get("/erp/juridico/agenda").await.assert_redirect();

    Ok(())
}

#[laravel::test]
async fn the_board_filters_tasks_by_area_assignee_due_range_and_case(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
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

    let by_area = task_ids(&app, &fx.collaborator_a, "/erp/juridico/agenda").await;
    assert!(by_area.contains(&law_mine.id) && by_area.contains(&law_admin.id));
    assert!(!by_area.contains(&crm_task.id), "area filter keeps CRM tasks out");
    assert!(!by_area.contains(&other_firm.id), "never lists another firm's task");

    let all_areas = task_ids(&app, &fx.collaborator_a, "/erp/juridico/agenda?area=all").await;
    assert!(all_areas.contains(&crm_task.id));
    assert!(!all_areas.contains(&other_firm.id));

    let mine = task_ids(&app, &fx.collaborator_a, "/erp/juridico/agenda?assignee=me").await;
    assert_eq!(mine, vec![law_mine.id]);

    let in_range = task_ids(
        &app,
        &fx.collaborator_a,
        "/erp/juridico/agenda?from=2026-12-01&to=2026-12-31",
    )
    .await;
    assert_eq!(in_range, vec![law_mine.id]);

    let by_case = task_ids(
        &app,
        &fx.collaborator_a,
        &format!("/erp/juridico/agenda?legal_case_id={}", case_a.id),
    )
    .await;
    assert_eq!(by_case, vec![law_mine.id]);

    Ok(())
}

// --- Tasks ----------------------------------------------------------------------------------

#[laravel::test]
async fn members_create_tasks_in_their_firm_and_the_creation_is_logged(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let case_a = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;

    app.post("/erp/agenda/tasks")
        .acting_as(&fx.collaborator_a)
        .form([
            ("title", "Protocolar petição inicial".to_string()),
            ("description", "Conferir documentos".to_string()),
            ("area", "law".to_string()),
            ("priority", "high".to_string()),
            ("assignee_id", fx.admin_a.id.to_string()),
            ("due_on", "2026-12-15".to_string()),
            ("legal_case_id", case_a.id.to_string()),
        ])
        .await
        .assert_redirect();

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
    let fx = seed(&app).await?;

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
    let fx = seed(&app).await?;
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

#[laravel::test]
async fn members_without_agenda_manage_cannot_write(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let viewer = member_with_permissions(&fx.firm_a, &["agenda.view", "law.cases.view"]).await?;
    let task = create!(Task::factory() { firm_id: fx.firm_a.id }).await?;
    let appointment = create!(Appointment::factory() { firm_id: fx.firm_a.id }).await?;

    app.get("/erp/juridico/agenda")
        .acting_as(&viewer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("permissions.can_manage", false);

    app.post("/erp/agenda/tasks")
        .acting_as(&viewer)
        .form([
            ("title", "Sem permissão".to_string()),
            ("area", "law".to_string()),
            ("priority", "normal".to_string()),
        ])
        .await
        .assert_forbidden();

    app.patch(format!("/erp/agenda/tasks/{}/status", task.id))
        .acting_as(&viewer)
        .form([("status", "done".to_string())])
        .await
        .assert_forbidden();

    app.delete(format!("/erp/agenda/appointments/{}", appointment.id))
        .acting_as(&viewer)
        .await
        .assert_forbidden();

    app.assert_database_missing("tasks", json!({ "title": "Sem permissão" }))
        .await;
    app.assert_database_has("tasks", json!({ "id": task.id, "status": "todo" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn updating_and_deleting_a_task_are_logged(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let task = create!(Task::factory() {
        firm_id: fx.firm_a.id,
        title: "Ligar para cliente",
    })
    .await?;

    app.put(format!("/erp/agenda/tasks/{}", task.id))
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

#[laravel::test]
async fn moving_a_card_tracks_completion_and_logs_the_move(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let task = create!(Task::factory() { firm_id: fx.firm_a.id }).await?;

    app.patch(format!("/erp/agenda/tasks/{}/status", task.id))
        .acting_as(&fx.collaborator_a)
        .form([("status", "in_progress".to_string())])
        .await
        .assert_redirect();
    let moved = Task::find_or_fail(task.id).await?;
    assert_eq!(moved.status, "in_progress");
    assert!(moved.completed_at.is_none());

    app.patch(format!("/erp/agenda/tasks/{}/status", task.id))
        .acting_as(&fx.collaborator_a)
        .form([("status", "done".to_string())])
        .await
        .assert_redirect();
    let done = Task::find_or_fail(task.id).await?;
    assert_eq!(done.status, "done");
    assert!(done.completed_at.is_some());

    app.patch(format!("/erp/agenda/tasks/{}/status", task.id))
        .acting_as(&fx.collaborator_a)
        .form([("status", "todo".to_string())])
        .await
        .assert_redirect();
    let reopened = Task::find_or_fail(task.id).await?;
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

// --- Appointments ---------------------------------------------------------------------------

#[laravel::test]
async fn appointments_are_stored_in_utc_and_shown_on_the_sao_paulo_day(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;

    app.post("/erp/agenda/appointments")
        .acting_as(&fx.admin_a)
        .form([
            ("title", "Reunião com cliente".to_string()),
            ("area", "crm".to_string()),
            ("starts_at", "2026-12-03T23:30".to_string()),
            ("ends_at", "2026-12-04T00:15".to_string()),
            ("location", "https://meet.example.com/abc".to_string()),
            ("responsible_user_id", fx.collaborator_a.id.to_string()),
            ("notes", "Levar contrato".to_string()),
        ])
        .await
        .assert_redirect();

    let appointment = Appointment::query()
        .filter(Appointment::title.eq("Reunião com cliente"))
        .first()
        .await?
        .expect("appointment created");
    let expected_start: Timestamp = "2026-12-04T02:30:00Z".parse().expect("timestamp");
    assert_eq!(
        appointment.starts_at, expected_start,
        "23:30 in São Paulo (UTC-3) is 02:30 UTC"
    );
    assert_eq!(appointment.firm_id, fx.firm_a.id);
    assert_eq!(appointment.created_by_id, Some(fx.admin_a.id));
    assert!(!appointment.all_day);

    app.assert_database_has(
        "activity_log",
        json!({ "action": "appointment.created", "subject_id": appointment.id }),
    )
    .await;

    app.get("/erp/crm/agenda?view=week&week=2026-12-03")
        .acting_as(&fx.admin_a)
        .await
        .assert_inertia()
        .equals("range.start", "2026-11-30")
        .equals("range.end", "2026-12-06")
        .satisfies("items", |items: Vec<Value>| {
            items.iter().any(|item| {
                item["kind"] == "appointment"
                    && item["id"] == appointment.id
                    && item["date"] == "2026-12-03"
                    && item["start_time"] == "23:30"
                    && item["starts_local"] == "2026-12-03T23:30"
            })
        });

    Ok(())
}

#[laravel::test]
async fn appointments_must_end_after_they_start(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;

    app.post("/erp/agenda/appointments")
        .acting_as(&fx.admin_a)
        .form([
            ("title", "Audiência interna".to_string()),
            ("area", "law".to_string()),
            ("starts_at", "2026-12-03T10:00".to_string()),
            ("ends_at", "2026-12-03T09:00".to_string()),
        ])
        .await
        .assert_invalid_messages(&[("ends_at", "O término deve ser depois do início")]);

    app.post("/erp/agenda/appointments")
        .acting_as(&fx.admin_a)
        .form([
            ("title", "Audiência interna".to_string()),
            ("area", "law".to_string()),
            ("starts_at", "03/12/2026".to_string()),
            ("ends_at", "2026-12-03T09:00".to_string()),
        ])
        .await
        .assert_invalid(&["starts_at"]);

    Ok(())
}

#[laravel::test]
async fn all_day_appointments_cover_the_whole_sao_paulo_day(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;

    app.post("/erp/agenda/appointments")
        .acting_as(&fx.admin_a)
        .form([
            ("title", "Mutirão de conciliação".to_string()),
            ("area", "law".to_string()),
            ("starts_at", "2026-12-07T15:00".to_string()),
            ("ends_at", "2026-12-08T09:00".to_string()),
            ("all_day", "1".to_string()),
        ])
        .await
        .assert_redirect();

    let appointment = Appointment::query()
        .filter(Appointment::title.eq("Mutirão de conciliação"))
        .first()
        .await?
        .expect("appointment created");
    assert!(appointment.all_day);
    let start: Timestamp = "2026-12-07T03:00:00Z".parse().expect("timestamp");
    let end: Timestamp = "2026-12-09T02:59:00Z".parse().expect("timestamp");
    assert_eq!(appointment.starts_at, start);
    assert_eq!(appointment.ends_at, end);

    Ok(())
}

#[laravel::test]
async fn updating_and_deleting_appointments_are_logged(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let appointment = create!(Appointment::factory() { firm_id: fx.firm_a.id }).await?;

    app.put(format!("/erp/agenda/appointments/{}", appointment.id))
        .acting_as(&fx.admin_a)
        .form([
            ("title", "Reunião remarcada".to_string()),
            ("area", "adm".to_string()),
            ("starts_at", "2026-12-10T14:00".to_string()),
            ("ends_at", "2026-12-10T15:00".to_string()),
            ("location", "Sala 2".to_string()),
        ])
        .await
        .assert_redirect();

    let updated = Appointment::find_or_fail(appointment.id).await?;
    assert_eq!(updated.title, "Reunião remarcada");
    assert_eq!(updated.area, "adm");
    assert_eq!(updated.location.as_deref(), Some("Sala 2"));
    let start: Timestamp = "2026-12-10T17:00:00Z".parse().expect("timestamp");
    assert_eq!(updated.starts_at, start);

    app.assert_database_has(
        "activity_log",
        json!({ "action": "appointment.updated", "subject_id": appointment.id }),
    )
    .await;

    app.delete(format!("/erp/agenda/appointments/{}", appointment.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_redirect();
    app.assert_database_missing("appointments", json!({ "id": appointment.id }))
        .await;
    app.assert_database_has(
        "activity_log",
        json!({ "action": "appointment.deleted", "subject_id": appointment.id }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn appointments_reject_a_case_from_another_firm(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let case_b = create!(LegalCase::factory() { firm_id: fx.firm_b.id }).await?;

    app.post("/erp/agenda/appointments")
        .acting_as(&fx.admin_a)
        .form([
            ("title", "Compromisso invasor".to_string()),
            ("area", "law".to_string()),
            ("starts_at", "2026-12-03T10:00".to_string()),
            ("ends_at", "2026-12-03T11:00".to_string()),
            ("legal_case_id", case_b.id.to_string()),
        ])
        .await
        .assert_invalid(&["legal_case_id"]);

    app.post("/erp/agenda/appointments")
        .acting_as(&fx.admin_a)
        .form([
            ("title", "Compromisso invasor".to_string()),
            ("area", "law".to_string()),
            ("starts_at", "2026-12-03T10:00".to_string()),
            ("ends_at", "2026-12-03T11:00".to_string()),
            ("responsible_user_id", fx.admin_b.id.to_string()),
        ])
        .await
        .assert_invalid(&["responsible_user_id"]);

    app.assert_database_missing("appointments", json!({ "title": "Compromisso invasor" }))
        .await;

    Ok(())
}

// --- Tenant isolation -----------------------------------------------------------------------

#[laravel::test]
async fn another_firms_tasks_and_appointments_return_404_and_are_never_listed(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let task_b = create!(Task::factory() {
        firm_id: fx.firm_b.id,
        due_on: Some(date("2026-12-03")),
    })
    .await?;
    let appointment_b = create!(Appointment::factory() {
        firm_id: fx.firm_b.id,
        starts_at: "2026-12-03T13:00:00Z".parse::<Timestamp>().expect("timestamp"),
        ends_at: "2026-12-03T14:00:00Z".parse::<Timestamp>().expect("timestamp"),
    })
    .await?;
    let case_b = create!(LegalCase::factory() { firm_id: fx.firm_b.id }).await?;
    let deadline_b = create!(Deadline::factory() {
        firm_id: fx.firm_b.id,
        legal_case_id: case_b.id,
        soft_deadline: date("2026-12-02"),
        fatal_deadline: date("2026-12-04"),
    })
    .await?;

    let task_form = [
        ("title", "Sequestro".to_string()),
        ("area", "law".to_string()),
        ("priority", "normal".to_string()),
    ];
    app.put(format!("/erp/agenda/tasks/{}", task_b.id))
        .acting_as(&fx.admin_a)
        .form(task_form.clone())
        .await
        .assert_not_found();
    app.patch(format!("/erp/agenda/tasks/{}/status", task_b.id))
        .acting_as(&fx.admin_a)
        .form([("status", "done".to_string())])
        .await
        .assert_not_found();
    app.delete(format!("/erp/agenda/tasks/{}", task_b.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_not_found();

    app.put(format!("/erp/agenda/appointments/{}", appointment_b.id))
        .acting_as(&fx.admin_a)
        .form([
            ("title", "Sequestro".to_string()),
            ("area", "law".to_string()),
            ("starts_at", "2026-12-03T10:00".to_string()),
            ("ends_at", "2026-12-03T11:00".to_string()),
        ])
        .await
        .assert_not_found();
    app.delete(format!("/erp/agenda/appointments/{}", appointment_b.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_not_found();

    app.assert_database_has("tasks", json!({ "id": task_b.id, "status": "todo" }))
        .await;
    app.assert_model_exists(&appointment_b).await;

    for view in ["board", "week", "list"] {
        app.get(format!(
            "/erp/juridico/agenda?area=all&view={view}&week=2026-12-03&from=2026-12-01&to=2026-12-31"
        ))
        .acting_as(&fx.admin_a)
        .await
        .assert_inertia()
        .satisfies("tasks", |tasks: Vec<Value>| tasks.iter().all(|t| t["id"] != task_b.id))
        .satisfies("items", |items: Vec<Value>| {
            !ids_of(&items, "task").contains(&task_b.id)
                && !ids_of(&items, "appointment").contains(&appointment_b.id)
                && !ids_of(&items, "deadline").contains(&deadline_b.id)
        })
        .satisfies("cases", |cases: Vec<Value>| cases.iter().all(|c| c["id"] != case_b.id))
        .satisfies("members", |members: Vec<Value>| {
            members.iter().all(|m| m["id"] != fx.admin_b.id)
        });
    }

    Ok(())
}

// --- Merged agenda items and case visibility ------------------------------------------------

#[laravel::test]
async fn the_agenda_merges_appointments_task_due_dates_and_deadline_dates(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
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
                && ids_of(&items, "task") == vec![task.id]
                && ids_of(&items, "appointment") == vec![appointment.id]
                && ids_of(&items, "deadline") == vec![deadline.id, deadline.id]
                && !ids_of(&items, "deadline").contains(&completed_deadline.id)
                && items
                    .iter()
                    .any(|i| i["kind"] == "deadline" && i["deadline_date"] == "soft" && i["date"] == "2026-12-01")
                && items
                    .iter()
                    .any(|i| i["kind"] == "deadline" && i["deadline_date"] == "fatal" && i["date"] == "2026-12-03")
        });

    app.get("/erp/crm/agenda?view=list&from=2026-12-01&to=2026-12-07")
        .acting_as(&fx.collaborator_a)
        .await
        .assert_inertia()
        .satisfies("items", |items: Vec<Value>| items.is_empty());

    Ok(())
}

#[laravel::test]
async fn users_without_case_access_cannot_link_cases_or_see_case_linked_items(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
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

    app.get("/erp/juridico/agenda?view=list&from=2026-12-01&to=2026-12-07")
        .acting_as(&no_cases)
        .await
        .assert_inertia()
        .equals("permissions.can_view_cases", false)
        .has_count("cases", 0)
        .satisfies("tasks", |tasks: Vec<Value>| {
            let ids: Vec<i64> = tasks.iter().map(|t| t["id"].as_i64().expect("id")).collect();
            ids.contains(&unlinked.id) && !ids.contains(&linked.id)
        })
        .satisfies("items", |items: Vec<Value>| {
            ids_of(&items, "deadline").is_empty() && ids_of(&items, "task") == vec![unlinked.id]
        });

    app.post("/erp/agenda/tasks")
        .acting_as(&no_cases)
        .form([
            ("title", "Vincular processo".to_string()),
            ("area", "law".to_string()),
            ("priority", "normal".to_string()),
            ("legal_case_id", case_a.id.to_string()),
        ])
        .await
        .assert_invalid(&["legal_case_id"]);

    app.patch(format!("/erp/agenda/tasks/{}/status", linked.id))
        .acting_as(&no_cases)
        .form([("status", "done".to_string())])
        .await
        .assert_not_found();

    app.patch(format!("/erp/agenda/tasks/{}/status", unlinked.id))
        .acting_as(&no_cases)
        .form([("status", "done".to_string())])
        .await
        .assert_redirect();

    Ok(())
}

// --- Payloads exactly as the Inertia dialogs send them (JSON, string IDs, "" blanks) ---------

#[laravel::test]
async fn the_task_dialog_json_payload_is_accepted(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let case_a = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;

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

    app.put(format!("/erp/agenda/tasks/{}", blank.id))
        .acting_as(&fx.admin_a)
        .json(json!({
            "title": "Tarefa com vínculos",
            "description": "Detalhes",
            "area": "law",
            "priority": "high",
            "assignee_id": fx.collaborator_a.id.to_string(),
            "due_on": "2026-12-15",
            "legal_case_id": case_a.id.to_string(),
        }))
        .await
        .assert_redirect();

    let linked = Task::find_or_fail(blank.id).await?;
    assert_eq!(linked.assignee_id, Some(fx.collaborator_a.id));
    assert_eq!(linked.legal_case_id, Some(case_a.id));
    assert_eq!(linked.due_on, Some(date("2026-12-15")));

    app.patch(format!("/erp/agenda/tasks/{}/status", linked.id))
        .acting_as(&fx.admin_a)
        .json(json!({ "status": "in_progress" }))
        .await
        .assert_redirect();
    assert_eq!(Task::find_or_fail(linked.id).await?.status, "in_progress");

    Ok(())
}

#[laravel::test]
async fn the_appointment_dialog_json_payload_is_accepted(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let case_a = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;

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
            "legal_case_id": case_a.id.to_string(),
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
    assert_eq!(appointment.legal_case_id, Some(case_a.id));
    assert_eq!(appointment.location, None);
    assert!(!appointment.all_day);

    app.put(format!("/erp/agenda/appointments/{}", appointment.id))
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

    let updated = Appointment::find_or_fail(appointment.id).await?;
    assert!(updated.all_day);
    assert_eq!(updated.responsible_user_id, None);
    assert_eq!(updated.legal_case_id, None);

    Ok(())
}

#[laravel::test]
async fn closed_and_archived_cases_are_not_offered_for_new_links(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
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
    assert!(offered.contains(&open_case.id));
    assert!(!offered.contains(&closed_case.id));
    assert!(!offered.contains(&archived_case.id));

    let card = page
        .prop("tasks")
        .and_then(Value::as_array)
        .and_then(|tasks| tasks.iter().find(|t| t["id"] == linked.id).cloned())
        .expect("linked task listed");
    assert_eq!(card["case_title"], closed_case.title.as_str());

    Ok(())
}
