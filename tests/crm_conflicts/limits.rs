use app::models::{FirmUser, User};
use laravel::db;
use laravel::testing::prelude::*;

use super::{JUSTIFICATION, client, opportunity, path, seeded, stage};

/// A client who was a party on a closed case still blocks the win on the opportunity that names them.
async fn assert_client_party_blocks_win(
    app: &Application,
    admin: &User,
    firm_id: i64,
    won: i64,
) -> laravel::Result<()> {
    let (_, first) = opportunity(firm_id, "Sociedade Campos Verdes").await?;
    let (_, second) = opportunity(firm_id, "Empreendimentos Lavanda").await?;
    app.patch(path(second, "etapa"))
        .acting_as(admin)
        .json(json!({"stage_id":won}))
        .await
        .assert_redirect();
    app.post(path(first, "partes-contrarias"))
        .acting_as(admin)
        .json(json!({"party_name":"Empreendimentos Lavanda"}))
        .await
        .assert_ok();
    app.patch(path(first, "etapa"))
        .acting_as(admin)
        .json(json!({"stage_id":won}))
        .await
        .assert_status(409)
        .assert_json_fragment(json!({"source":"client"}));
    Ok(())
}

#[laravel::test]
async fn opposing_parties_still_block_after_a_win_or_loss(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let won = stage(firm.id, "won").await?;
    let lost = stage(firm.id, "lost").await?;
    for outcome in [won, lost] {
        let subject = format!("Pereira Vitoriosa {outcome}");
        let (_, first) = opportunity(firm.id, &format!("Cliente Original {outcome}")).await?;
        app.post(path(first, "partes-contrarias"))
            .acting_as(&admin)
            .json(json!({"party_name":subject}))
            .await
            .assert_ok();
        let mut body = json!({"stage_id":outcome});
        if outcome == lost {
            body["loss_reason"] = json!("outro");
        }
        app.patch(path(first, "etapa"))
            .acting_as(&admin)
            .json(body)
            .await
            .assert_redirect();
        let (_, second) = opportunity(firm.id, &subject).await?;
        app.patch(path(second, "etapa"))
            .acting_as(&admin)
            .json(json!({"stage_id":won}))
            .await
            .assert_status(409)
            .assert_json_fragment(json!({"source":"lead_opponent"}));
    }

    assert_client_party_blocks_win(&app, &admin, firm.id, won).await?;
    Ok(())
}

#[laravel::test]
async fn closed_opportunities_reject_party_changes(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let won = stage(firm.id, "won").await?;
    let lost = stage(firm.id, "lost").await?;
    for outcome in [won, lost] {
        let (_, id) = opportunity(firm.id, "Pessoa atendida").await?;
        let saved = app
            .post(path(id, "partes-contrarias"))
            .acting_as(&admin)
            .json(json!({"party_name":"Terceiro sem relação"}))
            .await;
        saved.assert_ok();
        let party_id = saved.json()["parties"][0]["id"].as_i64().unwrap();
        let mut body = json!({"stage_id":outcome});
        if outcome == lost {
            body["loss_reason"] = json!("outro");
        }
        app.patch(path(id, "etapa"))
            .acting_as(&admin)
            .json(body)
            .await
            .assert_redirect();
        app.post(path(id, "partes-contrarias"))
            .acting_as(&admin)
            .json(json!({"party_name":"Parte apresentada após fechamento"}))
            .await
            .assert_status(409)
            .assert_see("Reabra a oportunidade");
        app.delete(path(id, &format!("partes-contrarias/{party_id}")))
            .acting_as(&admin)
            .await
            .assert_status(409);
        app.get(path(id, "partes-contrarias"))
            .acting_as(&admin)
            .await
            .assert_ok()
            .assert_json_count_at("parties", 1);
    }
    Ok(())
}

#[laravel::test]
async fn matches_secondary_cnpj_in_reverse_screening(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let (contact, id) = opportunity(firm.id, "Sociedade Rosa dos Ventos").await?;
    db::query!(
        "INSERT INTO domicilio_clients (firm_id, contact_id, legal_name, cnpj)
        VALUES ({firm.id}, {contact.id}, {contact.name}, '12345678000195'),
               ({firm.id}, {contact.id}, {contact.name}, '11222333000181')"
    )
    .insert()
    .await?;
    let (_, other) = opportunity(firm.id, "Empresa Bromélia").await?;
    app.post(path(other, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name":"Nome anterior", "document":"12.345.678/0001-95"}))
        .await
        .assert_ok();
    app.post(path(id, "verificacoes-de-conflito"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.kind", "document");
    Ok(())
}

#[laravel::test]
async fn short_names_only_match_exactly(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    client(firm.id, "Ana A").await?;
    let (_, id) = opportunity(firm.id, "Pessoa atendida").await?;
    let similar = db::query!("SELECT crm_conflict_similarity('ana', 'ana a') >= 0.6::real")
        .scalar::<bool>()
        .await?;
    assert_eq!(similar, Some(false));
    app.post(path(id, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name":"Ana"}))
        .await
        .assert_ok()
        .assert_json_count_at("report.hits", 0);
    app.post(path(id, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name":"Ana A"}))
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.kind", "exact_name");
    Ok(())
}

fn with_screening_limit() -> Application {
    app::testing::configure()
        .with_env("CRM_CONFLICT_MAX_CANDIDATES", "1")
        .create()
}

#[laravel::test(app = with_screening_limit)]
async fn incomplete_screening_blocks_win_and_audits_without_partial_hits(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let (_, id) = opportunity(firm.id, "Pessoa atendida").await?;
    client(firm.id, "Associação Orquídea").await?;
    client(firm.id, "Associação Bromélia").await?;
    app.post(path(id, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name":"Associação Orquídea"}))
        .await
        .assert_ok()
        .assert_json_path("report.can_clear", false);
    let won = stage(firm.id, "won").await?;
    app.patch(path(id, "etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id":won}))
        .await
        .assert_status(409)
        .assert_json_path("message", "Verificação de conflitos não concluída.")
        .assert_json_count_at("hits", 0);
    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id":firm.id,"subject_id":id,"action":"opportunity.conflict_checked","metadata":{"completed":false}
        }),
    )
    .await;
    app.assert_database_has("opportunities", json!({"firm_id":firm.id,"id":id,"status":"open"}))
        .await;
    Ok(())
}

#[laravel::test]
async fn reassignment_invalidates_the_previous_lawyers_clearance_authority(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded().await?;
    let (_, id) = opportunity(firm.id, "Pessoa atendida").await?;
    client(firm.id, "Associação Camélia").await?;
    let former_member = FirmUser::active_in_firm(lawyer.id, firm.id).await?.unwrap();
    let new_member = FirmUser::active_in_firm(admin.id, firm.id).await?.unwrap();
    for member_id in [former_member.id, new_member.id] {
        app.patch(format!("/erp/crm/funil/oportunidades/{id}"))
            .acting_as(&admin)
            .json(json!({"title":"Atendimento","practice_area":"outro","responsible_member_id":member_id}))
            .await
            .assert_redirect();
        if member_id == former_member.id {
            let results = app
                .post(path(id, "partes-contrarias"))
                .acting_as(&lawyer)
                .json(json!({"party_name":"Associação Camélia"}))
                .await;
            results.assert_ok().assert_json_path("report.can_clear", true);
        }
    }
    let results = app.post(path(id, "verificacoes-de-conflito")).acting_as(&admin).await;
    results.assert_ok().assert_json_path("report.can_clear", true);
    let snapshot = results.json()["report"]["snapshot"].as_str().unwrap().to_owned();
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&lawyer)
        .json(json!({"snapshot":snapshot,"justification":JUSTIFICATION}))
        .await
        .assert_forbidden();
    app.assert_database_missing(
        "conflict_clearances",
        json!({"firm_id":firm.id,"opportunity_id":id,"actor_user_id":lawyer.id}),
    )
    .await;
    Ok(())
}
