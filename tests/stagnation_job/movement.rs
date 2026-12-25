use super::*;

// --- Movement ----------------------------------------------------------------------------------------------------

#[laravel::test]
async fn a_case_without_anything_else_moved_when_it_was_registered(_: Application) -> laravel::Result<()> {
    let firm = demo_firm().await?;
    let case = old_case(&firm, None).await?;

    assert_eq!(movement(&firm, &case).await?, Some(date("2026-01-05")));
    Ok(())
}

#[laravel::test]
async fn every_source_counts_as_movement(_: Application) -> laravel::Result<()> {
    let firm = demo_firm().await?;
    let at = instant("2026-03-10T15:00:00Z");
    let expected = Some(date("2026-03-10"));

    assert_publication_and_deadline_movement(&firm, at, expected).await?;
    assert_deadline_and_task_movement(&firm, at, expected).await?;
    assert_appointment_movement(&firm, at, expected).await?;
    assert_hearing_movement(&firm, at, expected).await?;
    assert_expert_movement(&firm, at, expected).await?;
    assert_log_movement(&firm, at, expected).await?;
    Ok(())
}

/// Publication availability, then a deadline created and a deadline completed after the case was registered.
async fn assert_publication_and_deadline_movement(
    firm: &Firm,
    at: Timestamp,
    expected: Option<civil::Date>,
) -> laravel::Result<()> {
    let case = old_case(firm, None).await?;
    create!(Publication::factory() {
        firm_id: firm.id,
        legal_case_id: Some(case.id),
        availability_date: date("2026-03-10"),
        status: "matched",
    })
    .await?;
    assert_eq!(movement(firm, &case).await?, expected, "publication availability date");

    let case = old_case(firm, None).await?;
    create!(Deadline::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        created_at: at,
        updated_at: at,
    })
    .await?;
    assert_eq!(movement(firm, &case).await?, expected, "deadline created");

    let case = old_case(firm, None).await?;
    create!(Deadline::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        created_at: instant(CASE_CREATED),
        updated_at: instant(CASE_CREATED),
        completed_at: Some(at),
    })
    .await?;
    assert_eq!(movement(firm, &case).await?, expected, "deadline completed");
    Ok(())
}

/// A deadline cancelled (#91), then a task created and a task completed.
async fn assert_deadline_and_task_movement(
    firm: &Firm,
    at: Timestamp,
    expected: Option<civil::Date>,
) -> laravel::Result<()> {
    let case = old_case(firm, None).await?;
    create!(Deadline::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        created_at: instant(CASE_CREATED),
        updated_at: instant(CASE_CREATED),
        cancelled_at: Some(at),
    })
    .await?;
    assert_eq!(movement(firm, &case).await?, expected, "deadline cancelled (#91)");

    let case = old_case(firm, None).await?;
    create!(Task::factory() {
        firm_id: firm.id,
        legal_case_id: Some(case.id),
        created_at: at,
        updated_at: at,
    })
    .await?;
    assert_eq!(movement(firm, &case).await?, expected, "task created");

    let case = old_case(firm, None).await?;
    create!(Task::factory() {
        firm_id: firm.id,
        legal_case_id: Some(case.id),
        status: "done",
        completed_at: Some(at),
        created_at: instant(CASE_CREATED),
        updated_at: instant(CASE_CREATED),
    })
    .await?;
    assert_eq!(movement(firm, &case).await?, expected, "task completed");
    Ok(())
}

/// An appointment created, and an appointment that has ended.
async fn assert_appointment_movement(firm: &Firm, at: Timestamp, expected: Option<civil::Date>) -> laravel::Result<()> {
    let case = old_case(firm, None).await?;
    create!(Appointment::factory() {
        firm_id: firm.id,
        legal_case_id: Some(case.id),
        starts_at: instant("2026-01-06T15:00:00Z"),
        ends_at: instant("2026-01-06T16:00:00Z"),
        created_at: at,
        updated_at: at,
    })
    .await?;
    assert_eq!(movement(firm, &case).await?, expected, "appointment created");

    let case = old_case(firm, None).await?;
    create!(Appointment::factory() {
        firm_id: firm.id,
        legal_case_id: Some(case.id),
        starts_at: instant("2026-03-10T14:00:00Z"),
        ends_at: at,
        created_at: instant(CASE_CREATED),
        updated_at: instant(CASE_CREATED),
    })
    .await?;
    assert_eq!(movement(firm, &case).await?, expected, "appointment held (ended)");
    Ok(())
}

/// A hearing created or updated, then a hearing held.
async fn assert_hearing_movement(firm: &Firm, at: Timestamp, expected: Option<civil::Date>) -> laravel::Result<()> {
    let case = old_case(firm, None).await?;
    create!(Hearing::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        starts_at: instant("2026-01-07T15:00:00Z"),
        created_at: at,
        updated_at: at,
    })
    .await?;
    assert_eq!(movement(firm, &case).await?, expected, "hearing created or updated");

    let case = old_case(firm, None).await?;
    create!(Hearing::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        starts_at: at,
        status: "held",
        created_at: instant(CASE_CREATED),
        updated_at: instant(CASE_CREATED),
    })
    .await?;
    assert_eq!(movement(firm, &case).await?, expected, "hearing held");
    Ok(())
}

/// An expert examination created or updated, then an expert examination held.
async fn assert_expert_movement(firm: &Firm, at: Timestamp, expected: Option<civil::Date>) -> laravel::Result<()> {
    let case = old_case(firm, None).await?;
    create!(ExpertExamination::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        created_at: at,
        updated_at: at,
    })
    .await?;
    assert_eq!(
        movement(firm, &case).await?,
        expected,
        "expert examination created or updated"
    );

    let case = old_case(firm, None).await?;
    create!(ExpertExamination::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        examination_at: Some(at),
        created_at: instant(CASE_CREATED),
        updated_at: instant(CASE_CREATED),
    })
    .await?;
    assert_eq!(movement(firm, &case).await?, expected, "expert examination held");
    Ok(())
}

/// An activity about the case, and an activity naming the case in its metadata.
async fn assert_log_movement(firm: &Firm, at: Timestamp, expected: Option<civil::Date>) -> laravel::Result<()> {
    let case = old_case(firm, None).await?;
    log_at(
        firm,
        "legal_case.updated",
        Some("LegalCase"),
        Some(case.id),
        json!({}),
        at,
    )
    .await?;
    assert_eq!(movement(firm, &case).await?, expected, "activity about the case");

    let case = old_case(firm, None).await?;
    log_at(
        firm,
        "publication.linked",
        Some("Publication"),
        Some(999_999),
        json!({ "legal_case_id": case.id }),
        at,
    )
    .await?;
    assert_eq!(
        movement(firm, &case).await?,
        expected,
        "activity with legal_case_id metadata"
    );
    Ok(())
}

#[laravel::test]
async fn future_moments_and_own_alert_logs_are_not_movement(_: Application) -> laravel::Result<()> {
    let firm = demo_firm().await?;
    let case = old_case(&firm, None).await?;
    seed_future_schedule(&firm, &case).await?;

    // The alert module's own logs carry the case id but are not movement.
    log_at(
        &firm,
        "stagnation_alert.dismissed",
        Some("StagnationAlert"),
        Some(1),
        json!({ "legal_case_id": case.id }),
        instant("2026-06-29T15:00:00Z"),
    )
    .await?;
    // Checking a case for conflicts is bookkeeping (#519).
    for action in ["legal_case.conflict_checked", "legal_case.conflict_cleared"] {
        let at = instant("2026-06-29T15:00:00Z");
        log_at(&firm, action, Some("LegalCase"), Some(case.id), json!({}), at).await?;
    }
    // Another firm's activity about the same id is never read.
    let other = create!(Firm::factory() { slug: "outra" }).await?;
    log_at(
        &other,
        "legal_case.updated",
        Some("LegalCase"),
        Some(case.id),
        json!({}),
        instant("2026-06-29T15:00:00Z"),
    )
    .await?;

    assert_eq!(movement(&firm, &case).await?, Some(date("2026-01-05")));
    assert_eq!(last_movement_on(other.id, case.id, instant(NOW)).await?, None);
    Ok(())
}

/// A hearing scheduled for July and an appointment that hasn't ended yet: not movement before they happen.
async fn seed_future_schedule(firm: &Firm, case: &LegalCase) -> laravel::Result<()> {
    let old = instant(CASE_CREATED);
    create!(Hearing::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        starts_at: instant("2026-07-20T15:00:00Z"),
        status: "held",
        created_at: old,
        updated_at: old,
    })
    .await?;
    create!(Appointment::factory() {
        firm_id: firm.id,
        legal_case_id: Some(case.id),
        starts_at: instant("2026-07-21T15:00:00Z"),
        ends_at: instant("2026-07-21T16:00:00Z"),
        created_at: old,
        updated_at: old,
    })
    .await?;
    Ok(())
}

#[laravel::test]
async fn movement_dates_are_sao_paulo_dates(_: Application) -> laravel::Result<()> {
    let firm = demo_firm().await?;
    let case = old_case(&firm, None).await?;

    // 01:30 UTC on 11/03 is still 22:30 on 10/03 in São Paulo (UTC-3).
    log_at(
        &firm,
        "legal_case.updated",
        Some("LegalCase"),
        Some(case.id),
        json!({}),
        instant("2026-03-11T01:30:00Z"),
    )
    .await?;

    assert_eq!(movement(&firm, &case).await?, Some(date("2026-03-10")));
    Ok(())
}
