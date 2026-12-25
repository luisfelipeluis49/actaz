use app::events::{OpportunityLost, OpportunityStageChanged, OpportunityWon};
use app::models::{Firm, FirmUser, User};
use laravel::testing::prelude::*;
use laravel::{db, event, model::create};

use super::{BOARD, grant_funnel_manage, intake, seeded, stage};

#[laravel::test]
async fn funnel_moves_validate_loss_convert_and_reopen(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded().await?;
    let (contact, opportunity) = intake(&app, firm.id, &admin, "Pessoa de teste").await?;
    let initial = stage(firm.id, "Novo").await?;
    let lost = stage(firm.id, "Perdido").await?;
    let won = stage(firm.id, "Ganho").await?;
    let path = format!("{BOARD}/oportunidades/{opportunity}/etapa");
    let events = event::fake()
        .only::<OpportunityStageChanged>()
        .only::<OpportunityLost>()
        .only::<OpportunityWon>();
    assert_loss_reason_must_be_predefined(&app, &admin, &path, lost).await;
    events.assert_nothing_dispatched();

    app.patch(&path)
        .acting_as(&admin)
        .form([("stage_id", lost.to_string()), ("loss_reason", "preco".to_owned())])
        .await
        .assert_redirect_to(BOARD);
    events.assert_dispatched_where::<OpportunityLost>(|event| {
        event.firm_id == firm.id && event.opportunity_id == opportunity
    });
    assert_opportunity_lost(&app, firm.id, opportunity).await?;

    drop(events);
    move_to_stage(&app, &admin, &path, initial).await;
    assert_opportunity_reopened_after_loss(&app, firm.id, opportunity).await;

    let events = event::fake();
    move_to_stage(&app, &admin, &path, won).await;
    events.assert_dispatched_where::<OpportunityWon>(|event| event.opportunity_id == opportunity);
    events.assert_dispatched_where::<OpportunityStageChanged>(|event| {
        event.from_stage_id == initial && event.to_stage_id == won
    });
    assert_win_converts_the_contact(&app, firm.id, contact, opportunity).await?;
    move_to_stage(&app, &admin, &path, initial).await;
    assert_reopening_undoes_the_conversion(&app, firm.id, contact, opportunity).await;
    Ok(())
}

pub(super) async fn move_to_stage(app: &Application, admin: &User, path: &str, stage_id: i64) {
    app.patch(path)
        .acting_as(admin)
        .form([("stage_id", stage_id.to_string())])
        .await
        .assert_redirect_to(BOARD);
}

/// LGPD art. 6º I and III: only the predefined categories are accepted as loss reasons.
async fn assert_loss_reason_must_be_predefined(app: &Application, admin: &User, path: &str, lost: i64) {
    for value in [None, Some("free text")] {
        let mut data = json!({"stage_id": lost});
        if let Some(value) = value {
            data["loss_reason"] = json!(value);
        }
        app.patch(path).acting_as(admin).json(data).await.assert_status(422);
    }
}

async fn assert_opportunity_lost(app: &Application, firm_id: i64, opportunity: i64) -> laravel::Result<()> {
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "id": opportunity, "status": "lost", "loss_reason": "preco"}),
    )
    .await;
    assert!(
        db::query!("SELECT lost_at IS NOT NULL FROM opportunities WHERE firm_id = {firm_id} AND id = {opportunity}")
            .scalar::<bool>()
            .await?
            .unwrap()
    );
    Ok(())
}

async fn assert_opportunity_reopened_after_loss(app: &Application, firm_id: i64, opportunity: i64) {
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "id": opportunity, "status": "open", "lost_at": null, "loss_reason": null}),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm_id, "action": "opportunity.stage_changed", "subject_id": opportunity}),
    )
    .await;
}

async fn assert_win_converts_the_contact(
    app: &Application,
    firm_id: i64,
    contact: i64,
    opportunity: i64,
) -> laravel::Result<()> {
    app.assert_database_has(
        "contacts",
        json!({"firm_id": firm_id, "id": contact, "contact_type": "client", "status": "converted",
        "legal_basis": "lgpd_7_v"}),
    )
    .await;
    assert!(
        db::query!("SELECT won_at IS NOT NULL FROM opportunities WHERE firm_id = {firm_id} AND id = {opportunity}")
            .scalar::<bool>()
            .await?
            .unwrap()
    );
    Ok(())
}

/// Reopening the only won matter of a contact without a case undoes the conversion.
async fn assert_reopening_undoes_the_conversion(app: &Application, firm_id: i64, contact: i64, opportunity: i64) {
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "id": opportunity, "status": "open", "won_at": null}),
    )
    .await;
    app.assert_database_has(
        "contacts",
        json!({"firm_id": firm_id, "id": contact, "contact_type": "lead", "status": "active", "legal_basis": "lgpd_7_v"}),
    )
    .await;
}

#[laravel::test]
async fn funnel_scopes_board_stages_opportunities_and_interactions(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded().await?;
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
    assert_foreign_records_are_not_found(&app, &admin, foreign_contact, (local, foreign), foreign_stage).await;
    assert_interaction_opportunity_is_firm_scoped(&app, &admin, firm.id, local_contact, (local, foreign)).await;
    Ok(())
}

async fn assert_foreign_records_are_not_found(
    app: &Application,
    admin: &User,
    foreign_contact: i64,
    (local, foreign): (i64, i64),
    foreign_stage: i64,
) {
    app.get(format!("/erp/crm/contacts/{foreign_contact}"))
        .acting_as(admin)
        .await
        .assert_not_found();
    app.patch(format!("{BOARD}/oportunidades/{foreign}/etapa"))
        .acting_as(admin)
        .form([("stage_id", foreign_stage.to_string())])
        .await
        .assert_not_found();
    app.patch(format!("{BOARD}/oportunidades/{local}/etapa"))
        .acting_as(admin)
        .form([("stage_id", foreign_stage.to_string())])
        .await
        .assert_not_found();
    app.patch(format!("{BOARD}/etapas/{foreign_stage}"))
        .acting_as(admin)
        .form([("name", "Outro nome")])
        .await
        .assert_not_found();
    app.patch(format!("{BOARD}/oportunidades/{foreign}"))
        .acting_as(admin)
        .form([("title", "Teste"), ("practice_area", "outro")])
        .await
        .assert_not_found();
}

async fn assert_interaction_opportunity_is_firm_scoped(
    app: &Application,
    admin: &User,
    firm_id: i64,
    local_contact: i64,
    (local, foreign): (i64, i64),
) {
    for (id, valid) in [(foreign, false), (local, true)] {
        let response = app
            .post(format!("/erp/crm/contacts/{local_contact}/interactions"))
            .acting_as(admin)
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
        json!({"firm_id": firm_id, "contact_id": local_contact, "opportunity_id": local}),
    )
    .await;
}

#[laravel::test]
async fn funnel_roles_and_stage_invariants(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = seeded().await?;
    let (_, opportunity) = intake(&app, firm.id, &admin, "Teste de acesso").await?;
    let lost = stage(firm.id, "Perdido").await?;
    let won = stage(firm.id, "Ganho").await?;
    let proposal = stage(firm.id, "Proposta enviada").await?;
    let novo = stage(firm.id, "Novo").await?;
    app.get(BOARD)
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can_move", false);
    let membership = grant_funnel_manage(&collaborator, firm.id).await?;

    assert_collaborator_stays_read_only(
        &app,
        &admin,
        &collaborator,
        opportunity,
        [lost, won, proposal],
        membership.id,
    )
    .await;
    for id in [lost, won, novo] {
        app.delete(format!("{BOARD}/etapas/{id}"))
            .acting_as(&admin)
            .json(json!({}))
            .await
            .assert_status(422);
    }
    add_reorder_and_remove_a_stage(&app, &admin, firm.id).await?;
    Ok(())
}

/// EOAB art. 1º II: granting a permission does not make a Collaborator a lawyer.
async fn assert_collaborator_stays_read_only(
    app: &Application,
    admin: &User,
    collaborator: &User,
    opportunity: i64,
    stages: [i64; 3],
    membership_id: i64,
) {
    let movement = format!("{BOARD}/oportunidades/{opportunity}/etapa");
    for id in stages {
        app.patch(&movement)
            .acting_as(collaborator)
            .form([("stage_id", id.to_string())])
            .await
            .assert_forbidden();
    }
    app.patch(format!("{BOARD}/oportunidades/{opportunity}"))
        .acting_as(collaborator)
        .form([("title", "Rótulo"), ("practice_area", "civel")])
        .await
        .assert_forbidden();
    app.patch(format!("{BOARD}/oportunidades/{opportunity}"))
        .acting_as(admin)
        .json(json!({"title": "Rótulo", "practice_area": "civel", "responsible_member_id": membership_id}))
        .await
        .assert_status(422);
    app.post(format!("{BOARD}/etapas"))
        .acting_as(collaborator)
        .form([("name", "Nova etapa")])
        .await
        .assert_forbidden();
}

async fn add_reorder_and_remove_a_stage(app: &Application, admin: &User, firm_id: i64) -> laravel::Result<()> {
    app.post(format!("{BOARD}/etapas"))
        .acting_as(admin)
        .form([("name", "Retorno")])
        .await
        .assert_redirect_to(BOARD);
    let added = stage(firm_id, "Retorno").await?;
    app.patch(format!("{BOARD}/etapas/{added}/posicao"))
        .acting_as(admin)
        .form([("direction", "earlier")])
        .await
        .assert_redirect_to(BOARD);
    app.get(BOARD)
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("stages.3.name", "Retorno");
    app.delete(format!("{BOARD}/etapas/{added}"))
        .acting_as(admin)
        .await
        .assert_redirect_to(BOARD);
    Ok(())
}

#[laravel::test]
async fn funnel_interactions_resolve_the_opportunity_before_validation(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = seeded().await?;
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
    let (firm, admin, _) = seeded().await?;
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
