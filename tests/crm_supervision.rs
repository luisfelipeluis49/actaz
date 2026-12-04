use app::models::{Contact, Firm, FirmUser, User};
use app::{seeders, services::follow_ups};
use laravel::testing::prelude::*;
use laravel::{db, model::create};
use serde_json::Value;

struct Demo {
    firm: Firm,
    admin: User,
    lawyer: User,
    assistant: User,
    supervisor_id: i64,
    assistant_id: i64,
    profile_id: i64,
}

async fn user(prefix: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{prefix}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn demo(app: &Application) -> laravel::Result<Demo> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin").await?;
    let lawyer = user("autonomo").await?;
    let assistant = user("supervisionado").await?;
    let member = FirmUser::active_in_firm(assistant.id, firm.id).await?.unwrap();
    Ok(Demo {
        supervisor_id: member.supervisor_membership_id.unwrap(),
        assistant_id: member.id,
        profile_id: member.profile_id,
        firm,
        admin,
        lawyer,
        assistant,
    })
}

async fn opportunity(app: &Application, demo: &Demo) -> laravel::Result<(i64, i64)> {
    app.post("/erp/crm/contacts")
        .acting_as(&demo.admin)
        .form([("name", "Contato de teste"), ("subject", "Assunto restrito")])
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let firm_id = demo.firm.id;
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm_id))
        .first_or_fail()
        .await?;
    let contact_id = contact.id;
    let id = db::query!(
        "UPDATE opportunities SET responsible_member_id = {demo.supervisor_id}
        WHERE firm_id = {firm_id} AND contact_id = {contact_id} RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok((contact_id, id))
}

async fn assign(app: &Application, demo: &Demo, id: i64) {
    app.put(format!("/erp/crm/oportunidades/{id}/assistente"))
        .acting_as(&demo.lawyer)
        .json(json!({"assistant_membership_id": demo.assistant_id}))
        .await
        .assert_redirect();
}

async fn foreign_member(profile_id: i64) -> laravel::Result<FirmUser> {
    let firm = create!(Firm::factory() {}).await?;
    let user = create!(User::factory() {}).await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id,
        active: true
    })
    .await
}

/// A second supervised member under the same supervisor. The assistant role is not granted to them.
async fn supervised_peer(demo: &Demo) -> laravel::Result<User> {
    let user = create!(User::factory() {}).await?;
    create!(FirmUser {
        firm_id: demo.firm.id,
        user_id: user.id,
        profile_id: demo.profile_id,
        active: true,
        supervision_kind: Some("advogado_supervisionado".to_owned()),
        supervisor_membership_id: Some(demo.supervisor_id),
    })
    .await?;
    Ok(user)
}

/// Metadata of the newest activity row for this action and subject, compared as a whole JSON value.
async fn last_activity(firm_id: i64, action: &str, subject_id: i64) -> laravel::Result<Value> {
    let raw = db::query!(
        "SELECT metadata::text FROM activity_log
        WHERE firm_id = {firm_id} AND action = {action} AND subject_id = {subject_id}
        ORDER BY id DESC LIMIT 1"
    )
    .scalar::<String>()
    .await?
    .expect("activity row");
    Ok(serde_json::from_str(&raw).expect("metadata is JSON"))
}

async fn stage(firm_id: i64, name: &str) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT id FROM funnel_stages WHERE firm_id = {firm_id} AND name = {name}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

#[laravel::test]
async fn rejects_ineligible_supervisors(app: Application) -> laravel::Result<()> {
    let demo = demo(&app).await?;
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
    for id in [demo.assistant_id, foreign.id, collaborator.id, lawyer.id] {
        app.patch(format!("/adm/users/{}", demo.assistant_id))
            .acting_as(&demo.admin)
            .json(json!({"profile_id": demo.profile_id, "supervision_kind": "estagiario", "supervisor_membership_id": id}))
            .await
            .assert_status(422);
    }
    Ok(())
}

#[laravel::test]
async fn supervisor_deactivation_clears_assistant_and_supervisor(app: Application) -> laravel::Result<()> {
    let demo = demo(&app).await?;
    let (_, id) = opportunity(&app, &demo).await?;
    assign(&app, &demo, id).await;
    let firm_id = demo.firm.id;
    db::query!("UPDATE firm_user SET active = false WHERE firm_id = {firm_id} AND id = {demo.supervisor_id}")
        .update()
        .await?;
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
    Ok(())
}

#[laravel::test]
async fn supervisor_profile_change_and_removal_clear_supervision(app: Application) -> laravel::Result<()> {
    let demo = demo(&app).await?;
    let (_, id) = opportunity(&app, &demo).await?;
    let firm_id = demo.firm.id;
    let collaborator = db::query!("SELECT id FROM profiles WHERE name = 'Collaborator'")
        .scalar::<i64>()
        .await?
        .unwrap();
    assign(&app, &demo, id).await;
    db::query!(
        "UPDATE firm_user SET profile_id = {collaborator} WHERE firm_id = {firm_id} AND id = {demo.supervisor_id}"
    )
    .update()
    .await?;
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

    // Back to a lawyer profile, supervise again, assign again, then remove the supervisor from the firm.
    let lawyer_profile = db::query!("SELECT id FROM profiles WHERE name = 'AutonomousLawyer'")
        .scalar::<i64>()
        .await?
        .unwrap();
    db::query!(
        "UPDATE firm_user SET profile_id = {lawyer_profile} WHERE firm_id = {firm_id} AND id = {demo.supervisor_id}"
    )
    .update()
    .await?;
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
    Ok(())
}

#[laravel::test]
async fn assistant_assignment_is_scoped_and_audited_and_clears_on_reassignment(
    app: Application,
) -> laravel::Result<()> {
    let demo = demo(&app).await?;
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

    // Changing the responsible member clears the assistant.
    db::query!("UPDATE opportunities SET responsible_member_id = {admin.id} WHERE firm_id = {firm_id} AND id = {id}")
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
        let demo = demo(&app).await?;
        let (contact, id) = opportunity(&app, &demo).await?;
        let firm_id = demo.firm.id;
        let detail = format!("/erp/crm/contacts/{contact}");
        let base = format!("/erp/crm/oportunidades/{id}");
        let triage = format!("{base}/triagem");
        let move_path = format!("/erp/crm/funil/oportunidades/{id}/etapa");
        let data = json!({"subject": "Triagem atualizada", "description": "Descrição de teste"});
        app.get(&detail)
            .acting_as(&demo.assistant)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("subject", Value::Null);
        app.patch(&triage)
            .acting_as(&demo.assistant)
            .json(data.clone())
            .await
            .assert_forbidden();
        assign(&app, &demo, id).await;
        app.get(&detail)
            .acting_as(&demo.assistant)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("subject", "Assunto restrito");
        app.patch(&triage)
            .acting_as(&demo.assistant)
            .json(data)
            .await
            .assert_redirect();
        app.get(&detail)
            .acting_as(&demo.assistant)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("subject", "Triagem atualizada");
        app.post(format!("{detail}/interactions"))
            .acting_as(&demo.assistant)
            .json(json!({"opportunity_id": id, "kind": "nota", "direction": "interna", "occurred_at": "2026-12-04T10:00", "summary": "Interação supervisionada"}))
            .await
            .assert_redirect();
        let follow_up = db::query!(
            "SELECT id FROM follow_ups WHERE firm_id = {firm_id} AND opportunity_id = {id} AND sequence = 1"
        )
        .scalar::<i64>()
        .await?
        .unwrap();
        app.post(format!("/erp/crm/follow-ups/{follow_up}/completion"))
            .acting_as(&demo.assistant)
            .json(json!({}))
            .await
            .assert_redirect();
        for (name, allowed) in [("Proposta enviada", true), ("Ganho", false), ("Perdido", false)] {
            let stage = stage(firm_id, name).await?;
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
        Ok(())
    })
    .await
}

#[laravel::test]
async fn supervised_member_who_is_not_the_assistant_gets_no_legal_access(app: Application) -> laravel::Result<()> {
    Box::pin(async {
        let demo = demo(&app).await?;
        let (contact, id) = opportunity(&app, &demo).await?;
        let firm_id = demo.firm.id;
        assign(&app, &demo, id).await;
        let peer = supervised_peer(&demo).await?;
        let detail = format!("/erp/crm/contacts/{contact}");
        app.get(&detail)
            .acting_as(&peer)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("subject", Value::Null);
        app.patch(format!("/erp/crm/oportunidades/{id}/triagem"))
            .acting_as(&peer)
            .json(json!({"subject": "Invadido"}))
            .await
            .assert_forbidden();
        app.post(format!("{detail}/interactions"))
            .acting_as(&peer)
            .json(json!({"opportunity_id": id, "kind": "nota", "direction": "interna", "occurred_at": "2026-12-04T10:00", "summary": "Não deveria"}))
            .await
            .assert_forbidden();
        app.patch(format!("/erp/crm/funil/oportunidades/{id}/etapa"))
            .acting_as(&peer)
            .json(json!({"stage_id": stage(firm_id, "Proposta enviada").await?}))
            .await
            .assert_forbidden();
        let follow_up = db::query!(
            "SELECT id FROM follow_ups WHERE firm_id = {firm_id} AND opportunity_id = {id} AND sequence = 1"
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

#[laravel::test]
async fn member_without_supervisor_is_view_only(app: Application) -> laravel::Result<()> {
    Box::pin(async {
        let demo = demo(&app).await?;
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
        let detail = format!("/erp/crm/contacts/{contact}");
        app.get(&detail)
            .acting_as(&demo.assistant)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("subject", Value::Null);
        app.patch(format!("/erp/crm/oportunidades/{id}/triagem"))
            .acting_as(&demo.assistant)
            .json(json!({"subject": "Tentativa"}))
            .await
            .assert_forbidden();
        app.post(format!("{detail}/interactions"))
            .acting_as(&demo.assistant)
            .json(json!({"opportunity_id": id, "kind": "nota", "direction": "interna", "occurred_at": "2026-12-04T10:00", "summary": "Tentativa"}))
            .await
            .assert_forbidden();
        app.patch(format!("/erp/crm/funil/oportunidades/{id}/etapa"))
            .acting_as(&demo.assistant)
            .json(json!({"stage_id": stage(firm_id, "Proposta enviada").await?}))
            .await
            .assert_forbidden();
        Ok(())
    })
    .await
}

#[laravel::test]
async fn reminders_include_responsible_lawyer_and_assistant(app: Application) -> laravel::Result<()> {
    let demo = demo(&app).await?;
    let firm_id = demo.firm.id;
    let (contact, id) = opportunity(&app, &demo).await?;
    assign(&app, &demo, id).await;
    let follow_up =
        db::query!("SELECT id FROM follow_ups WHERE firm_id = {firm_id} AND opportunity_id = {id} AND sequence = 1")
            .scalar::<i64>()
            .await?
            .unwrap();
    let now = laravel::now().timestamp() + laravel::time::SignedDuration::from_hours(24 * 30);
    Box::pin(follow_ups::sweep(now)).await?;
    assert_eq!(
        last_activity(firm_id, "follow_up.due", follow_up).await?,
        json!({
            "opportunity_id": id,
            "contact_id": contact,
            "sequence": 1,
            "recipient_member_ids": [demo.supervisor_id, demo.assistant_id]
        })
    );
    Ok(())
}

#[laravel::test]
async fn automatic_distribution_excludes_supervised_members(app: Application) -> laravel::Result<()> {
    let demo = demo(&app).await?;
    let firm_id = demo.firm.id;
    let lawyer = FirmUser::active_in_firm(demo.lawyer.id, firm_id).await?.unwrap();
    let assistant = FirmUser::active_in_firm(demo.assistant.id, firm_id).await?.unwrap();
    db::query!("UPDATE firms SET crm_auto_distribution_enabled = TRUE WHERE id = {firm_id}")
        .update()
        .await?;
    // The supervised member is the only exact match for the area, so a leaky query would pick them.
    db::query!(
        "INSERT INTO firm_user_practice_areas (firm_id, firm_user_id, practice_area) VALUES
            ({firm_id}, {assistant.id}, 'civel'), ({firm_id}, {lawyer.id}, 'outro')"
    )
    .statement()
    .await?;
    app.post("/erp/crm/contacts")
        .acting_as(&demo.admin)
        .json(json!({"name": "Distribuição supervisionada", "practice_area": "civel"}))
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let responsible = db::query!("SELECT responsible_member_id FROM opportunities WHERE firm_id = {firm_id}")
        .scalar::<Option<i64>>()
        .await?;
    assert_eq!(responsible, Some(Some(lawyer.id)));
    Ok(())
}
