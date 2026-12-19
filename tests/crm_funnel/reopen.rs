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
    let board = Board {
        app: &app,
        admin: &admin,
        firm_id: firm.id,
        novo: stage(firm.id, "Novo").await?,
        won: stage(firm.id, "Ganho").await?,
        lost: stage(firm.id, "Perdido").await?,
    };
    board.reopened_lead_loses_triage_text_on_revocation().await?;
    board.won_matter_grounds_art_11_ii_d().await?;
    board.linked_case_keeps_the_client().await?;
    board.legacy_client_without_a_ground_is_cleared().await?;
    board.legacy_client_is_never_demoted().await?;
    Ok(())
}

/// The funnel stages and actors shared by the reopen and revocation scenarios.
struct Board<'a> {
    app: &'a Application,
    admin: &'a User,
    firm_id: i64,
    novo: i64,
    won: i64,
    lost: i64,
}

impl Board<'_> {
    async fn move_to(&self, opportunity: i64, stage_id: i64) {
        move_card(self.app, self.admin, opportunity, stage_id, None).await;
    }

    async fn intake(&self, name: &str) -> laravel::Result<(i64, i64)> {
        intake_with_consent(self.app, self.firm_id, self.admin, name).await
    }

    async fn assert_consent(&self, contact: i64, disposition: &str) {
        self.app
            .assert_database_has(
                "contact_consents",
                json!({"firm_id": self.firm_id, "contact_id": contact, "status": "revoked", "disposition": disposition}),
            )
            .await;
    }

    /// Win → reopen → lose → revoke: no won matter and no case remain, so triage text is cleared.
    async fn reopened_lead_loses_triage_text_on_revocation(&self) -> laravel::Result<()> {
        let firm_id = self.firm_id;
        let (lead, opportunity) = self.intake("Reaberta").await?;
        self.move_to(opportunity, self.won).await;
        self.app
            .assert_database_has(
                "activity_log",
                json!({"firm_id": firm_id, "action": "contact.converted", "subject_id": lead,
                "metadata": {"opportunity_id": opportunity}}),
            )
            .await;
        self.move_to(opportunity, self.novo).await;
        self.app
            .assert_database_has(
                "contacts",
                json!({"firm_id": firm_id, "id": lead, "contact_type": "lead", "status": "active", "legal_basis": "lgpd_7_v"}),
            )
            .await;
        self.app
            .assert_database_has(
                "activity_log",
                json!({"firm_id": firm_id, "action": "contact.reverted_to_lead", "subject_id": lead,
                "metadata": {"opportunity_id": opportunity}}),
            )
            .await;
        move_card(self.app, self.admin, opportunity, self.lost, Some("preco")).await;
        revoke_sensitive(self.app, self.admin, lead).await;
        self.assert_consent(lead, "cleared").await;
        self.app
            .assert_database_has(
                "contacts",
                json!({"firm_id": firm_id, "id": lead, "subject": null, "description": null}),
            )
            .await;
        Ok(())
    }

    /// Win → revoke: a won matter grounds art. 11, II, "d"; reopening one of two won matters keeps the client.
    async fn won_matter_grounds_art_11_ii_d(&self) -> laravel::Result<()> {
        let firm_id = self.firm_id;
        let (client, first) = self.intake("Cliente ganho").await?;
        self.app
            .post(format!("/erp/crm/contacts/{client}/opportunities"))
            .acting_as(self.admin)
            .form([("title", "Segunda matéria"), ("practice_area", "civel")])
            .await
            .assert_redirect();
        let second = db::query!(
            "SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {client} AND id <> {first}"
        )
        .scalar::<i64>()
        .await?
        .unwrap();
        self.move_to(first, self.won).await;
        self.move_to(second, self.won).await;
        self.move_to(first, self.novo).await;
        self.app
            .assert_database_has(
                "contacts",
                json!({"firm_id": firm_id, "id": client, "contact_type": "client", "status": "converted"}),
            )
            .await;
        revoke_sensitive(self.app, self.admin, client).await;
        self.assert_consent(client, "retained_art_11_ii_d").await;
        Ok(())
    }

    /// A linked case keeps the client after reopening and retains the text on revocation.
    async fn linked_case_keeps_the_client(&self) -> laravel::Result<()> {
        let firm_id = self.firm_id;
        let (litigant, matter) = self.intake("Com processo").await?;
        create!(LegalCase::factory() {
            firm_id: firm_id,
            contact_id: Some(litigant),
        })
        .await?;
        self.move_to(matter, self.won).await;
        self.move_to(matter, self.novo).await;
        self.app
            .assert_database_has(
                "contacts",
                json!({"firm_id": firm_id, "id": litigant, "contact_type": "client"}),
            )
            .await;
        revoke_sensitive(self.app, self.admin, litigant).await;
        self.assert_consent(litigant, "retained_art_11_ii_d").await;
        Ok(())
    }

    /// A client registered outside the funnel, with no won matter and no case, has no art. 11, II, "d" ground:
    /// revocation clears its triage text and interaction summaries.
    async fn legacy_client_without_a_ground_is_cleared(&self) -> laravel::Result<()> {
        let firm_id = self.firm_id;
        let (legacy_client, _) = self.intake("Cliente antigo").await?;
        db::query!("UPDATE contacts SET contact_type = 'client', status = 'active' WHERE id = {legacy_client}")
            .update()
            .await?;
        self.app
            .post(format!("/erp/crm/contacts/{legacy_client}/interactions"))
            .acting_as(self.admin)
            .form([
                ("kind", "nota"),
                ("direction", "interna"),
                ("occurred_at", "2026-12-03T09:00"),
                ("summary", "Resumo jurídico"),
            ])
            .await
            .assert_redirect();
        revoke_sensitive(self.app, self.admin, legacy_client).await;
        self.assert_consent(legacy_client, "cleared").await;
        self.app
            .assert_database_missing(
                "contact_interactions",
                json!({"firm_id": firm_id, "contact_id": legacy_client, "summary_cleared_by_id": null}),
            )
            .await;
        Ok(())
    }

    /// A client created outside the funnel is never demoted by a reopen.
    async fn legacy_client_is_never_demoted(&self) -> laravel::Result<()> {
        let firm_id = self.firm_id;
        let legacy = create!(Contact::factory() { firm_id: firm_id, contact_type: "client", status: "active" }).await?;
        let legacy_id = legacy.id;
        let novo_stage = self.novo;
        let legacy_card = db::query!(
            "INSERT INTO opportunities (firm_id, contact_id, stage_id, title)
            VALUES ({firm_id}, {legacy_id}, {novo_stage}, 'Matéria') RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .unwrap();
        self.move_to(legacy_card, self.won).await;
        self.move_to(legacy_card, self.novo).await;
        self.app
            .assert_database_has(
                "contacts",
                json!({"firm_id": firm_id, "id": legacy_id, "contact_type": "client", "status": "active"}),
            )
            .await;
        Ok(())
    }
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

    let created = create_reserved_opportunity(&app, &admin, firm.id, contact).await?;
    assert_opportunity_logs(&app, &admin, firm.id, (contact, created), (novo, member)).await;
    let (added, proposal) = edit_funnel_stages(&app, &admin, firm.id).await?;
    assert_stage_logs(&app, &admin, firm.id, added, proposal).await;
    let leaked = db::query!(
        "SELECT count(*) FROM activity_log WHERE firm_id = {firm.id}
            AND (metadata::text ILIKE '%reservad%' OR metadata::text ILIKE '%renomeada%')"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(leaked, Some(0));
    Ok(())
}

async fn create_reserved_opportunity(
    app: &Application,
    admin: &User,
    firm_id: i64,
    contact: i64,
) -> laravel::Result<i64> {
    app.post(format!("/erp/crm/contacts/{contact}/opportunities"))
        .acting_as(admin)
        .form([("title", "Título reservado"), ("practice_area", "civel")])
        .await
        .assert_redirect();
    Ok(
        db::query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND title = 'Título reservado'")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn assert_opportunity_logs(
    app: &Application,
    admin: &User,
    firm_id: i64,
    (contact, created): (i64, i64),
    (novo, member): (i64, i64),
) {
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm_id, "user_id": admin.id, "action": "opportunity.created", "subject_id": created,
        "metadata": {"contact_id": contact, "stage_id": novo, "responsible_member_id": null}}),
    )
    .await;
    app.patch(format!("{BOARD}/oportunidades/{created}"))
        .acting_as(admin)
        .json(json!({"title": "Outro título reservado", "practice_area": "civel", "responsible_member_id": member}))
        .await
        .assert_redirect();
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm_id, "user_id": admin.id, "action": "opportunity.updated", "subject_id": created,
        "metadata": {"contact_id": contact, "from_responsible_member_id": null, "to_responsible_member_id": member}}),
    )
    .await;

    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm_id, "user_id": admin.id, "action": "opportunity.reassigned", "subject_id": created,
        "metadata": {"from_responsible_member_id": null, "to_responsible_member_id": member}}),
    )
    .await;
}

/// Adds, renames, moves and removes a stage. Returns the removed stage and the stage it swapped with.
async fn edit_funnel_stages(app: &Application, admin: &User, firm_id: i64) -> laravel::Result<(i64, i64)> {
    app.post(format!("{BOARD}/etapas"))
        .acting_as(admin)
        .form([("name", "Etapa reservada")])
        .await
        .assert_redirect_to(BOARD);
    let added = stage(firm_id, "Etapa reservada").await?;
    app.patch(format!("{BOARD}/etapas/{added}"))
        .acting_as(admin)
        .form([("name", "Etapa renomeada")])
        .await
        .assert_redirect_to(BOARD);
    app.patch(format!("{BOARD}/etapas/{added}/posicao"))
        .acting_as(admin)
        .form([("direction", "earlier")])
        .await
        .assert_redirect_to(BOARD);
    let proposal = stage(firm_id, "Proposta enviada").await?;
    app.delete(format!("{BOARD}/etapas/{added}"))
        .acting_as(admin)
        .await
        .assert_redirect_to(BOARD);
    Ok((added, proposal))
}

async fn assert_stage_logs(app: &Application, admin: &User, firm_id: i64, added: i64, proposal: i64) {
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
            json!({"firm_id": firm_id, "user_id": admin.id, "action": action, "subject_type": "FunnelStage",
            "subject_id": added, "metadata": metadata}),
        )
        .await;
    }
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
    age_outcomes(firm.id, (won, lost), (recent, old, old_loss, open)).await?;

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

/// Two won cards sit on either side of the 90-day window; one old loss and one old open card fall outside it.
async fn age_outcomes(
    firm_id: i64,
    (won, lost): (i64, i64),
    (recent, old, old_loss, open): (i64, i64, i64, i64),
) -> laravel::Result<()> {
    for (id, days) in [(recent, 89), (old, 91)] {
        db::query!(
            "UPDATE opportunities SET stage_id = {won}, status = 'won',
                won_at = now() - make_interval(days => {days}::int) WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
    }
    db::query!(
        "UPDATE opportunities SET stage_id = {lost}, status = 'lost', loss_reason = 'preco',
            lost_at = now() - interval '200 days', created_at = now() - interval '400 days'
            WHERE firm_id = {firm_id} AND id = {old_loss}"
    )
    .update()
    .await?;
    db::query!("UPDATE opportunities SET created_at = now() - interval '400 days' WHERE id = {open}")
        .update()
        .await?;
    Ok(())
}
