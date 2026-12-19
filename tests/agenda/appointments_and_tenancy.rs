use super::*;

// --- Appointments ---------------------------------------------------------------------------

async fn create_utc_appointment(app: &Application, fx: &Fixture) -> laravel::Result<Appointment> {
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
    Ok(appointment)
}

#[laravel::test]
async fn appointments_are_stored_in_utc_and_shown_on_the_sao_paulo_day(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let appointment = create_utc_appointment(&app, &fx).await?;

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
    let fx = seed().await?;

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
    let fx = seed().await?;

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

async fn update_appointment_form(app: &Application, fx: &Fixture, appointment_id: i64) -> laravel::Result<()> {
    app.put(format!("/erp/agenda/appointments/{}", appointment_id))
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

    let updated = Appointment::find_or_fail(appointment_id).await?;
    assert_eq!(updated.title, "Reunião remarcada");
    assert_eq!(updated.area, "adm");
    assert_eq!(updated.location.as_deref(), Some("Sala 2"));
    let start: Timestamp = "2026-12-10T17:00:00Z".parse().expect("timestamp");
    assert_eq!(updated.starts_at, start);
    Ok(())
}

#[laravel::test]
async fn updating_and_deleting_appointments_are_logged(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let appointment = create!(Appointment::factory() { firm_id: fx.firm_a.id }).await?;

    update_appointment_form(&app, &fx, appointment.id).await?;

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
    let fx = seed().await?;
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

struct FirmBRows {
    task_b: Task,
    appointment_b: Appointment,
    case_b: LegalCase,
    deadline_b: Deadline,
}

async fn seed_firm_b_rows(fx: &Fixture) -> laravel::Result<FirmBRows> {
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
    Ok(FirmBRows {
        task_b,
        appointment_b,
        case_b,
        deadline_b,
    })
}

async fn assert_foreign_task_writes_404(app: &Application, fx: &Fixture, task_id: i64) {
    let task_form = [
        ("title", "Sequestro".to_string()),
        ("area", "law".to_string()),
        ("priority", "normal".to_string()),
    ];
    app.put(format!("/erp/agenda/tasks/{}", task_id))
        .acting_as(&fx.admin_a)
        .form(task_form.clone())
        .await
        .assert_not_found();
    app.patch(format!("/erp/agenda/tasks/{}/status", task_id))
        .acting_as(&fx.admin_a)
        .form([("status", "done".to_string())])
        .await
        .assert_not_found();
    app.delete(format!("/erp/agenda/tasks/{}", task_id))
        .acting_as(&fx.admin_a)
        .await
        .assert_not_found();
}

async fn assert_foreign_appointment_writes_404(app: &Application, fx: &Fixture, appointment_id: i64) {
    app.put(format!("/erp/agenda/appointments/{}", appointment_id))
        .acting_as(&fx.admin_a)
        .form([
            ("title", "Sequestro".to_string()),
            ("area", "law".to_string()),
            ("starts_at", "2026-12-03T10:00".to_string()),
            ("ends_at", "2026-12-03T11:00".to_string()),
        ])
        .await
        .assert_not_found();
    app.delete(format!("/erp/agenda/appointments/{}", appointment_id))
        .acting_as(&fx.admin_a)
        .await
        .assert_not_found();
}

async fn assert_foreign_rows_unlisted(app: &Application, fx: &Fixture, rows: &FirmBRows) {
    for view in ["board", "week", "list"] {
        app.get(format!(
            "/erp/juridico/agenda?area=all&view={view}&week=2026-12-03&from=2026-12-01&to=2026-12-31"
        ))
        .acting_as(&fx.admin_a)
        .await
        .assert_inertia()
        .satisfies("tasks", |tasks: Vec<Value>| {
            tasks.iter().all(|t| t["id"] != rows.task_b.id)
        })
        .satisfies("items", |items: Vec<Value>| {
            !ids_of(&items, "task").contains(&rows.task_b.id)
                && !ids_of(&items, "appointment").contains(&rows.appointment_b.id)
                && !ids_of(&items, "deadline").contains(&rows.deadline_b.id)
        })
        .satisfies("cases", |cases: Vec<Value>| {
            cases.iter().all(|c| c["id"] != rows.case_b.id)
        })
        .satisfies("members", |members: Vec<Value>| {
            members.iter().all(|m| m["id"] != fx.admin_b.id)
        });
    }
}

#[laravel::test]
async fn another_firms_tasks_and_appointments_return_404_and_are_never_listed(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let rows = seed_firm_b_rows(&fx).await?;

    assert_foreign_task_writes_404(&app, &fx, rows.task_b.id).await;
    assert_foreign_appointment_writes_404(&app, &fx, rows.appointment_b.id).await;

    app.assert_database_has("tasks", json!({ "id": rows.task_b.id, "status": "todo" }))
        .await;
    app.assert_model_exists(&rows.appointment_b).await;

    assert_foreign_rows_unlisted(&app, &fx, &rows).await;

    Ok(())
}
