use super::*;

/// Rule 7: intake opens exactly three follow-ups, at the helper's dates from the São Paulo request date, on every
/// intake path (staff triage, website form, chatbot). Opportunities added by hand later get none.
#[laravel::test]
async fn intake_creates_exactly_three_follow_ups(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let (contact, _) = open_intake_follow_ups(&app, &firm, &admin).await?;

    assert_new_opportunity_adds_no_follow_ups(&app, &firm, admin, contact).await?;

    assert_public_forms_open_follow_ups(&app, &firm).await?;
    Ok(())
}

/// Rule 7's cap is in the database: sequence is 1..3 and unique per opportunity.
#[laravel::test]
async fn the_database_allows_at_most_three_per_opportunity(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Limite").await?;
    for sequence in [4_i16, 1, 0] {
        let inserted = db::query!(
            "INSERT INTO follow_ups (firm_id, opportunity_id, contact_id, sequence, due_on)
                VALUES ({firm.id}, {opportunity}, {contact}, {sequence}, DATE '2027-03-10')"
        )
        .statement()
        .await;
        assert!(inserted.is_err(), "sequence {sequence} must be refused");
    }
    assert_eq!(follow_ups_of(firm.id, opportunity).await?.len(), 3);
    Ok(())
}

/// A reply (an inbound entry, not a correction) cancels every open follow-up of the contact in the same transaction.
/// Outbound and internal entries don't.
#[laravel::test]
async fn an_inbound_reply_cancels_the_follow_ups(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Responde").await?;
    let log = |direction: &'static str| {
        app.post(format!("/erp/crm/contacts/{contact}/interactions"))
            .acting_as(&admin)
            .form([
                ("kind", "ligacao"),
                ("direction", direction),
                ("occurred_at", "2026-12-03T09:00"),
                ("summary", "Contato."),
            ])
    };
    log("saida").await.assert_redirect();
    log("interna").await.assert_redirect();
    assert_follow_ups_still_pending(&firm, opportunity).await?;

    // A correction restates an older entry; it is not a new reply (ADR 0022).
    record_correction_entry(&firm, &admin, contact).await?;
    assert_follow_ups_still_pending(&firm, opportunity).await?;

    log("entrada").await.assert_redirect();
    assert_replies_cancel_all_follow_ups(&app, &firm, &admin, contact, opportunity).await?;
    Ok(())
}

/// Rule 7: a lost lead gets no follow-ups; a won one needs none. Reopening never recreates them.
#[laravel::test]
async fn losing_or_winning_cancels_and_reopening_does_not_recreate(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let novo = stage(firm.id, "Novo").await?;
    for (name, target, reason) in [("Perde", "Perdido", "lost"), ("Ganha", "Ganho", "won")] {
        let (_, opportunity) = intake(&app, firm.id, &admin, name).await?;
        let target = stage(firm.id, target).await?;
        let mut data = json!({"stage_id": target});
        if reason == "lost" {
            data["loss_reason"] = json!("sem_retorno");
        }
        app.patch(format!("{BOARD}/oportunidades/{opportunity}/etapa"))
            .acting_as(&admin)
            .json(data)
            .await
            .assert_redirect_to(BOARD);
        assert_eq!(
            statuses(&follow_ups_of(firm.id, opportunity).await?),
            vec![("cancelled", Some(reason)); 3]
        );

        app.patch(format!("{BOARD}/oportunidades/{opportunity}/etapa"))
            .acting_as(&admin)
            .json(json!({"stage_id": novo}))
            .await
            .assert_redirect_to(BOARD);
        let rows = follow_ups_of(firm.id, opportunity).await?;
        assert_eq!(statuses(&rows), vec![("cancelled", Some(reason)); 3]);
    }
    Ok(())
}

/// A failed move rolls the cancellation back with it: both run in one transaction.
#[laravel::test]
async fn cancellation_rolls_back_with_the_triggering_change(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let (_, opportunity) = intake(&app, firm.id, &admin, "Reverte").await?;
    let lost = stage(firm.id, "Perdido").await?;
    let result: laravel::Result<()> = db::transaction(async |_| {
        app::events::OpportunityLost {
            firm_id: firm.id,
            opportunity_id: opportunity,
        }
        .dispatch()
        .await?;
        let cancelled = db::query!(
            "SELECT count(*) FROM follow_ups WHERE firm_id = {firm.id} AND opportunity_id = {opportunity}
                AND status = 'cancelled'"
        )
        .scalar::<i64>()
        .await?;
        assert_eq!(
            cancelled,
            Some(3),
            "the at_dispatch listener runs inside the transaction"
        );
        Err(laravel::abort(500))
    })
    .await;
    assert!(result.is_err());
    assert!(
        follow_ups_of(firm.id, opportunity)
            .await?
            .iter()
            .all(|row| row.status == "pending")
    );
    let _ = lost;
    Ok(())
}

async fn open_intake_follow_ups(app: &Application, firm: &Firm, admin: &User) -> laravel::Result<(i64, i64)> {
    let today = follow_ups::sao_paulo_date(laravel::now().timestamp())?;
    let expected = follow_up_dates(today);
    let (contact, opportunity) = intake(app, firm.id, admin, "Lead com follow-up").await?;
    let rows = follow_ups_of(firm.id, opportunity).await?;
    assert_eq!(rows.iter().map(|row| row.sequence).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(rows.iter().map(|row| row.due_on).collect::<Vec<_>>(), expected);
    assert!(
        rows.iter()
            .all(|row| row.status == "pending" && row.responsible_member_id.is_none())
    );
    for row in &rows {
        app.assert_database_has(
            "activity_log",
            json!({"firm_id": firm.id, "user_id": admin.id, "action": "follow_up.created", "subject_type": "FollowUp",
            "subject_id": row.id, "metadata": {"opportunity_id": opportunity, "contact_id": contact,
            "sequence": row.sequence}}),
        )
        .await;
    }
    Ok((contact, opportunity))
}

async fn assert_new_opportunity_adds_no_follow_ups(
    app: &Application,
    firm: &Firm,
    admin: User,
    contact: i64,
) -> laravel::Result<()> {
    app.post(format!("/erp/crm/contacts/{contact}/opportunities"))
        .acting_as(&admin)
        .form([("title", "Outra demanda"), ("practice_area", "civel")])
        .await
        .assert_redirect();
    assert_eq!(
        db::query!("SELECT count(*) FROM follow_ups WHERE firm_id = {firm.id} AND contact_id = {contact}")
            .scalar::<i64>()
            .await?,
        Some(3)
    );
    Ok(())
}

async fn assert_public_forms_open_follow_ups(app: &Application, firm: &Firm) -> laravel::Result<()> {
    app.post("/contato")
        .from("/contato")
        .form([
            ("first_name", "Paulo"),
            ("last_name", "Lima"),
            ("email", "paulo@example.com"),
            ("phone", "11999990000"),
            ("message", "Mensagem do formulário."),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();
    app.post("/chatbot/leads")
        .from("/")
        .form([
            ("name", "Marina Alves"),
            ("email", "marina@example.com"),
            ("subject", "Consulta"),
            ("description", "Detalhes."),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();
    for email in ["paulo@example.com", "marina@example.com"] {
        let count = db::query!(
            "SELECT count(*) FROM follow_ups
                JOIN contacts ON contacts.firm_id = follow_ups.firm_id AND contacts.id = follow_ups.contact_id
                WHERE follow_ups.firm_id = {firm.id} AND contacts.email = {email} AND follow_ups.status = 'pending'"
        )
        .scalar::<i64>()
        .await?;
        assert_eq!(count, Some(3), "{email}");
    }
    Ok(())
}

async fn assert_follow_ups_still_pending(firm: &Firm, opportunity: i64) -> laravel::Result<()> {
    assert!(
        follow_ups_of(firm.id, opportunity)
            .await?
            .iter()
            .all(|row| row.status == "pending")
    );
    Ok(())
}

async fn record_correction_entry(firm: &Firm, admin: &User, contact: i64) -> laravel::Result<()> {
    ContactInteractionLogged {
        firm_id: firm.id,
        actor_user_id: Some(admin.id),
        contact_id: contact,
        interaction_id: 1,
        direction: "entrada".to_owned(),
        corrects_interaction_id: Some(1),
        opportunity_id: None,
    }
    .dispatch()
    .await?;
    Ok(())
}

async fn assert_replies_cancel_all_follow_ups(
    app: &Application,
    firm: &Firm,
    admin: &User,
    contact: i64,
    opportunity: i64,
) -> laravel::Result<()> {
    let rows = follow_ups_of(firm.id, opportunity).await?;
    assert_eq!(statuses(&rows), vec![("cancelled", Some("replied")); 3]);
    for row in &rows {
        app.assert_database_has(
            "activity_log",
            json!({"firm_id": firm.id, "user_id": admin.id, "action": "follow_up.cancelled", "subject_id": row.id,
            "metadata": {"opportunity_id": opportunity, "contact_id": contact, "sequence": row.sequence,
            "reason": "replied"}}),
        )
        .await;
    }
    Ok(())
}
