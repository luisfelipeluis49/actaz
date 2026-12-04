use app::events::{OpportunityLost, OpportunityStageChanged, OpportunityWon};
use app::models::{Contact, Firm, FirmUser, LegalCase, Permission, ProfilePermission, User};
use app::seeders;
use laravel::testing::prelude::*;
use laravel::{db, event, model::create};

const BOARD: &str = "/erp/crm/funil";

async fn seeded(app: &Application) -> laravel::Result<(Firm, User, User)> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    Ok((firm, admin, collaborator))
}

async fn stage(firm_id: i64, name: &str) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT id FROM funnel_stages WHERE firm_id = {firm_id} AND name = {name}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

async fn intake(app: &Application, firm_id: i64, user: &User, name: &str) -> laravel::Result<(i64, i64)> {
    app.post("/erp/crm/contacts")
        .acting_as(user)
        .form([("name", name), ("email", "lead@example.test")])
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

#[laravel::test]
async fn funnel_moves_validate_loss_convert_and_reopen(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded(&app).await?;
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Pessoa de teste").await?;
    let initial = stage(firm.id, "Novo").await?;
    let lost = stage(firm.id, "Perdido").await?;
    let won = stage(firm.id, "Ganho").await?;
    let path = format!("{BOARD}/oportunidades/{opportunity}/etapa");
    let events = event::fake()
        .only::<OpportunityStageChanged>()
        .only::<OpportunityLost>()
        .only::<OpportunityWon>();
    // LGPD art. 6º I and III: only the predefined categories are accepted as loss reasons.
    for value in [None, Some("free text")] {
        let mut data = json!({"stage_id": lost});
        if let Some(value) = value {
            data["loss_reason"] = json!(value);
        }
        app.patch(&path).acting_as(&admin).json(data).await.assert_status(422);
    }
    events.assert_nothing_dispatched();

    app.patch(&path)
        .acting_as(&admin)
        .form([("stage_id", lost.to_string()), ("loss_reason", "preco".to_owned())])
        .await
        .assert_redirect_to(BOARD);
    events.assert_dispatched_where::<OpportunityLost>(|event| {
        event.firm_id == firm.id && event.opportunity_id == opportunity
    });
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm.id, "id": opportunity, "status": "lost", "loss_reason": "preco"}),
    )
    .await;
    assert!(
        db::query!("SELECT lost_at IS NOT NULL FROM opportunities WHERE firm_id = {firm.id} AND id = {opportunity}")
            .scalar::<bool>()
            .await?
            .unwrap()
    );

    drop(events);
    app.patch(&path)
        .acting_as(&admin)
        .form([("stage_id", initial.to_string())])
        .await
        .assert_redirect_to(BOARD);
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm.id, "id": opportunity, "status": "open", "lost_at": null, "loss_reason": null}),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "action": "opportunity.stage_changed", "subject_id": opportunity}),
    )
    .await;

    let events = event::fake();
    app.patch(&path)
        .acting_as(&admin)
        .form([("stage_id", won.to_string())])
        .await
        .assert_redirect_to(BOARD);
    events.assert_dispatched_where::<OpportunityWon>(|event| event.opportunity_id == opportunity);
    events.assert_dispatched_where::<OpportunityStageChanged>(|event| {
        event.from_stage_id == initial && event.to_stage_id == won
    });
    app.assert_database_has(
        "contacts",
        json!({"firm_id": firm.id, "id": contact, "contact_type": "client", "status": "converted",
        "legal_basis": "lgpd_7_v"}),
    )
    .await;
    assert!(
        db::query!("SELECT won_at IS NOT NULL FROM opportunities WHERE firm_id = {firm.id} AND id = {opportunity}")
            .scalar::<bool>()
            .await?
            .unwrap()
    );
    app.patch(&path)
        .acting_as(&admin)
        .form([("stage_id", initial.to_string())])
        .await
        .assert_redirect_to(BOARD);
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm.id, "id": opportunity, "status": "open", "won_at": null}),
    )
    .await;
    // Reopening the only won matter of a contact without a case undoes the conversion.
    app.assert_database_has(
        "contacts",
        json!({"firm_id": firm.id, "id": contact, "contact_type": "lead", "status": "active", "legal_basis": "lgpd_7_v"}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn funnel_scopes_board_stages_opportunities_and_interactions(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded(&app).await?;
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
    let (local_contact, local) = intake(&app, firm.id, &admin, "Local").await?;
    let (foreign_contact, foreign) = intake(&app, foreign_firm.id, &foreign_admin, "Outro escritório").await?;
    let foreign_stage = stage(foreign_firm.id, "Novo").await?;

    app.get(BOARD)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/Funnel")
        .has_count("opportunities", 1)
        .equals("opportunities.0.id", local)
        .equals("opportunities.0.age_days", 0);
    app.get(format!("/erp/crm/contacts/{foreign_contact}"))
        .acting_as(&admin)
        .await
        .assert_not_found();
    app.patch(format!("{BOARD}/oportunidades/{foreign}/etapa"))
        .acting_as(&admin)
        .form([("stage_id", foreign_stage.to_string())])
        .await
        .assert_not_found();
    app.patch(format!("{BOARD}/oportunidades/{local}/etapa"))
        .acting_as(&admin)
        .form([("stage_id", foreign_stage.to_string())])
        .await
        .assert_not_found();
    app.patch(format!("{BOARD}/etapas/{foreign_stage}"))
        .acting_as(&admin)
        .form([("name", "Outro nome")])
        .await
        .assert_not_found();
    app.patch(format!("{BOARD}/oportunidades/{foreign}"))
        .acting_as(&admin)
        .form([("title", "Teste"), ("practice_area", "outro")])
        .await
        .assert_not_found();

    for (id, valid) in [(foreign, false), (local, true)] {
        let response = app
            .post(format!("/erp/crm/contacts/{local_contact}/interactions"))
            .acting_as(&admin)
            .form([
                ("kind", "agendamento"),
                ("direction", "interna"),
                ("occurred_at", "2026-12-03T09:00"),
                ("summary", "Horário confirmado."),
                ("opportunity_id", &id.to_string()),
            ])
            .await;
        if valid {
            response.assert_redirect();
        } else {
            response.assert_not_found();
        }
    }
    app.assert_database_has(
        "contact_interactions",
        json!({"firm_id": firm.id, "contact_id": local_contact, "opportunity_id": local}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn funnel_roles_and_stage_invariants(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = seeded(&app).await?;
    let (_, opportunity) = intake(&app, firm.id, &admin, "Teste de acesso").await?;
    let movement = format!("{BOARD}/oportunidades/{opportunity}/etapa");
    let lost = stage(firm.id, "Perdido").await?;
    let won = stage(firm.id, "Ganho").await?;
    let proposal = stage(firm.id, "Proposta enviada").await?;
    let novo = stage(firm.id, "Novo").await?;
    let membership = FirmUser::active_in_firm(collaborator.id, firm.id).await?.unwrap();
    let permission = Permission::query()
        .filter(Permission::key.eq("crm.funnel.manage"))
        .first_or_fail()
        .await?;
    app.get(BOARD)
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can_move", false);
    create!(ProfilePermission {
        profile_id: membership.profile_id,
        permission_id: permission.id
    })
    .await?;

    // EOAB art. 1º II: granting a permission does not make a Collaborator a lawyer.
    for id in [lost, won, proposal] {
        app.patch(&movement)
            .acting_as(&collaborator)
            .form([("stage_id", id.to_string())])
            .await
            .assert_forbidden();
    }
    app.patch(format!("{BOARD}/oportunidades/{opportunity}"))
        .acting_as(&collaborator)
        .form([("title", "Rótulo"), ("practice_area", "civel")])
        .await
        .assert_forbidden();
    app.patch(format!("{BOARD}/oportunidades/{opportunity}"))
        .acting_as(&admin)
        .json(json!({"title": "Rótulo", "practice_area": "civel", "responsible_member_id": membership.id}))
        .await
        .assert_status(422);
    app.post(format!("{BOARD}/etapas"))
        .acting_as(&collaborator)
        .form([("name", "Nova etapa")])
        .await
        .assert_forbidden();

    for id in [lost, won, novo] {
        app.delete(format!("{BOARD}/etapas/{id}"))
            .acting_as(&admin)
            .json(json!({}))
            .await
            .assert_status(422);
    }
    app.post(format!("{BOARD}/etapas"))
        .acting_as(&admin)
        .form([("name", "Retorno")])
        .await
        .assert_redirect_to(BOARD);
    let added = stage(firm.id, "Retorno").await?;
    app.patch(format!("{BOARD}/etapas/{added}/posicao"))
        .acting_as(&admin)
        .form([("direction", "earlier")])
        .await
        .assert_redirect_to(BOARD);
    app.get(BOARD)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("stages.3.name", "Retorno");
    app.delete(format!("{BOARD}/etapas/{added}"))
        .acting_as(&admin)
        .await
        .assert_redirect_to(BOARD);
    Ok(())
}

#[laravel::test]
async fn funnel_public_intake_opens_a_generic_card_in_the_first_open_stage(app: Application) -> laravel::Result<()> {
    let (firm, _, _) = seeded(&app).await?;
    // LGPD art. 6º III: the card title never repeats the requester's subject or description.
    app.post("/chatbot/leads")
        .from("/")
        .form([
            ("name", "Marina Alves"),
            ("email", "marina@example.com"),
            ("subject", "Assunto sigiloso"),
            ("description", "Detalhes da triagem."),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();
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

    let novo = stage(firm.id, "Novo").await?;
    for email in ["marina@example.com", "paulo@example.com"] {
        let contact = Contact::query()
            .filter(Contact::firm_id.eq(firm.id) & Contact::email.eq(email))
            .first_or_fail()
            .await?;
        let contact_id = contact.id;
        let rows = db::query!(
            "SELECT title FROM opportunities
                WHERE firm_id = {firm.id} AND contact_id = {contact_id} AND stage_id = {novo} AND status = 'open'"
        )
        .scalar::<String>()
        .await?;
        assert_eq!(rows.as_deref(), Some("Atendimento inicial"));
    }
    Ok(())
}

#[laravel::test]
async fn funnel_rejects_foreign_contacts_and_stage_changes_before_validation(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = seeded(&app).await?;
    let foreign_firm = create!(Firm::factory() {}).await?;
    let foreign_contact = create!(Contact::factory() { firm_id: foreign_firm.id }).await?;
    let foreign_stage = stage(foreign_firm.id, "Triagem").await?;

    // AGENTS.md §5.1: another firm's records answer 404 even when the payload is invalid.
    app.post(format!("/erp/crm/contacts/{}/opportunities", foreign_contact.id))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_not_found();
    app.patch(format!("{BOARD}/etapas/{foreign_stage}/posicao"))
        .acting_as(&admin)
        .json(json!({"direction": "sideways"}))
        .await
        .assert_not_found();
    app.delete(format!("{BOARD}/etapas/{foreign_stage}"))
        .acting_as(&admin)
        .await
        .assert_not_found();
    app.patch(format!("{BOARD}/etapas/{foreign_stage}"))
        .acting_as(&admin)
        .json(json!({}))
        .await
        .assert_not_found();
    app.assert_database_has(
        "funnel_stages",
        json!({"firm_id": foreign_firm.id, "id": foreign_stage, "name": "Triagem"}),
    )
    .await;

    let (contact, _) = intake(&app, firm.id, &admin, "Nova matéria").await?;
    app.post(format!("/erp/crm/contacts/{contact}/opportunities"))
        .acting_as(&admin)
        .form([("title", "Revisão contratual"), ("practice_area", "empresarial")])
        .await
        .assert_redirect_to(format!("/erp/crm/contacts/{contact}"));
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm.id, "contact_id": contact, "title": "Revisão contratual",
        "practice_area": "empresarial", "status": "open"}),
    )
    .await;
    app.get(format!("/erp/crm/contacts/{contact}"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("opportunities", 2)
        .equals("opportunities.0.title", "Revisão contratual")
        .equals("can_edit_opportunities", true);
    app.get(format!("/erp/crm/contacts/{contact}"))
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("opportunities", 2)
        .equals("can_edit_opportunities", false)
        .has_count("opportunity_members", 0);
    Ok(())
}

#[laravel::test]
async fn funnel_lets_collaborators_move_only_administrative_stages(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = seeded(&app).await?;
    let (_, opportunity) = intake(&app, firm.id, &admin, "Agendamento").await?;
    let path = format!("{BOARD}/oportunidades/{opportunity}/etapa");
    let triagem = stage(firm.id, "Triagem").await?;
    let lost = stage(firm.id, "Perdido").await?;

    // Viewing the board needs crm.contacts.view; moving needs crm.funnel.manage.
    app.get(BOARD)
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can_move", false)
        .equals("can_manage_stages", false);
    app.patch(&path)
        .acting_as(&collaborator)
        .form([("stage_id", triagem.to_string())])
        .await
        .assert_forbidden();

    let membership = FirmUser::active_in_firm(collaborator.id, firm.id).await?.unwrap();
    let permission = Permission::query()
        .filter(Permission::key.eq("crm.funnel.manage"))
        .first_or_fail()
        .await?;
    create!(ProfilePermission {
        profile_id: membership.profile_id,
        permission_id: permission.id
    })
    .await?;
    // EOAB art. 1º II: scheduling and triage logistics stay open to non-lawyers.
    app.patch(&path)
        .acting_as(&collaborator)
        .form([("stage_id", triagem.to_string())])
        .await
        .assert_redirect_to(BOARD);
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm.id, "id": opportunity, "stage_id": triagem}),
    )
    .await;

    // A loss reason belongs only to a move into the lost stage.
    let novo = stage(firm.id, "Novo").await?;
    app.patch(&path)
        .acting_as(&admin)
        .json(json!({"stage_id": novo, "loss_reason": "preco"}))
        .await
        .assert_status(422);
    app.patch(&path)
        .acting_as(&admin)
        .json(json!({"stage_id": lost, "loss_reason": "Cliente difícil"}))
        .await
        .assert_status(422);
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm.id, "id": opportunity, "stage_id": triagem, "loss_reason": null}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn funnel_seeds_default_stages_for_new_firms(_app: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let firm_id = firm.id;
    let names = db::query!(
        "SELECT string_agg(name || ':' || kind, ',' ORDER BY kind <> 'open', kind = 'lost', position)
            FROM funnel_stages WHERE firm_id = {firm_id}"
    )
    .scalar::<String>()
    .await?;
    assert_eq!(
        names.as_deref(),
        Some("Novo:open,Triagem:open,Reunião:open,Proposta enviada:open,Ganho:won,Perdido:lost")
    );
    // A second won stage violates the one-terminal-per-kind invariant.
    let duplicate = db::query!(
        "INSERT INTO funnel_stages (firm_id, name, position, kind) VALUES ({firm_id}, 'Outro ganho', 9, 'won')"
    )
    .statement()
    .await;
    assert!(duplicate.is_err());
    Ok(())
}

#[laravel::test]
async fn funnel_rejects_blank_stage_names_and_titles(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded(&app).await?;
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Espaços").await?;
    let novo = stage(firm.id, "Novo").await?;
    app.post(format!("{BOARD}/etapas"))
        .acting_as(&admin)
        .json(json!({"name": "   "}))
        .await
        .assert_status(422);
    app.patch(format!("{BOARD}/etapas/{novo}"))
        .acting_as(&admin)
        .json(json!({"name": "   "}))
        .await
        .assert_status(422);
    app.post(format!("/erp/crm/contacts/{contact}/opportunities"))
        .acting_as(&admin)
        .json(json!({"title": "   ", "practice_area": "civel"}))
        .await
        .assert_status(422);
    app.patch(format!("{BOARD}/oportunidades/{opportunity}"))
        .acting_as(&admin)
        .json(json!({"title": "   ", "practice_area": "civel"}))
        .await
        .assert_status(422);
    Ok(())
}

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
    let (firm, admin, _) = seeded(&app).await?;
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
    let (firm, admin, _) = seeded(&app).await?;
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
    let (firm, admin, _) = seeded(&app).await?;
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

#[laravel::test]
async fn funnel_interactions_resolve_the_opportunity_before_validation(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded(&app).await?;
    let (contact, _) = intake(&app, firm.id, &admin, "Primeiro").await?;
    let (_, other_contacts_card) = intake(&app, firm.id, &admin, "Segundo").await?;
    // AGENTS.md §5.1: an unknown or foreign opportunity answers 404 even when the payload is invalid.
    for id in [other_contacts_card, i64::MAX] {
        app.post(format!("/erp/crm/contacts/{contact}/interactions"))
            .acting_as(&admin)
            .json(json!({"kind": "invalido", "summary": "", "opportunity_id": id}))
            .await
            .assert_not_found();
    }
    Ok(())
}

#[laravel::test]
async fn funnel_stage_names_are_unique_per_firm_ignoring_case_and_accents(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded(&app).await?;
    let novo = stage(firm.id, "Novo").await?;
    for name in ["triagem", "  REUNIAO ", "Proposta Enviada"] {
        let response = app
            .post(format!("{BOARD}/etapas"))
            .acting_as(&admin)
            .json(json!({"name": name}))
            .await;
        response.assert_status(422);
        assert!(response.text().contains("Já existe uma etapa com este nome."));
    }
    app.patch(format!("{BOARD}/etapas/{novo}"))
        .acting_as(&admin)
        .json(json!({"name": "Ganho"}))
        .await
        .assert_status(422);
    // Renaming a stage to a different spelling of its own name is allowed.
    app.patch(format!("{BOARD}/etapas/{novo}"))
        .acting_as(&admin)
        .form([("name", "NOVO")])
        .await
        .assert_redirect_to(BOARD);
    // Another firm may reuse the same names.
    let other = create!(Firm::factory() {}).await?;
    let other_id = other.id;
    let duplicate = db::query!(
        "INSERT INTO funnel_stages (firm_id, name, position, kind) VALUES ({firm.id}, 'Triágem', 9, 'open')"
    )
    .statement()
    .await;
    assert!(duplicate.is_err());
    db::query!("INSERT INTO funnel_stages (firm_id, name, position, kind) VALUES ({other_id}, 'Retorno', 9, 'open')")
        .statement()
        .await?;
    db::query!("INSERT INTO funnel_stages (firm_id, name, position, kind) VALUES ({firm.id}, 'Retorno', 9, 'open')")
        .statement()
        .await?;
    Ok(())
}

#[laravel::test]
async fn intake_distributes_by_area_and_open_load(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded(&app).await?;
    let firm_id = firm.id;
    db::query!("UPDATE firms SET crm_auto_distribution_enabled = TRUE WHERE id = {firm_id}")
        .update()
        .await?;
    db::query!(
        "INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area)
        SELECT firm_id, id, 'outro' FROM firm_user WHERE firm_id = {firm_id}"
    )
    .statement()
    .await?;
    #[derive(db::FromRow)]
    struct MemberId {
        id: i64,
    }
    let eligible = db::query!(
        "SELECT member.id FROM firm_user member
        JOIN profiles ON profiles.id = member.profile_id
        WHERE member.firm_id = {firm_id} AND profiles.name IN ('Administrator', 'AutonomousLawyer')
        ORDER BY member.id"
    )
    .select_as::<MemberId>()
    .await?;
    let [first, second] = eligible.as_slice() else {
        panic!("expected two eligible members");
    };
    // Both workloads are zero. A NULL timestamp must beat a lower ID.
    db::query!("UPDATE firm_user SET last_assigned_at = now() WHERE firm_id = {firm_id} AND id = {first.id}")
        .update()
        .await?;
    let mut last_opportunity = 0;
    for (index, expected) in [second.id, first.id, second.id, first.id].into_iter().enumerate() {
        if index == 2 {
            // Both have one open opportunity. An older timestamp must beat a lower ID.
            db::query!(
                "UPDATE firm_user SET last_assigned_at = now() - interval '1 day'
                WHERE firm_id = {firm_id} AND id = {second.id}"
            )
            .update()
            .await?;
        }
        let (_, opportunity) = intake(&app, firm_id, &admin, &format!("Lead {index}")).await?;
        last_opportunity = opportunity;
        app.assert_database_has(
            "opportunities",
            json!({
                "firm_id": firm_id, "id": opportunity, "responsible_member_id": expected
            }),
        )
        .await;
        assert_eq!(
            db::query!(
                "SELECT count(*) FROM follow_ups WHERE firm_id = {firm_id}
            AND opportunity_id = {opportunity} AND responsible_member_id = {expected}"
            )
            .scalar::<i64>()
            .await?,
            Some(3)
        );
    }
    let lost = stage(firm_id, "Perdido").await?;
    app.patch(format!("{BOARD}/oportunidades/{last_opportunity}/etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id": lost, "loss_reason": "preco"}))
        .await
        .assert_redirect_to(BOARD);

    // The exact match has two open leads, while the outro-only member has one.
    db::query!(
        "INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area)
         VALUES ({firm_id}, {second.id}, 'civel')"
    )
    .statement()
    .await?;
    let name = "Área exata com maior carga";
    app.post("/erp/crm/contacts")
        .acting_as(&admin)
        .json(json!({"name": name, "email": "lead@example.test", "practice_area": "civel"}))
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.eq(name))
        .first_or_fail()
        .await?;
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "contact_id": contact.id, "responsible_member_id": second.id}),
    )
    .await;

    // Restore the second member's open workload before checking the first member's score.
    let lost_exact = db::query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.patch(format!("{BOARD}/oportunidades/{lost_exact}/etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id": lost, "loss_reason": "preco"}))
        .await
        .assert_redirect_to(BOARD);
    db::query!(
        "UPDATE firm_user SET last_assigned_at = now() - interval '1 day'
        WHERE firm_id = {firm_id} AND id = {second.id}"
    )
    .update()
    .await?;
    let (_, opportunity) = intake(&app, firm_id, &admin, "Carga sem encerrados").await?;
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "id": opportunity, "responsible_member_id": first.id}),
    )
    .await;

    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm_id, "subject_id": opportunity, "action": "opportunity.auto_assigned",
            "metadata": {"firm_user_id": first.id, "opportunity_id": opportunity, "candidate_count": 2, "score": 1}}),
    )
    .await;
    app.post("/erp/crm/contacts")
        .acting_as(&admin)
        .json(json!({"name": "Lead inválido", "email": "lead@example.test", "practice_area": "invalid"}))
        .await
        .assert_status(422);
    Ok(())
}

#[laravel::test]
async fn distribution_settings_and_candidate_pool_are_firm_scoped(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = seeded(&app).await?;
    let firm_id = firm.id;
    let administrator = FirmUser::active_in_firm(admin.id, firm_id).await?.unwrap();
    let other = create!(Firm::factory() {}).await?;
    let other_user = create!(User::factory() {}).await?;
    let foreign = create!(FirmUser {
        firm_id: other.id,
        user_id: other_user.id,
        profile_id: administrator.profile_id,
        active: true
    })
    .await?;
    let foreign_path = format!("/adm/users/{}/practice-areas", foreign.id);
    app.patch(&foreign_path)
        .acting_as(&admin)
        .json(json!({"practice_areas": false}))
        .await
        .assert_not_found();
    app.patch("/adm/lead-distribution")
        .acting_as(&collaborator)
        .json(json!({"enabled": true}))
        .await
        .assert_forbidden();

    let admin_member_id = administrator.id;
    let areas_path = format!("/adm/users/{admin_member_id}/practice-areas");
    app.patch(&areas_path)
        .acting_as(&admin)
        .json(json!({"practice_areas": ["outro"]}))
        .await
        .assert_redirect_to("/adm/users");
    app.patch(&areas_path)
        .acting_as(&admin)
        .json(json!({"practice_areas": ["civel", "invalid"]}))
        .await
        .assert_status(422);
    assert_eq!(
        db::query!(
            "SELECT string_agg(practice_area, ',' ORDER BY practice_area) FROM firm_user_practice_areas
            WHERE firm_id = {firm_id} AND firm_user_id = {admin_member_id}"
        )
        .scalar::<String>()
        .await?,
        Some("outro".to_owned())
    );
    let (_, off) = intake(&app, firm_id, &admin, "Desativado").await?;
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "id": off, "responsible_member_id": null}),
    )
    .await;

    app.patch("/adm/lead-distribution")
        .acting_as(&admin)
        .json(json!({"enabled": true}))
        .await
        .assert_redirect_to("/adm/users");
    db::query!(
        "INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area)
        SELECT firm_id, id, 'civel' FROM firm_user WHERE firm_id = {firm_id} OR id = {foreign.id}
        AND firm_id = {other.id}"
    )
    .statement()
    .await?;
    db::query!(
        "UPDATE firm_user AS member SET active = false FROM profiles AS profile
        WHERE member.firm_id = {firm_id} AND member.profile_id = profile.id AND profile.name = 'AutonomousLawyer'"
    )
    .update()
    .await?;

    for (name, area, expected) in [
        ("Área específica", "civel", Some(admin_member_id)),
        ("Fallback", "criminal", Some(admin_member_id)),
    ] {
        app.post("/erp/crm/contacts")
            .acting_as(&admin)
            .json(json!({"name": name, "email": "lead@example.test", "practice_area": area}))
            .await
            .assert_redirect_to("/erp/crm/contacts");
        let contact = Contact::query()
            .filter(Contact::firm_id.eq(firm_id) & Contact::name.eq(name))
            .first_or_fail()
            .await?;
        app.assert_database_has(
            "opportunities",
            json!({"firm_id": firm_id, "contact_id": contact.id,
            "practice_area": area, "responsible_member_id": expected}),
        )
        .await;
        let opportunity_id =
            db::query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact.id}")
                .scalar::<i64>()
                .await?
                .unwrap();
        app.assert_database_has(
            "activity_log",
            json!({
                "action": "opportunity.auto_assigned", "firm_id": firm_id, "subject_id": opportunity_id,
                "metadata": {"firm_user_id": admin_member_id, "opportunity_id": opportunity_id, "candidate_count": 1,
                    "score": i64::from(area == "criminal")}
            }),
        )
        .await;
        assert_eq!(
            db::query!(
                "SELECT jsonb_exists(metadata::jsonb, 'practice_area') FROM activity_log
                WHERE firm_id = {firm_id} AND subject_id = {opportunity_id} AND action = 'opportunity.auto_assigned'"
            )
            .scalar::<bool>()
            .await?,
            Some(false)
        );
    }

    app.patch(&areas_path)
        .acting_as(&admin)
        .json(json!({"practice_areas": []}))
        .await
        .assert_redirect_to("/adm/users");
    app.post("/erp/crm/contacts")
        .acting_as(&admin)
        .json(json!({"name": "Sem responsável", "email": "lead@example.test", "practice_area": "civel"}))
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::name.eq("Sem responsável"))
        .first_or_fail()
        .await?;
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "contact_id": contact.id,
        "practice_area": "civel", "responsible_member_id": null}),
    )
    .await;
    Ok(())
}
