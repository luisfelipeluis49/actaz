use app::models::{Contact, Firm, FirmUser, LegalCase, User};
use app::seeders;
use laravel::testing::prelude::*;
use laravel::{db, model::create};

async fn seeded(app: &Application) -> laravel::Result<(Firm, User, User, User)> {
    app.seed(seeders::database).await;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    Ok((
        firm,
        user("admin").await?,
        user("autonomo").await?,
        user("colaborador").await?,
    ))
}

async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

async fn opportunity(firm_id: i64, name: &str) -> laravel::Result<(Contact, i64)> {
    let contact = create!(Contact::factory() { firm_id: firm_id, name: name }).await?;
    let contact_id = contact.id;
    db::transaction(async |tx| {
        app::services::crm_funnel::lock_funnel(tx, firm_id).await?;
        db::query!("SELECT id FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id} FOR UPDATE")
            .scalar::<i64>()
            .await?;
        app::services::crm_funnel::create_initial_opportunity(
            tx,
            firm_id,
            contact_id,
            laravel::time::civil::date(2026, 12, 4),
            None,
            "outro",
        )
        .await
    })
    .await?;
    let id = db::query!("SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    Ok((contact, id))
}

async fn client(firm_id: i64, name: &str) -> laravel::Result<Contact> {
    create!(Contact::factory() { firm_id: firm_id, name: name, contact_type: "client", status: "inactive" }).await
}

fn path(id: i64, segment: &str) -> String {
    format!("/erp/crm/funil/oportunidades/{id}/{segment}")
}

const JUSTIFICATION: &str = "Revisão ética concluída com justificativa registrada.";

#[laravel::test]
async fn win_requires_clearance_for_each_current_hit(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, collaborator) = seeded(&app).await?;
    let (lead, id) = opportunity(firm.id, "Pessoa assistida").await?;
    client(firm.id, "Companhia Árvore Ltda.").await?;
    let member = FirmUser::active_in_firm(lawyer.id, firm.id).await?.unwrap();
    let member_id = member.id;
    db::query!("UPDATE opportunities SET responsible_member_id = {member_id} WHERE firm_id = {firm.id} AND id = {id}")
        .update()
        .await?;
    let stage = db::query!("SELECT id FROM funnel_stages WHERE firm_id = {firm.id} AND kind = 'won'")
        .scalar::<i64>()
        .await?
        .unwrap();

    // CED arts. 19–21 and LGPD art. 6º III: gather only party identifiers in staff triage.
    let saved = app
        .post(path(id, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name":"companhia arvore", "document":"529.982.247-25"}))
        .await;
    saved.assert_ok().assert_json_path("report.hits.0.kind", "exact_name");
    let snapshot = saved.json()["report"]["snapshot"].as_str().unwrap().to_owned();
    app.patch(path(id, "etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id": stage}))
        .await
        .assert_status(409)
        .assert_json_path("hits.0.name", "Companhia Árvore Ltda.");
    app.assert_database_has(
        "contacts",
        json!({"firm_id":firm.id,"id":lead.id,"contact_type":"lead"}),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({"firm_id":firm.id,"subject_id":id,"action":"opportunity.conflict_blocked"}),
    )
    .await;
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&collaborator)
        .json(json!({"snapshot":snapshot,"justification":JUSTIFICATION}))
        .await
        .assert_forbidden();
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&lawyer)
        .json(json!({"snapshot":snapshot,"justification":JUSTIFICATION}))
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.cleared", true);

    client(firm.id, "Companhia Arvore EPP").await?;
    let blocked = app
        .patch(path(id, "etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id": stage}))
        .await;
    blocked.assert_status(409);
    let refreshed = blocked.json()["snapshot"].as_str().unwrap().to_owned();
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&admin)
        .json(json!({"snapshot":snapshot,"justification":JUSTIFICATION}))
        .await
        .assert_status(409);
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&admin)
        .json(json!({"snapshot":refreshed,"justification":JUSTIFICATION}))
        .await
        .assert_ok();
    app.patch(path(id, "etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id": stage}))
        .await
        .assert_redirect();
    app.assert_database_has(
        "contacts",
        json!({"firm_id":firm.id,"id":lead.id,"contact_type":"client"}),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn matching_is_firm_scoped_and_editor_is_legal_triage(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, collaborator) = seeded(&app).await?;
    let foreign = create!(Firm::factory() {}).await?;
    let (_, local_id) = opportunity(firm.id, "Contato local").await?;
    let (_, foreign_id) = opportunity(foreign.id, "Contato estrangeiro").await?;
    let overseas = client(foreign.id, "Sociedade Girassol").await?;
    let party_id = db::query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key)
        VALUES ({foreign.id}, {foreign_id}, {overseas.name}, 'sociedade girassol') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    app.post(path(local_id, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name":"Sociedade Girassol"}))
        .await
        .assert_ok()
        .assert_json_path("report.hits", json!([]));
    app.get(path(foreign_id, "partes-contrarias"))
        .acting_as(&admin)
        .await
        .assert_not_found();
    app.delete(path(local_id, &format!("partes-contrarias/{party_id}")))
        .acting_as(&admin)
        .await
        .assert_not_found();
    app.post(path(foreign_id, "liberacoes-de-conflito"))
        .acting_as(&admin)
        .json(json!({"snapshot":"","justification":JUSTIFICATION}))
        .await
        .assert_not_found();

    app.get(path(local_id, "partes-contrarias"))
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    app.post(path(local_id, "partes-contrarias"))
        .acting_as(&collaborator)
        .json(json!({"party_name":"Sociedade Girassol"}))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn checks_cnpj_and_similarity_and_supports_exact_only_fallback(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
    let (_, id) = opportunity(firm.id, "Pessoa atendida").await?;
    let registered = client(firm.id, "Nome empresarial anterior").await?;
    db::query!(
        "INSERT INTO domicilio_clients (firm_id, contact_id, legal_name, cnpj)
        VALUES ({firm.id}, {registered.id}, {registered.name}, '11222333000181')"
    )
    .insert()
    .await?;
    client(firm.id, "Escritório Mirante").await?;

    let saved = app
        .post(path(id, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name":"Nome novo", "document":"11.222.333/0001-81"}))
        .await;
    saved.assert_ok().assert_json_path("report.hits.0.kind", "document");
    assert!(!saved.json().to_string().contains("11222333000181"));
    let (ciphertext, index) = db::query!(
        "SELECT document, document_index FROM opportunity_opposing_parties
        WHERE firm_id = {firm.id} AND opportunity_id = {id}"
    )
    .select_as::<(String, String)>()
    .await?
    .remove(0);
    assert_ne!(ciphertext, "11222333000181");
    assert_eq!(laravel::crypt::decrypt_string(&ciphertext)?, "11222333000181");
    let local_index = app::services::crm_conflicts::document_index(firm.id, "11222333000181")?;
    assert_eq!(index, local_index);
    let foreign = create!(Firm::factory() {}).await?;
    assert_ne!(
        index,
        app::services::crm_conflicts::document_index(foreign.id, "11222333000181")?
    );

    app.post(path(id, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name":"Escritorio Miranti"}))
        .await
        .assert_ok()
        .assert_json_path("report.similar_names_available", true)
        .assert_json_path("report.hits.1.kind", "similar_name");
    let similar = db::query!("SELECT crm_conflict_similarity('escritorio mirante', 'escritorio miranti') >= 0.6::real")
        .scalar::<bool>()
        .await?;
    assert_eq!(similar, Some(true));

    db::query!("DROP FUNCTION crm_conflict_similarity(text,text)")
        .statement()
        .await?;
    let fallback = app.post(path(id, "verificacoes-de-conflito")).acting_as(&admin).await;
    fallback
        .assert_ok()
        .assert_json_path("report.similar_names_available", false);
    assert_eq!(fallback.json()["report"]["hits"].as_array().unwrap().len(), 1);
    Ok(())
}

#[laravel::test]
async fn screens_between_two_leads_in_each_direction(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
    let (_, first) = opportunity(firm.id, "Empresa Canário Ltda.").await?;
    let (_, second) = opportunity(firm.id, "Empresa Cerejeira").await?;
    app.post(path(first, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name":"Empresa Cerejeira S/A"}))
        .await
        .assert_ok()
        .assert_json_path("report.hits", json!([]));
    app.post(path(second, "verificacoes-de-conflito"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.source", "lead_opponent");
    app.post(path(second, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name":"Terceiro sem relação"}))
        .await
        .assert_ok();
    app.post(path(first, "verificacoes-de-conflito"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.source", "lead");
    Ok(())
}

#[laravel::test]
async fn sealed_case_hits_reuse_visibility_and_stay_redacted_in_win_errors(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded(&app).await?;
    let (_, id) = opportunity(firm.id, "Titular da consulta").await?;
    let mut case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    let party_name = "Escritório Mirante";
    case.write_text(
        app::models::legal_case::CaseText {
            title: "Título protegido".into(),
            opposing_party: Some(party_name.into()),
            ..Default::default()
        },
        true,
    )
    .await?;
    // A similar sealed match is discovered without disclosing its identity in the error or to an unauthorized lawyer.
    let saved = app
        .post(path(id, "partes-contrarias"))
        .acting_as(&lawyer)
        .json(json!({"party_name":"Escritório Miranti"}))
        .await;
    saved
        .assert_ok()
        .assert_json_path("report.hits.0.name", "Possível conflito com processo sigiloso")
        .assert_json_path("report.hits.0.case_id", json!(null))
        .assert_json_path("report.hits.0.kind", json!(null));
    assert!(!saved.json().to_string().contains(party_name));
    app.post(path(id, "verificacoes-de-conflito"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.case_id", case.id)
        .assert_json_path("report.hits.0.name", party_name)
        .assert_json_path("report.hits.0.kind", "similar_name");
    let stage = db::query!("SELECT id FROM funnel_stages WHERE firm_id = {firm.id} AND kind = 'won'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.patch(path(id, "etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id": stage}))
        .await
        .assert_status(409)
        .assert_json_path("hits.0.name", "Possível conflito com processo sigiloso")
        .assert_json_path("hits.0.case_id", json!(null));
    Ok(())
}

#[laravel::test]
async fn clearance_evidence_is_encrypted_and_append_only(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded(&app).await?;
    let (_, id) = opportunity(firm.id, "Solicitante da consulta").await?;
    client(firm.id, "Empresa Ipe").await?;
    let prepared = app
        .post(path(id, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name":"Empresa Ipê"}))
        .await;
    prepared.assert_ok();
    let snapshot = prepared.json()["report"]["snapshot"].as_str().unwrap().to_owned();
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&lawyer)
        .json(json!({"snapshot":snapshot,"justification": JUSTIFICATION}))
        .await
        .assert_forbidden();
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&admin)
        .json(json!({"snapshot":snapshot,"justification":"Muito curto"}))
        .await
        .assert_status(422);
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&admin)
        .json(json!({"snapshot":snapshot,"justification": JUSTIFICATION}))
        .await
        .assert_ok();

    let row = db::query!(
        "SELECT id, justification FROM conflict_clearances WHERE firm_id = {firm.id} AND opportunity_id = {id}"
    )
    .select_as::<(i64, String)>()
    .await?
    .remove(0);
    assert_ne!(row.1, JUSTIFICATION);
    assert_eq!(laravel::crypt::decrypt_string(&row.1)?, JUSTIFICATION);
    for statement in [
        "UPDATE conflict_clearances SET justification = 'alterada'",
        "DELETE FROM conflict_clearances",
        "TRUNCATE conflict_clearances",
    ] {
        let error = db::transaction(async |tx| tx.query(statement).statement().await)
            .await
            .unwrap_err();
        assert!(format!("{error:?}").contains("Conflict clearance evidence is append-only"));
    }
    app.assert_database_has(
        "conflict_clearances",
        json!({"firm_id":firm.id,"opportunity_id":id,"id":row.0}),
    )
    .await;
    Ok(())
}

fn with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", "test-only-old-key-for-conflicts!")
        .create()
}

#[laravel::test(app = with_previous_key)]
async fn rotates_conflict_evidence_without_changing_audit_fingerprints(app: Application) -> laravel::Result<()> {
    use laravel::crypt::{Cipher, Encrypted, Encrypter};

    let (firm, admin, _, _) = seeded(&app).await?;
    let (_, id) = opportunity(firm.id, "Pessoa da consulta").await?;
    let old = Encrypter::new("test-only-old-key-for-conflicts!", Cipher::Aes256Cbc)?;
    let digits = "52998224725";
    let document = old.encrypt_string(digits)?;
    let justification = old.encrypt_string(JUSTIFICATION)?;
    let fingerprints = json!(["historical-fingerprint"]);
    db::query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key, document, document_index)
        VALUES ({firm.id}, {id}, 'Pessoa Adversa', 'pessoa adversa', {document}, repeat('a', 64))"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO conflict_clearances (firm_id, opportunity_id, actor_user_id, justification, fingerprints)
        VALUES ({firm.id}, {id}, {admin.id}, {justification}, {fingerprints})"
    )
    .insert()
    .await?;

    app.command("sealed:rotate-keys").await.assert_successful();
    let (document, index) = db::query!(
        "SELECT document, document_index FROM opportunity_opposing_parties
        WHERE firm_id = {firm.id} AND opportunity_id = {id}"
    )
    .select_as::<(Encrypted<String>, String)>()
    .await?
    .remove(0);
    let row = db::query!(
        "SELECT justification, fingerprints FROM conflict_clearances
        WHERE firm_id = {firm.id} AND opportunity_id = {id}"
    )
    .select_one()
    .await?
    .unwrap();
    let justification: Encrypted<String> = row.try_get("justification")?;
    assert!(!document.uses_previous_key());
    assert!(!justification.uses_previous_key());
    assert_eq!(document.as_str(), digits);
    assert_eq!(justification.as_str(), JUSTIFICATION);
    assert_eq!(index, app::services::crm_conflicts::document_index(firm.id, digits)?);
    assert_eq!(row.try_get::<serde_json::Value>("fingerprints")?, fingerprints);
    Ok(())
}

#[laravel::test]
async fn responsible_lawyer_clears_only_visible_hits(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded(&app).await?;
    let (_, id) = opportunity(firm.id, "Pessoa interessada").await?;
    client(firm.id, "Companhia Mariana").await?;
    let member = FirmUser::active_in_firm(lawyer.id, firm.id).await?.unwrap();
    db::query!("UPDATE opportunities SET responsible_member_id = {member.id} WHERE firm_id = {firm.id} AND id = {id}")
        .update()
        .await?;
    let mut cases = Vec::new();
    for name in ["Companhia Marina", "Companhia Mariena"] {
        let mut case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
        case.write_text(
            app::models::legal_case::CaseText {
                title: "Título protegido".into(),
                opposing_party: Some(name.into()),
                ..Default::default()
            },
            true,
        )
        .await?;
        cases.push(case.id);
    }

    let saved = app
        .post(path(id, "partes-contrarias"))
        .acting_as(&lawyer)
        .json(json!({"party_name":"Companhia Mariana"}))
        .await;
    saved.assert_ok().assert_json_count_at("report.hits", 2);
    let snapshot = saved.json()["report"]["snapshot"].as_str().unwrap().to_owned();
    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id":firm.id,"subject_id":id,"user_id":lawyer.id,"action":"opportunity.conflict_checked",
            "metadata":{"hits":2,"unresolved":2}
        }),
    )
    .await;

    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&lawyer)
        .json(json!({"snapshot":snapshot,"justification":JUSTIFICATION}))
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.cleared", true)
        .assert_json_path("report.hits.1.cleared", false)
        .assert_json_path("report.can_clear", false)
        .assert_json_path("report.unresolved", true);
    let stage = stage(firm.id, "won").await?;
    app.patch(path(id, "etapa"))
        .acting_as(&lawyer)
        .json(json!({"stage_id": stage}))
        .await
        .assert_status(409);

    let visible = app.post(path(id, "verificacoes-de-conflito")).acting_as(&admin).await;
    visible.assert_ok().assert_json_count_at("report.hits", 3);
    for case_id in cases {
        app.assert_database_has(
            "sealed_case_views",
            json!({
                "firm_id":firm.id,"legal_case_id":case_id,"user_id":admin.id,"surface":"crm_conflicts"
            }),
        )
        .await;
        app.assert_database_missing(
            "sealed_case_views",
            json!({
                "firm_id":firm.id,"legal_case_id":case_id,"user_id":lawyer.id
            }),
        )
        .await;
    }
    let snapshot = visible.json()["report"]["snapshot"].as_str().unwrap().to_owned();
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(&admin)
        .json(json!({"snapshot":snapshot,"justification":JUSTIFICATION}))
        .await
        .assert_ok()
        .assert_json_path("report.unresolved", false);
    app.patch(path(id, "etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id": stage}))
        .await
        .assert_redirect();
    Ok(())
}

async fn stage(firm_id: i64, kind: &str) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT id FROM funnel_stages WHERE firm_id = {firm_id} AND kind = {kind}")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}

#[laravel::test]
async fn opposing_parties_still_block_after_a_win_or_loss(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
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

    let (_, first) = opportunity(firm.id, "Sociedade Campos Verdes").await?;
    let (_, second) = opportunity(firm.id, "Empreendimentos Lavanda").await?;
    app.patch(path(second, "etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id":won}))
        .await
        .assert_redirect();
    app.post(path(first, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name":"Empreendimentos Lavanda"}))
        .await
        .assert_ok();
    app.patch(path(first, "etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id":won}))
        .await
        .assert_status(409)
        .assert_json_fragment(json!({"source":"client"}));
    Ok(())
}

#[laravel::test]
async fn closed_opportunities_reject_party_changes(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded(&app).await?;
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
    let (firm, admin, _, _) = seeded(&app).await?;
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
    let (firm, admin, _, _) = seeded(&app).await?;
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
    let (firm, admin, _, _) = seeded(&app).await?;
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
    let (firm, admin, lawyer, _) = seeded(&app).await?;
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
