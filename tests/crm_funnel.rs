use app::events::{OpportunityLost, OpportunityStageChanged, OpportunityWon};
use app::models::{Contact, Firm, FirmUser, Permission, ProfilePermission, User};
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
        json!({"firm_id": firm.id, "id": contact, "contact_type": "client"}),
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
    app.assert_database_has(
        "contacts",
        json!({"firm_id": firm.id, "id": contact, "contact_type": "client"}),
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
