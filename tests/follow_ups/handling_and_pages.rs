use super::*;
use laravel::time::Timestamp;

/// Collaborators see the follow-ups on the contact detail but get no action on them.
#[laravel::test]
async fn pages_list_follow_ups_by_role(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, collaborator) = seeded().await?;
    let (contact, unassigned) = intake(&app, firm.id, &admin, "Listagem").await?;
    let (_, assigned) = intake(&app, firm.id, &admin, "Do advogado").await?;
    assign(&app, &admin, assigned, Some(member_id(&lawyer, firm.id).await?)).await;

    assert_contact_follow_ups_by_role(&app, contact, unassigned, collaborator.clone(), admin.clone()).await;

    assert_admin_sees_firm_follow_ups(&app, admin.clone(), unassigned).await;
    assert_lawyer_sees_only_own(&app, lawyer, assigned).await;
    app.get(PAGE)
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("auth.can_receive_follow_ups", false)
        .has_count("follow_ups.data", 0);

    app.get(BOARD)
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has("opportunities.0.next_follow_up_on")
        .equals("opportunities.0.follow_up_due", false);
    Ok(())
}

/// Another firm's follow-ups answer 404 and never show up (AGENTS.md §5.1).
#[laravel::test]
async fn follow_ups_are_isolated_per_firm(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let foreign_firm = create!(Firm::factory() {}).await?;
    let foreign_admin = create!(User::factory() {}).await?;
    let profile_id = FirmUser::active_in_firm(admin.id, firm.id).await?.unwrap().profile_id;
    create!(FirmUser {
        firm_id: foreign_firm.id,
        user_id: foreign_admin.id,
        profile_id: profile_id,
        active: true
    })
    .await?;
    let (_, foreign) = intake(&app, foreign_firm.id, &foreign_admin, "Outro escritório").await?;
    let foreign_id = follow_ups_of(foreign_firm.id, foreign).await?[0].id;

    for action in ["completion", "cancellation"] {
        app.post(format!("{PAGE}/{foreign_id}/{action}"))
            .acting_as(&admin)
            .await
            .assert_not_found();
    }
    app.get(format!("{PAGE}?responsible=all"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("follow_ups.data", 0);
    assert!(
        follow_ups_of(foreign_firm.id, foreign)
            .await?
            .iter()
            .all(|row| row.status == "pending")
    );
    Ok(())
}

#[laravel::test]
async fn intake_just_before_midnight_uses_the_sao_paulo_date(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    app.travel_to(instant("2027-03-09T02:59:59Z"));
    let (_, opportunity) = intake(&app, firm.id, &admin, "Pedido antes da meia-noite").await?;
    let rows = follow_ups_of(firm.id, opportunity).await?;
    assert_eq!(
        rows.iter().map(|row| row.due_on).collect::<Vec<_>>(),
        [d("2027-03-10"), d("2027-03-15"), d("2027-03-23")],
    );
    Ok(())
}

#[laravel::test]
async fn sweep_rolls_back_a_transition_when_its_audit_insert_fails(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Lead para reprocessar").await?;
    let now = instant("2027-03-10T12:00:00Z");
    let first = stagger_due_dates(&firm, opportunity).await?;

    assert_failed_due_audit_rolls_back(&firm, opportunity, first, now).await?;

    assert_failed_cancel_audit_rolls_back(&firm, opportunity, first, now, contact).await?;
    Ok(())
}

#[laravel::test]
async fn a_sweep_skips_work_when_another_connection_holds_its_lock(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let (_, opportunity) = intake(&app, firm.id, &admin, "Lead aguardando o job").await?;
    db::query!("UPDATE follow_ups SET due_on = DATE '2027-03-10' WHERE firm_id = {firm.id}")
        .update()
        .await?;
    let now = instant("2027-03-10T12:00:00Z");
    // The test connection holds the lock in a savepoint. The sweep uses a different connection.
    let mut other = db::begin().await?;
    let key = follow_ups::SWEEP_LOCK_KEY;
    assert_eq!(
        other
            .query("SELECT pg_try_advisory_xact_lock($1)")
            .bind(key)
            .scalar::<bool>()
            .await?,
        Some(true),
    );
    let skipped = other.scope(async |_| follow_ups::sweep(now).await).await;
    other.rollback().await?;
    assert_eq!(skipped?, SweepReport::default());
    let rows = follow_ups_of(firm.id, opportunity).await?;
    assert_eq!(statuses(&rows), [("pending", None); 3]);
    assert_eq!(activity_count(firm.id, "follow_up.due", rows[0].id).await?, 0);

    assert_eq!(follow_ups::sweep(now).await?.due, 3);
    Ok(())
}

#[laravel::test]
async fn creating_or_updating_a_case_cancels_follow_ups_for_the_linked_contact(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let (first_contact, first_opportunity) = intake(&app, firm.id, &admin, "Lead do novo caso").await?;
    let (second_contact, second_opportunity) = intake(&app, firm.id, &admin, "Lead do caso atualizado").await?;
    let title = "Acordo extrajudicial";
    let form = |contact_id: String| case_form(title, contact_id);
    app.post("/erp/juridico/processos")
        .acting_as(&admin)
        .form(form(first_contact.to_string()))
        .await
        .assert_redirect();
    let case =
        assert_created_case_cancels_first_lead(&firm, title, first_contact, first_opportunity, second_opportunity)
            .await?;

    app.put(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&admin)
        .form(form(second_contact.to_string()))
        .await
        .assert_redirect();
    assert_updated_case_cancels_second_lead(&app, &firm, admin.clone(), second_contact, second_opportunity).await?;
    Ok(())
}

async fn assert_contact_follow_ups_by_role(
    app: &Application,
    contact: i64,
    unassigned: i64,
    collaborator: User,
    admin: User,
) {
    app.get(format!("/erp/crm/contacts/{contact}"))
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("follow_ups", 3)
        .equals("follow_ups.0.opportunity_id", unassigned)
        .equals("follow_ups.0.can_handle", false);
    app.get(format!("/erp/crm/contacts/{contact}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("follow_ups.0.can_handle", true);
}

async fn assert_admin_sees_firm_follow_ups(app: &Application, admin: User, unassigned: i64) {
    // Administrators see the whole firm by default and can narrow it to their own and the unassigned ones.
    app.get(PAGE)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/FollowUps")
        .equals("auth.can_receive_follow_ups", true)
        .equals("view_all", true)
        .equals("filters.responsible", "all")
        .has_count("follow_ups.data", 6);
    app.get(format!("{PAGE}?responsible=mine_or_unassigned"))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("follow_ups.data", 3)
        .equals("follow_ups.data.0.opportunity_id", unassigned);
}

async fn assert_lawyer_sees_only_own(app: &Application, lawyer: User, assigned: i64) {
    // Lawyers get theirs only, whatever the query says.
    app.get(format!("{PAGE}?responsible=all"))
        .acting_as(&lawyer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("auth.can_receive_follow_ups", true)
        .equals("view_all", false)
        .has_count("follow_ups.data", 3)
        .equals("follow_ups.data.0.opportunity_id", assigned)
        .equals("follow_ups.data.0.can_handle", true);
}

async fn stagger_due_dates(firm: &Firm, opportunity: i64) -> laravel::Result<i64> {
    db::query!(
        "UPDATE follow_ups SET due_on = CASE WHEN sequence = 1 THEN DATE '2027-03-10' ELSE DATE '2027-03-11' END
            WHERE firm_id = {firm.id} AND opportunity_id = {opportunity}"
    )
    .update()
    .await?;
    let first = follow_ups_of(firm.id, opportunity).await?[0].id;
    Ok(first)
}

async fn assert_failed_due_audit_rolls_back(
    firm: &Firm,
    opportunity: i64,
    first: i64,
    now: Timestamp,
) -> laravel::Result<()> {
    db::query!(
        "ALTER TABLE activity_log ADD CONSTRAINT test_follow_up_audit CHECK (action <> 'follow_up.due') NOT VALID"
    )
    .statement()
    .await?;
    assert!(follow_ups::sweep(now).await.is_err());
    assert_eq!(follow_ups_of(firm.id, opportunity).await?[0].status, "pending");
    assert_eq!(activity_count(firm.id, "follow_up.due", first).await?, 0);
    db::query!("ALTER TABLE activity_log DROP CONSTRAINT test_follow_up_audit")
        .statement()
        .await?;
    assert_eq!(follow_ups::sweep(now).await?.due, 1);
    assert_eq!(activity_count(firm.id, "follow_up.due", first).await?, 1);
    Ok(())
}

async fn assert_failed_cancel_audit_rolls_back(
    firm: &Firm,
    opportunity: i64,
    first: i64,
    now: Timestamp,
    contact: i64,
) -> laravel::Result<()> {
    create!(LegalCase::factory() { firm_id: firm.id, contact_id: contact }).await?;
    db::query!(
        "ALTER TABLE activity_log ADD CONSTRAINT test_follow_up_audit CHECK (action <> 'follow_up.cancelled') NOT VALID"
    )
    .statement()
    .await?;
    assert!(follow_ups::sweep(now).await.is_err());
    assert_eq!(
        statuses(&follow_ups_of(firm.id, opportunity).await?),
        [("due", None), ("pending", None), ("pending", None)],
    );
    assert_eq!(activity_count(firm.id, "follow_up.cancelled", first).await?, 0);
    db::query!("ALTER TABLE activity_log DROP CONSTRAINT test_follow_up_audit")
        .statement()
        .await?;
    assert_eq!(follow_ups::sweep(now).await?.cancelled, 3);
    assert_eq!(
        statuses(&follow_ups_of(firm.id, opportunity).await?),
        [("cancelled", Some("case_opened")); 3],
    );
    assert_eq!(activity_count(firm.id, "follow_up.cancelled", first).await?, 1);
    Ok(())
}

async fn assert_created_case_cancels_first_lead(
    firm: &Firm,
    title: &str,
    first_contact: i64,
    first_opportunity: i64,
    second_opportunity: i64,
) -> laravel::Result<LegalCase> {
    let case = LegalCase::query()
        .filter(LegalCase::firm_id.eq(firm.id) & LegalCase::title.eq(title))
        .first_or_fail()
        .await?;
    assert_eq!(case.contact_id, Some(first_contact));
    assert_eq!(
        statuses(&follow_ups_of(firm.id, first_opportunity).await?),
        [("cancelled", Some("case_opened")); 3],
    );
    assert_eq!(
        statuses(&follow_ups_of(firm.id, second_opportunity).await?),
        [("pending", None); 3]
    );
    Ok(case)
}

async fn assert_updated_case_cancels_second_lead(
    app: &Application,
    firm: &Firm,
    admin: User,
    second_contact: i64,
    second_opportunity: i64,
) -> laravel::Result<()> {
    let rows = follow_ups_of(firm.id, second_opportunity).await?;
    assert_eq!(statuses(&rows), [("cancelled", Some("case_opened")); 3]);
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "user_id": null, "action": "follow_up.cancelled", "subject_id": rows[0].id,
            "metadata": {"opportunity_id": second_opportunity, "contact_id": second_contact, "sequence": 1}}),
    )
    .await;
    app.get(format!("/erp/crm/contacts/{second_contact}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("follow_ups.0.status", "cancelled")
        .equals("follow_ups.0.cancel_reason", serde_json::Value::Null);
    Ok(())
}

fn case_form(title: &str, contact_id: String) -> [(&'static str, String); 5] {
    [
        ("title", title.to_string()),
        ("case_type", "extrajudicial".to_string()),
        ("status", "active".to_string()),
        ("subject", "Acordo".to_string()),
        ("contact_id", contact_id),
    ]
}
