use app::models::{Contact, FirmUser, LegalCase, User};
use laravel::testing::prelude::*;
use laravel::{db, model::create};

use super::{BOARD, intake, seeded, stage};

async fn intake_with_consent(app: &Application, firm_id: i64, user: &User, name: &str) -> laravel::Result<(i64, i64)> {
    app.post("/erp/crm/contacts")
        .acting_as(user)
        .form([
            ("name", name),
            ("subject", "Consulta"),
            ("description", "Descrição"),
            ("channel", "telefone"),
            ("service_sensitive_data", "1"),
            ("consent_text_version", "2026-12-04.v1"),
        ])
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.eq(name))
        .first_or_fail()
        .await?;
    let contact_id = contact.id;
    let opportunity =
        db::query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    Ok((contact_id, opportunity))
}

async fn move_card(app: &Application, user: &User, opportunity: i64, stage_id: i64, reason: Option<&str>) {
    let mut data = json!({"stage_id": stage_id});
    if let Some(reason) = reason {
        data["loss_reason"] = json!(reason);
    }
    app.patch(format!("{BOARD}/oportunidades/{opportunity}/etapa"))
        .acting_as(user)
        .json(data)
        .await
        .assert_redirect_to(BOARD);
}

async fn revoke_sensitive(app: &Application, user: &User, contact: i64) {
    app.delete(format!("/erp/crm/contacts/{contact}/consents/service_sensitive_data"))
        .acting_as(user)
        .await
        .assert_redirect();
}

#[laravel::test]
async fn funnel_reopen_and_revocation_follow_the_facts_not_the_contact_type(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded().await?;
    let novo = stage(firm.id, "Novo").await?;
    let won = stage(firm.id, "Ganho").await?;
    let lost = stage(firm.id, "Perdido").await?;

    // Win → reopen → lose → revoke: no won matter and no case remain, so triage text is cleared.
    let (lead, opportunity) = intake_with_consent(&app, firm.id, &admin, "Reaberta").await?;
    move_card(&app, &admin, opportunity, won, None).await;
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "action": "contact.converted", "subject_id": lead,
        "metadata": {"opportunity_id": opportunity}}),
    )
    .await;
    move_card(&app, &admin, opportunity, novo, None).await;
    app.assert_database_has(
        "contacts",
        json!({"firm_id": firm.id, "id": lead, "contact_type": "lead", "status": "active", "legal_basis": "lgpd_7_v"}),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "action": "contact.reverted_to_lead", "subject_id": lead,
        "metadata": {"opportunity_id": opportunity}}),
    )
    .await;
    move_card(&app, &admin, opportunity, lost, Some("preco")).await;
    revoke_sensitive(&app, &admin, lead).await;
    app.assert_database_has(
        "contact_consents",
        json!({"firm_id": firm.id, "contact_id": lead, "status": "revoked", "disposition": "cleared"}),
    )
    .await;
    app.assert_database_has(
        "contacts",
        json!({"firm_id": firm.id, "id": lead, "subject": null, "description": null}),
    )
    .await;

    // Win → revoke: a won matter grounds art. 11, II, "d"; reopening one of two won matters keeps the client.
    let (client, first) = intake_with_consent(&app, firm.id, &admin, "Cliente ganho").await?;
    app.post(format!("/erp/crm/contacts/{client}/opportunities"))
        .acting_as(&admin)
        .form([("title", "Segunda matéria"), ("practice_area", "civel")])
        .await
        .assert_redirect();
    let second = db::query!(
        "SELECT id FROM opportunities WHERE firm_id = {firm.id} AND contact_id = {client} AND id <> {first}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    move_card(&app, &admin, first, won, None).await;
    move_card(&app, &admin, second, won, None).await;
    move_card(&app, &admin, first, novo, None).await;
    app.assert_database_has(
        "contacts",
        json!({"firm_id": firm.id, "id": client, "contact_type": "client", "status": "converted"}),
    )
    .await;
    revoke_sensitive(&app, &admin, client).await;
    app.assert_database_has(
        "contact_consents",
        json!({"firm_id": firm.id, "contact_id": client, "status": "revoked", "disposition": "retained_art_11_ii_d"}),
    )
    .await;

    // A linked case keeps the client after reopening and retains the text on revocation.
    let (litigant, matter) = intake_with_consent(&app, firm.id, &admin, "Com processo").await?;
    create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(litigant),
    })
    .await?;
    move_card(&app, &admin, matter, won, None).await;
    move_card(&app, &admin, matter, novo, None).await;
    app.assert_database_has(
        "contacts",
        json!({"firm_id": firm.id, "id": litigant, "contact_type": "client"}),
    )
    .await;
    revoke_sensitive(&app, &admin, litigant).await;
    app.assert_database_has(
        "contact_consents",
        json!({"firm_id": firm.id, "contact_id": litigant, "status": "revoked", "disposition": "retained_art_11_ii_d"}),
    )
    .await;
    // A client registered outside the funnel, with no won matter and no case, has no art. 11, II, "d" ground:
    // revocation clears its triage text and interaction summaries.
    let (legacy_client, _) = intake_with_consent(&app, firm.id, &admin, "Cliente antigo").await?;
    db::query!("UPDATE contacts SET contact_type = 'client', status = 'active' WHERE id = {legacy_client}")
        .update()
        .await?;
    app.post(format!("/erp/crm/contacts/{legacy_client}/interactions"))
        .acting_as(&admin)
        .form([
            ("kind", "nota"),
            ("direction", "interna"),
            ("occurred_at", "2026-12-03T09:00"),
            ("summary", "Resumo jurídico"),
        ])
        .await
        .assert_redirect();
    revoke_sensitive(&app, &admin, legacy_client).await;
    app.assert_database_has(
        "contact_consents",
        json!({"firm_id": firm.id, "contact_id": legacy_client, "status": "revoked", "disposition": "cleared"}),
    )
    .await;
    app.assert_database_missing(
        "contact_interactions",
        json!({"firm_id": firm.id, "contact_id": legacy_client, "summary_cleared_by_id": null}),
    )
    .await;

    // A client created outside the funnel is never demoted by a reopen.
    let legacy = create!(Contact::factory() { firm_id: firm.id, contact_type: "client", status: "active" }).await?;
    let legacy_id = legacy.id;
    let novo_stage = novo;
    let legacy_card = db::query!(
        "INSERT INTO opportunities (firm_id, contact_id, stage_id, title)
            VALUES ({firm.id}, {legacy_id}, {novo_stage}, 'Matéria') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    move_card(&app, &admin, legacy_card, won, None).await;
    move_card(&app, &admin, legacy_card, novo, None).await;
    app.assert_database_has(
        "contacts",
        json!({"firm_id": firm.id, "id": legacy_id, "contact_type": "client", "status": "active"}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn funnel_logs_opportunity_and_stage_changes_with_ids_only(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded().await?;
    let (contact, intake_card) = intake(&app, firm.id, &admin, "Registro").await?;
    let member = FirmUser::active_in_firm(admin.id, firm.id).await?.unwrap().id;
    let novo = stage(firm.id, "Novo").await?;
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "action": "opportunity.created", "subject_id": intake_card}),
    )
    .await;

    app.post(format!("/erp/crm/contacts/{contact}/opportunities"))
        .acting_as(&admin)
        .form([("title", "Título reservado"), ("practice_area", "civel")])
        .await
        .assert_redirect();
    let created = db::query!("SELECT id FROM opportunities WHERE firm_id = {firm.id} AND title = 'Título reservado'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "user_id": admin.id, "action": "opportunity.created", "subject_id": created,
        "metadata": {"contact_id": contact, "stage_id": novo, "responsible_member_id": null}}),
    )
    .await;
    app.patch(format!("{BOARD}/oportunidades/{created}"))
        .acting_as(&admin)
        .json(json!({"title": "Outro título reservado", "practice_area": "civel", "responsible_member_id": member}))
        .await
        .assert_redirect();
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "user_id": admin.id, "action": "opportunity.updated", "subject_id": created,
        "metadata": {"contact_id": contact, "from_responsible_member_id": null, "to_responsible_member_id": member}}),
    )
    .await;

    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "user_id": admin.id, "action": "opportunity.reassigned", "subject_id": created,
        "metadata": {"from_responsible_member_id": null, "to_responsible_member_id": member}}),
    )
    .await;

    app.post(format!("{BOARD}/etapas"))
        .acting_as(&admin)
        .form([("name", "Etapa reservada")])
        .await
        .assert_redirect_to(BOARD);
    let added = stage(firm.id, "Etapa reservada").await?;
    app.patch(format!("{BOARD}/etapas/{added}"))
        .acting_as(&admin)
        .form([("name", "Etapa renomeada")])
        .await
        .assert_redirect_to(BOARD);
    app.patch(format!("{BOARD}/etapas/{added}/posicao"))
        .acting_as(&admin)
        .form([("direction", "earlier")])
        .await
        .assert_redirect_to(BOARD);
    let proposal = stage(firm.id, "Proposta enviada").await?;
    app.delete(format!("{BOARD}/etapas/{added}"))
        .acting_as(&admin)
        .await
        .assert_redirect_to(BOARD);
    for (action, metadata) in [
        ("funnel_stage.created", json!({"position": 4})),
        ("funnel_stage.renamed", json!({})),
        (
            "funnel_stage.reordered",
            json!({"from_position": 4, "to_position": 3, "swapped_with_stage_id": proposal}),
        ),
        ("funnel_stage.removed", json!({"position": 3})),
    ] {
        app.assert_database_has(
            "activity_log",
            json!({"firm_id": firm.id, "user_id": admin.id, "action": action, "subject_type": "FunnelStage",
            "subject_id": added, "metadata": metadata}),
        )
        .await;
    }
    let leaked = db::query!(
        "SELECT count(*) FROM activity_log WHERE firm_id = {firm.id}
            AND (metadata::text ILIKE '%reservad%' OR metadata::text ILIKE '%renomeada%')"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(leaked, Some(0));
    Ok(())
}

#[laravel::test]
async fn funnel_board_shows_recent_outcomes_and_counts_older_ones(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded().await?;
    let won = stage(firm.id, "Ganho").await?;
    let lost = stage(firm.id, "Perdido").await?;
    let mut cards = Vec::new();
    for name in ["Recente", "Antiga", "Perda antiga", "Aberta"] {
        cards.push(intake(&app, firm.id, &admin, name).await?.1);
    }
    let (recent, old, old_loss, open) = (cards[0], cards[1], cards[2], cards[3]);
    for (id, days) in [(recent, 89), (old, 91)] {
        db::query!(
            "UPDATE opportunities SET stage_id = {won}, status = 'won',
                won_at = now() - make_interval(days => {days}::int) WHERE firm_id = {firm.id} AND id = {id}"
        )
        .update()
        .await?;
    }
    db::query!(
        "UPDATE opportunities SET stage_id = {lost}, status = 'lost', loss_reason = 'preco',
            lost_at = now() - interval '200 days', created_at = now() - interval '400 days'
            WHERE firm_id = {firm.id} AND id = {old_loss}"
    )
    .update()
    .await?;
    db::query!("UPDATE opportunities SET created_at = now() - interval '400 days' WHERE id = {open}")
        .update()
        .await?;

    let response = app.get(BOARD).acting_as(&admin).await;
    let page = response.assert_ok().assert_inertia();
    let props = page.page().props.clone();
    let ids: Vec<i64> = props["opportunities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|card| card["id"].as_i64().unwrap())
        .collect();
    assert!(ids.contains(&recent) && ids.contains(&open));
    assert!(!ids.contains(&old) && !ids.contains(&old_loss));
    let older = props["older_outcomes"].as_array().unwrap();
    let count_for = |stage_id: i64| -> i64 {
        older
            .iter()
            .filter(|row| row["stage_id"].as_i64() == Some(stage_id))
            .map(|row| row["count"].as_i64().unwrap())
            .sum()
    };
    assert_eq!((count_for(won), count_for(lost)), (1, 1));
    assert_eq!(older[0]["practice_area"], json!("outro"));
    Ok(())
}
