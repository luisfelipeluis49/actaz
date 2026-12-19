use super::*;

/// The hourly sweep marks follow-ups due from the São Paulo date, reminds the responsible lawyer or, without one, the
/// Administrators, and is idempotent.
#[laravel::test]
async fn the_sweep_marks_due_once_in_sao_paulo_time(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded().await?;
    let (unassigned_contact, unassigned) = intake(&app, firm.id, &admin, "Sem responsável").await?;
    let (assigned_contact, assigned) = intake(&app, firm.id, &admin, "Com responsável").await?;
    let lawyer_member = assign_lawyer_and_stagger_due_dates(&app, &firm, &admin, &lawyer, assigned).await?;

    assert_sweep_runs_once_per_sao_paulo_day().await?;

    let admins = load_admin_member_ids(&firm).await?;
    assert!(!admins.is_empty());
    for (opportunity, contact, recipients) in [
        (unassigned, unassigned_contact, admins),
        (assigned, assigned_contact, vec![lawyer_member]),
    ] {
        let rows = follow_ups_of(firm.id, opportunity).await?;
        assert_eq!(statuses(&rows), [("due", None), ("pending", None), ("pending", None)]);
        assert_eq!(activity_count(firm.id, "follow_up.due", rows[0].id).await?, 1);
        app.assert_database_has(
            "activity_log",
            json!({"firm_id": firm.id, "user_id": null, "action": "follow_up.due", "subject_id": rows[0].id,
            "metadata": {"opportunity_id": opportunity, "contact_id": contact, "sequence": 1,
            "recipient_member_ids": recipients}}),
        )
        .await;
    }

    let report = follow_ups::sweep(instant("2027-03-23T12:00:00Z")).await?;
    assert_eq!(report, SweepReport { due: 4, cancelled: 0 });
    app.job(app::jobs::SweepFollowUps).await.assert_succeeded();
    assert_eq!(
        statuses(&follow_ups_of(firm.id, assigned).await?),
        [("due", None), ("due", None), ("due", None)]
    );
    Ok(())
}

#[derive(db::FromRow)]
struct MemberId {
    id: i64,
}

/// A missed event can't remind anyone about a lost lead or a lead who replied: the sweep checks the opportunity and the
/// replies before marking a follow-up due, and cancels instead.
#[laravel::test]
async fn the_sweep_guards_against_missed_events(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let (_, lost_card) = intake(&app, firm.id, &admin, "Perdido sem evento").await?;
    let (replied_contact, replied_card) = intake(&app, firm.id, &admin, "Respondeu sem evento").await?;
    let (_, open_card) = intake(&app, firm.id, &admin, "Aberto").await?;
    let lost = stage(firm.id, "Perdido").await?;
    simulate_missed_events(&firm, &admin, lost, lost_card, replied_contact).await?;
    let report = follow_ups::sweep(instant("2027-01-04T12:00:00Z")).await?;
    assert_eq!(report, SweepReport { due: 3, cancelled: 6 });
    assert_eq!(
        statuses(&follow_ups_of(firm.id, lost_card).await?),
        vec![("cancelled", Some("lost")); 3]
    );
    assert_eq!(
        statuses(&follow_ups_of(firm.id, replied_card).await?),
        vec![("cancelled", Some("replied")); 3]
    );
    assert!(
        follow_ups_of(firm.id, open_card)
            .await?
            .iter()
            .all(|row| row.status == "due")
    );
    assert_eq!(
        follow_ups::sweep(instant("2027-01-04T13:00:00Z")).await?,
        SweepReport::default()
    );
    Ok(())
}

/// The reminder follows the opportunity's responsible lawyer while it is open, including when a trigger clears an
/// ineligible member (EOAB art. 1º, II).
#[laravel::test]
async fn the_responsible_lawyer_follows_the_opportunity(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded().await?;
    let (_, opportunity) = intake(&app, firm.id, &admin, "Responsável").await?;
    let lawyer_member = member_id(&lawyer, firm.id).await?;
    db::query!(
        "UPDATE follow_ups SET status = 'done', done_by_id = {admin.id}, done_at = now()
            WHERE firm_id = {firm.id} AND opportunity_id = {opportunity} AND sequence = 1"
    )
    .update()
    .await?;
    assign(&app, &admin, opportunity, Some(lawyer_member)).await;
    let rows = follow_ups_of(firm.id, opportunity).await?;
    assert_eq!(
        rows.iter().map(|row| row.responsible_member_id).collect::<Vec<_>>(),
        [None, Some(lawyer_member), Some(lawyer_member)]
    );
    db::query!("UPDATE firm_user SET active = false WHERE firm_id = {firm.id} AND id = {lawyer_member}")
        .update()
        .await?;
    let rows = follow_ups_of(firm.id, opportunity).await?;
    assert!(rows.iter().all(|row| row.responsible_member_id.is_none()));
    Ok(())
}

/// Rule 6: the responsible lawyer or an Administrator completes or cancels; another lawyer and a Collaborator can't,
/// and without a responsible lawyer only Administrators can.
#[laravel::test]
async fn only_the_responsible_lawyer_or_an_administrator_handles_a_follow_up(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, collaborator) = seeded().await?;
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Regra seis").await?;
    let rows = follow_ups_of(firm.id, opportunity).await?;
    let (first, second, third) = (rows[0].id, rows[1].id, rows[2].id);

    assert_unassigned_work_is_refused(&app, first, lawyer.clone(), collaborator.clone()).await;
    complete_first_follow_up(&app, &firm, admin.clone(), contact, opportunity, first).await;
    // Done once: a second completion is refused.
    app.post(format!("{PAGE}/{first}/completion"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_status(422);

    // Assigned to the lawyer: the lawyer and Administrators may act; the Collaborator still can't.
    assign(&app, &admin, opportunity, Some(member_id(&lawyer, firm.id).await?)).await;
    app.post(format!("{PAGE}/{second}/completion"))
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    app.post(format!("{PAGE}/{second}/completion"))
        .acting_as(&lawyer)
        .form([("open_interaction", "1")])
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{contact}?registrar=interacao"));
    lawyer_cancels_third_follow_up(&app, &firm, lawyer.clone(), contact, opportunity, third).await;

    assert_other_responsible_refuses_lawyer(&app, &firm, admin.clone(), lawyer.clone()).await?;
    Ok(())
}

async fn assign_lawyer_and_stagger_due_dates(
    app: &Application,
    firm: &Firm,
    admin: &User,
    lawyer: &User,
    assigned: i64,
) -> laravel::Result<i64> {
    let lawyer_member = member_id(lawyer, firm.id).await?;
    assign(app, admin, assigned, Some(lawyer_member)).await;
    db::query!(
        "UPDATE follow_ups SET due_on = CASE sequence WHEN 1 THEN DATE '2027-03-10' WHEN 2 THEN DATE '2027-03-15'
            ELSE DATE '2027-03-23' END WHERE firm_id = {firm.id}"
    )
    .update()
    .await?;
    Ok(lawyer_member)
}

async fn assert_sweep_runs_once_per_sao_paulo_day() -> laravel::Result<()> {
    // 02:30Z on 10/03 is still 09/03 (23:30) in São Paulo.
    assert_eq!(
        follow_ups::sweep(instant("2027-03-10T02:30:00Z")).await?,
        SweepReport::default()
    );
    let report = follow_ups::sweep(instant("2027-03-10T03:30:00Z")).await?;
    assert_eq!(report, SweepReport { due: 2, cancelled: 0 });
    assert_eq!(
        follow_ups::sweep(instant("2027-03-10T04:30:00Z")).await?,
        SweepReport::default()
    );
    Ok(())
}

async fn load_admin_member_ids(firm: &Firm) -> laravel::Result<Vec<i64>> {
    let admins = db::query!(
        "SELECT member.id FROM firm_user AS member JOIN profiles ON profiles.id = member.profile_id
            WHERE member.firm_id = {firm.id} AND member.active AND profiles.name = 'Administrator' ORDER BY member.id"
    )
    .select_as::<MemberId>()
    .await?
    .into_iter()
    .map(|member| member.id)
    .collect::<Vec<_>>();
    Ok(admins)
}

async fn simulate_missed_events(
    firm: &Firm,
    admin: &User,
    lost: i64,
    lost_card: i64,
    replied_contact: i64,
) -> laravel::Result<()> {
    // Simulate changes whose events never ran.
    db::query!(
        "UPDATE opportunities SET stage_id = {lost}, status = 'lost', lost_at = now(), loss_reason = 'sem_retorno'
            WHERE firm_id = {firm.id} AND id = {lost_card}"
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO contact_interactions (firm_id, contact_id, author_user_id, kind, direction, occurred_at, summary)
            VALUES ({firm.id}, {replied_contact}, {admin.id}, 'whatsapp', 'entrada', now(), 'Resposta.')"
    )
    .statement()
    .await?;
    db::query!("UPDATE follow_ups SET due_on = DATE '2027-01-04' WHERE firm_id = {firm.id}")
        .update()
        .await?;
    // One open follow-up already due when the loss was missed: it is cancelled too.
    db::query!(
        "UPDATE follow_ups SET status = 'due', reminded_at = now()
            WHERE firm_id = {firm.id} AND opportunity_id = {lost_card} AND sequence = 1"
    )
    .update()
    .await?;

    Ok(())
}

async fn assert_unassigned_work_is_refused(app: &Application, first: i64, lawyer: User, collaborator: User) {
    // Unassigned: the lawyer and the Collaborator are refused.
    for user in [&lawyer, &collaborator] {
        app.post(format!("{PAGE}/{first}/completion"))
            .acting_as(user)
            .await
            .assert_forbidden();
        app.post(format!("{PAGE}/{first}/cancellation"))
            .acting_as(user)
            .await
            .assert_forbidden();
    }
}

async fn complete_first_follow_up(
    app: &Application,
    firm: &Firm,
    admin: User,
    contact: i64,
    opportunity: i64,
    first: i64,
) {
    app.post(format!("{PAGE}/{first}/completion"))
        .acting_as(&admin)
        .from(&format!("/erp/crm/contacts/{contact}"))
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{contact}"));
    app.assert_database_has(
        "follow_ups",
        json!({"id": first, "status": "done", "done_by_id": admin.id}),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "user_id": admin.id, "action": "follow_up.done", "subject_id": first,
        "metadata": {"opportunity_id": opportunity, "contact_id": contact, "sequence": 1}}),
    )
    .await;
}

async fn lawyer_cancels_third_follow_up(
    app: &Application,
    firm: &Firm,
    lawyer: User,
    contact: i64,
    opportunity: i64,
    third: i64,
) {
    app.post(format!("{PAGE}/{third}/cancellation"))
        .acting_as(&lawyer)
        .from(PAGE)
        .await
        .assert_redirect_to(PAGE);
    app.assert_database_has(
        "follow_ups",
        json!({"id": third, "status": "cancelled", "cancel_reason": "manual", "cancelled_by_id": lawyer.id}),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "user_id": lawyer.id, "action": "follow_up.cancelled", "subject_id": third,
        "metadata": {"opportunity_id": opportunity, "contact_id": contact, "sequence": 3, "reason": "manual"}}),
    )
    .await;
}

async fn assert_other_responsible_refuses_lawyer(
    app: &Application,
    firm: &Firm,
    admin: User,
    lawyer: User,
) -> laravel::Result<()> {
    // Assigned to someone else: another AutonomousLawyer is refused.
    let (_, other) = intake(app, firm.id, &admin, "Outro responsável").await?;
    assign(app, &admin, other, Some(member_id(&admin, firm.id).await?)).await;
    let other_first = follow_ups_of(firm.id, other).await?[0].id;
    app.post(format!("{PAGE}/{other_first}/cancellation"))
        .acting_as(&lawyer)
        .await
        .assert_forbidden();
    Ok(())
}
