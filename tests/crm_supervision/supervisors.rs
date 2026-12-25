use app::models::{FirmUser, User};
use laravel::db;
use laravel::testing::prelude::*;
use serde::Serialize;
use serde_json::Value;

use super::{Demo, assign, demo, foreign_member, last_activity, opportunity, stage, supervised_peer, user};

#[laravel::test]
async fn rejects_ineligible_supervisors(app: Application) -> laravel::Result<()> {
    let demo = demo().await?;
    let firm_id = demo.firm.id;
    let lawyer = FirmUser::active_in_firm(demo.lawyer.id, firm_id).await?.unwrap();
    let foreign = foreign_member(lawyer.profile_id).await?;
    let collaborator = FirmUser::active_in_firm(user("colaborador").await?.id, firm_id)
        .await?
        .unwrap();
    db::query!("UPDATE firm_user SET active = false WHERE firm_id = {firm_id} AND id = {lawyer.id}")
        .update()
        .await?;
    // Self, another firm, a Collaborator and an inactive lawyer are all refused.
    let assistant_rev = FirmUser::find_or_fail(demo.assistant_id).await?.revision;
    for id in [demo.assistant_id, foreign.id, collaborator.id, lawyer.id] {
        app.patch(format!("/adm/users/{}", demo.assistant_id))
            .acting_as(&demo.admin)
            .json(json!({"profile_id": demo.profile_id, "supervision_kind": "estagiario", "supervisor_membership_id": id, "revision": assistant_rev}))
            .await
            .assert_status(422);
    }
    Ok(())
}

#[laravel::test]
async fn supervisor_deactivation_clears_assistant_and_supervisor(app: Application) -> laravel::Result<()> {
    let demo = demo().await?;
    let (_, id) = opportunity(&app, &demo).await?;
    assign(&app, &demo, id).await;
    let firm_id = demo.firm.id;
    db::query!("UPDATE firm_user SET active = false WHERE firm_id = {firm_id} AND id = {demo.supervisor_id}")
        .update()
        .await?;
    assert_supervision_cleared(&app, &demo, id).await;
    Ok(())
}

/// A won opportunity keeps its lawyer, but nobody assists for somebody who has left (#519).
#[laravel::test]
async fn a_closed_opportunity_keeps_the_lawyer_and_loses_the_assistant(app: Application) -> laravel::Result<()> {
    let demo = demo().await?;
    let (_, id) = opportunity(&app, &demo).await?;
    assign(&app, &demo, id).await;
    let firm_id = demo.firm.id;
    db::query!(
        "UPDATE opportunities SET status = 'won', won_at = now(), stage_id =
            (SELECT id FROM funnel_stages WHERE firm_id = {firm_id} AND kind = 'won' ORDER BY position LIMIT 1)
         WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    db::query!("UPDATE firm_user SET active = false WHERE firm_id = {firm_id} AND id = {demo.supervisor_id}")
        .update()
        .await?;
    assert_supervision_cleared(&app, &demo, id).await;
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "id": id, "responsible_member_id": demo.supervisor_id}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn supervisor_profile_change_and_removal_clear_supervision(app: Application) -> laravel::Result<()> {
    let demo = demo().await?;
    let (_, id) = opportunity(&app, &demo).await?;
    let firm_id = demo.firm.id;
    assign(&app, &demo, id).await;
    set_supervisor_profile(firm_id, demo.supervisor_id, "Collaborator").await?;
    assert_supervision_cleared(&app, &demo, id).await;

    // Back to a lawyer profile, supervise again, assign again, then remove the supervisor from the firm.
    set_supervisor_profile(firm_id, demo.supervisor_id, "AutonomousLawyer").await?;
    // The profile change also cleared the responsible member (ADR 0023), so restore it before assigning again.
    db::query!(
        "UPDATE opportunities SET responsible_member_id = {demo.supervisor_id} WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    db::query!("UPDATE firm_user SET supervisor_membership_id = {demo.supervisor_id} WHERE firm_id = {firm_id} AND id = {demo.assistant_id}")
        .update()
        .await?;
    assign(&app, &demo, id).await;
    db::query!("UPDATE firm_user SET removed_at = now(), active = false WHERE firm_id = {firm_id} AND id = {demo.supervisor_id}")
        .update()
        .await?;
    assert_supervision_cleared(&app, &demo, id).await;
    Ok(())
}

async fn set_supervisor_profile(firm_id: i64, supervisor_id: i64, profile_name: &str) -> laravel::Result<()> {
    let profile_id = db::query!("SELECT id FROM profiles WHERE name = {profile_name}")
        .scalar::<i64>()
        .await?
        .unwrap();
    db::query!("UPDATE firm_user SET profile_id = {profile_id} WHERE firm_id = {firm_id} AND id = {supervisor_id}")
        .update()
        .await?;
    Ok(())
}

async fn assert_supervision_cleared(app: &Application, demo: &Demo, id: i64) {
    let firm_id = demo.firm.id;
    app.assert_database_has(
        "firm_user",
        json!({"firm_id": firm_id, "id": demo.assistant_id, "supervisor_membership_id": null}),
    )
    .await;
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "id": id, "assistant_membership_id": null}),
    )
    .await;
}

#[laravel::test]
async fn assistant_assignment_is_scoped_and_audited_and_clears_on_reassignment(
    app: Application,
) -> laravel::Result<()> {
    let demo = demo().await?;
    let (_, id) = opportunity(&app, &demo).await?;
    let firm_id = demo.firm.id;
    let admin = FirmUser::active_in_firm(demo.admin.id, firm_id).await?.unwrap();
    let foreign = foreign_member(admin.profile_id).await?;
    let path = format!("/erp/crm/oportunidades/{id}/assistente");
    // Cross-firm ids are not found before validation runs.
    app.put(&path)
        .acting_as(&demo.lawyer)
        .json(json!({"assistant_membership_id": foreign.id}))
        .await
        .assert_not_found();
    assign(&app, &demo, id).await;
    assert_eq!(
        last_activity(firm_id, "opportunity.assistant_set", id).await?,
        json!({"opportunity_id": id, "assistant_membership_id": demo.assistant_id})
    );
    assert_reassignment_clears_the_assistant(&app, &demo, id, admin.id).await?;
    Ok(())
}

async fn assert_reassignment_clears_the_assistant(
    app: &Application,
    demo: &Demo,
    id: i64,
    new_responsible_id: i64,
) -> laravel::Result<()> {
    let firm_id = demo.firm.id;
    let path = format!("/erp/crm/oportunidades/{id}/assistente");
    // Changing the responsible member clears the assistant.
    db::query!(
        "UPDATE opportunities SET responsible_member_id = {new_responsible_id} WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    app.assert_database_has(
        "opportunities",
        json!({"firm_id": firm_id, "id": id, "assistant_membership_id": null}),
    )
    .await;
    // The assistant's supervisor is not the new responsible member, so the assignment is refused.
    app.put(&path)
        .acting_as(&demo.admin)
        .json(json!({"assistant_membership_id": demo.assistant_id}))
        .await
        .assert_status(422);
    // Clearing is allowed, and is audited with a null assistant.
    app.put(&path)
        .acting_as(&demo.admin)
        .json(json!({"assistant_membership_id": null}))
        .await
        .assert_redirect();
    assert_eq!(
        last_activity(firm_id, "opportunity.assistant_set", id).await?,
        json!({"opportunity_id": id, "assistant_membership_id": null})
    );
    Ok(())
}

#[laravel::test]
async fn assistant_can_handle_assigned_matter_but_cannot_take_reserved_actions(
    app: Application,
) -> laravel::Result<()> {
    Box::pin(async {
        let demo = demo().await?;
        let (contact, id) = opportunity(&app, &demo).await?;
        let detail = format!("/erp/crm/contacts/{contact}");
        assert_subject(&app, &demo.assistant, &detail, Value::Null).await;
        assert_triage_edit_follows_the_assignment(&app, &demo, &detail, id).await;
        assert_assistant_logs_work(&app, &demo, &detail, id).await?;
        assert_assistant_stage_moves(&app, &demo, id).await?;
        assert_reserved_actions_are_forbidden(&app, &demo, contact, id).await;
        Ok(())
    })
    .await
}

async fn assert_subject(app: &Application, user: &User, detail: &str, expected: impl Serialize) {
    app.get(detail)
        .acting_as(user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("subject", expected);
}

async fn assert_triage_edit_follows_the_assignment(app: &Application, demo: &Demo, detail: &str, id: i64) {
    let triage = format!("/erp/crm/oportunidades/{id}/triagem");
    let data = json!({"subject": "Triagem atualizada", "description": "Descrição de teste"});
    app.patch(&triage)
        .acting_as(&demo.assistant)
        .json(data.clone())
        .await
        .assert_forbidden();
    assign(app, demo, id).await;
    assert_subject(app, &demo.assistant, detail, "Assunto restrito").await;
    app.patch(&triage)
        .acting_as(&demo.assistant)
        .json(data)
        .await
        .assert_redirect();
    assert_subject(app, &demo.assistant, detail, "Triagem atualizada").await;
}

async fn assert_assistant_logs_work(app: &Application, demo: &Demo, detail: &str, id: i64) -> laravel::Result<()> {
    let firm_id = demo.firm.id;
    app.post(format!("{detail}/interactions"))
        .acting_as(&demo.assistant)
        .json(json!({"opportunity_id": id, "kind": "nota", "direction": "interna", "occurred_at": "2026-12-04T10:00", "summary": "Interação supervisionada"}))
        .await
        .assert_redirect();
    let follow_up =
        db::query!("SELECT id FROM follow_ups WHERE firm_id = {firm_id} AND opportunity_id = {id} AND sequence = 1")
            .scalar::<i64>()
            .await?
            .unwrap();
    app.post(format!("/erp/crm/follow-ups/{follow_up}/completion"))
        .acting_as(&demo.assistant)
        .json(json!({}))
        .await
        .assert_redirect();
    Ok(())
}

async fn assert_assistant_stage_moves(app: &Application, demo: &Demo, id: i64) -> laravel::Result<()> {
    let move_path = format!("/erp/crm/funil/oportunidades/{id}/etapa");
    for (name, allowed) in [("Proposta enviada", true), ("Ganho", false), ("Perdido", false)] {
        let stage = stage(demo.firm.id, name).await?;
        let response = app
            .patch(&move_path)
            .acting_as(&demo.assistant)
            .json(json!({"stage_id": stage}))
            .await;
        if allowed {
            response.assert_redirect();
        } else {
            response.assert_forbidden();
        }
    }
    Ok(())
}

async fn assert_reserved_actions_are_forbidden(app: &Application, demo: &Demo, contact: i64, id: i64) {
    let base = format!("/erp/crm/oportunidades/{id}");
    for path in [
        format!("{base}/propostas"),
        format!("{base}/propostas/calculo"),
        format!("/erp/crm/funil/oportunidades/{id}/liberacoes-de-conflito"),
        format!("/erp/crm/contatos/{contact}/eliminacao"),
        format!("/erp/crm/contatos/{contact}/mesclar"),
    ] {
        app.post(path)
            .acting_as(&demo.assistant)
            .json(json!({}))
            .await
            .assert_forbidden();
    }
    app.put(format!("{base}/assistente"))
        .acting_as(&demo.assistant)
        .json(json!({"assistant_membership_id": null}))
        .await
        .assert_forbidden();
}

#[laravel::test]
async fn supervised_member_who_is_not_the_assistant_gets_no_legal_access(app: Application) -> laravel::Result<()> {
    Box::pin(async {
        let demo = demo().await?;
        let (contact, id) = opportunity(&app, &demo).await?;
        assign(&app, &demo, id).await;
        let peer = supervised_peer(&demo).await?;
        assert_no_legal_access(&app, &demo, &peer, contact, id, "Invadido").await?;
        let follow_up = db::query!(
            "SELECT id FROM follow_ups WHERE firm_id = {demo.firm.id} AND opportunity_id = {id} AND sequence = 1"
        )
        .scalar::<i64>()
        .await?
        .unwrap();
        app.post(format!("/erp/crm/follow-ups/{follow_up}/completion"))
            .acting_as(&peer)
            .json(json!({}))
            .await
            .assert_forbidden();
        Ok(())
    })
    .await
}

/// The member sees no triage text and cannot edit it, log an interaction or move the card.
async fn assert_no_legal_access(
    app: &Application,
    demo: &Demo,
    member: &User,
    contact: i64,
    id: i64,
    attempt: &str,
) -> laravel::Result<()> {
    let detail = format!("/erp/crm/contacts/{contact}");
    assert_subject(app, member, &detail, Value::Null).await;
    app.patch(format!("/erp/crm/oportunidades/{id}/triagem"))
        .acting_as(member)
        .json(json!({"subject": attempt}))
        .await
        .assert_forbidden();
    app.post(format!("{detail}/interactions"))
        .acting_as(member)
        .json(json!({"opportunity_id": id, "kind": "nota", "direction": "interna", "occurred_at": "2026-12-04T10:00", "summary": attempt}))
        .await
        .assert_forbidden();
    app.patch(format!("/erp/crm/funil/oportunidades/{id}/etapa"))
        .acting_as(member)
        .json(json!({"stage_id": stage(demo.firm.id, "Proposta enviada").await?}))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn member_without_supervisor_is_view_only(app: Application) -> laravel::Result<()> {
    Box::pin(async {
        let demo = demo().await?;
        let (contact, id) = opportunity(&app, &demo).await?;
        let firm_id = demo.firm.id;
        assign(&app, &demo, id).await;
        // Removing the supervisor also clears the assistant role (trigger).
        db::query!("UPDATE firm_user SET supervisor_membership_id = NULL WHERE firm_id = {firm_id} AND id = {demo.assistant_id}")
            .update()
            .await?;
        app.assert_database_has(
            "opportunities",
            json!({"firm_id": firm_id, "id": id, "assistant_membership_id": null}),
        )
        .await;
        assert_no_legal_access(&app, &demo, &demo.assistant, contact, id, "Tentativa").await
    })
    .await
}
