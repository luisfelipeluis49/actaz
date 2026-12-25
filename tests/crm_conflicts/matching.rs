use app::models::{Contact, Firm, FirmUser, LegalCase, User};
use laravel::testing::prelude::*;
use laravel::{db, model::create};

use super::matrix::{case_of, opposing_party};
use super::{JUSTIFICATION, client, opportunity, path, seeded, stage};

#[laravel::test]
async fn win_requires_clearance_for_each_current_hit(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, collaborator) = seeded().await?;
    let (lead, id) = opportunity(firm.id, "Pessoa assistida").await?;
    client(firm.id, "Companhia Árvore Ltda.").await?;
    assign_responsible(firm.id, id, &lawyer).await?;
    let stage = stage(firm.id, "won").await?;

    let snapshot = block_win_on_first_hit(&app, &admin, id, stage).await;
    assert_blocked_win_is_logged(&app, firm.id, lead.id, id).await;
    clear_first_hit(&app, &collaborator, &lawyer, id, &snapshot).await;

    client(firm.id, "Companhia Arvore EPP").await?;
    let refreshed = block_win_on_new_hit(&app, &admin, id, stage).await;
    clear_stale_then_current_snapshot(&app, &admin, id, &snapshot, &refreshed).await;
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

async fn assign_responsible(firm_id: i64, id: i64, lawyer: &User) -> laravel::Result<()> {
    let member = FirmUser::active_in_firm(lawyer.id, firm_id).await?.unwrap();
    let member_id = member.id;
    db::query!("UPDATE opportunities SET responsible_member_id = {member_id} WHERE firm_id = {firm_id} AND id = {id}")
        .update()
        .await?;
    Ok(())
}

/// CED arts. 19–21 and LGPD art. 6º III: gather only party identifiers in staff triage.
async fn block_win_on_first_hit(app: &Application, admin: &User, id: i64, stage: i64) -> String {
    let saved = app
        .post(path(id, "partes-contrarias"))
        .acting_as(admin)
        .json(json!({"party_name":"companhia arvore", "document":"529.982.247-25"}))
        .await;
    saved.assert_ok().assert_json_path("report.hits.0.kind", "exact_name");
    let snapshot = saved.json()["report"]["snapshot"].as_str().unwrap().to_owned();
    app.patch(path(id, "etapa"))
        .acting_as(admin)
        .json(json!({"stage_id": stage}))
        .await
        .assert_status(409)
        .assert_json_path("hits.0.name", "Companhia Árvore Ltda.");
    snapshot
}

async fn assert_blocked_win_is_logged(app: &Application, firm_id: i64, lead_id: i64, id: i64) {
    app.assert_database_has(
        "contacts",
        json!({"firm_id":firm_id,"id":lead_id,"contact_type":"lead"}),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({"firm_id":firm_id,"subject_id":id,"action":"opportunity.conflict_blocked"}),
    )
    .await;
}

async fn clear_first_hit(app: &Application, collaborator: &User, lawyer: &User, id: i64, snapshot: &str) {
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(collaborator)
        .json(json!({"snapshot":snapshot,"justification":JUSTIFICATION}))
        .await
        .assert_forbidden();
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(lawyer)
        .json(json!({"snapshot":snapshot,"justification":JUSTIFICATION}))
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.cleared", true);
}

async fn block_win_on_new_hit(app: &Application, admin: &User, id: i64, stage: i64) -> String {
    let blocked = app
        .patch(path(id, "etapa"))
        .acting_as(admin)
        .json(json!({"stage_id": stage}))
        .await;
    blocked.assert_status(409);
    blocked.json()["snapshot"].as_str().unwrap().to_owned()
}

async fn clear_stale_then_current_snapshot(app: &Application, admin: &User, id: i64, stale: &str, current: &str) {
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(admin)
        .json(json!({"snapshot":stale,"justification":JUSTIFICATION}))
        .await
        .assert_status(409);
    app.post(path(id, "liberacoes-de-conflito"))
        .acting_as(admin)
        .json(json!({"snapshot":current,"justification":JUSTIFICATION}))
        .await
        .assert_ok();
}

#[laravel::test]
async fn matching_is_firm_scoped_and_editor_is_legal_triage(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, collaborator) = seeded().await?;
    let foreign = create!(Firm::factory() {}).await?;
    let (_, local_id) = opportunity(firm.id, "Contato local").await?;
    let (_, foreign_id) = opportunity(foreign.id, "Contato estrangeiro").await?;
    let party_id = foreign_opposing_party(&foreign, foreign_id).await?;
    assert_foreign_records_are_invisible(&app, &admin, local_id, foreign_id, party_id).await;
    assert_collaborator_is_refused(&app, &collaborator, local_id).await;
    Ok(())
}

async fn foreign_opposing_party(foreign: &Firm, foreign_id: i64) -> laravel::Result<i64> {
    let overseas = client(foreign.id, "Sociedade Girassol").await?;
    Ok(db::query!(
        "INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key)
        VALUES ({foreign.id}, {foreign_id}, {overseas.name}, 'sociedade girassol') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

async fn assert_foreign_records_are_invisible(
    app: &Application,
    admin: &User,
    local_id: i64,
    foreign_id: i64,
    party_id: i64,
) {
    app.post(path(local_id, "partes-contrarias"))
        .acting_as(admin)
        .json(json!({"party_name":"Sociedade Girassol"}))
        .await
        .assert_ok()
        .assert_json_path("report.hits", json!([]));
    app.get(path(foreign_id, "partes-contrarias"))
        .acting_as(admin)
        .await
        .assert_not_found();
    app.delete(path(local_id, &format!("partes-contrarias/{party_id}")))
        .acting_as(admin)
        .await
        .assert_not_found();
    app.post(path(foreign_id, "liberacoes-de-conflito"))
        .acting_as(admin)
        .json(json!({"snapshot":"","justification":JUSTIFICATION}))
        .await
        .assert_not_found();
}

async fn assert_collaborator_is_refused(app: &Application, collaborator: &User, local_id: i64) {
    app.get(path(local_id, "partes-contrarias"))
        .acting_as(collaborator)
        .await
        .assert_forbidden();
    app.post(path(local_id, "partes-contrarias"))
        .acting_as(collaborator)
        .json(json!({"party_name":"Sociedade Girassol"}))
        .await
        .assert_forbidden();
}

#[laravel::test]
async fn checks_cnpj_and_similarity_and_supports_exact_only_fallback(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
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
    assert_document_is_encrypted_and_firm_indexed(firm.id, id).await?;
    assert_similar_name_hit(&app, &admin, id).await?;
    assert_exact_only_fallback(&app, &admin, id).await?;
    Ok(())
}

/// The CPF or CNPJ of a client is in `finance_contact_documents`. It matches under another name, in both directions, and
/// a number that cannot be decrypted does not stop the check.
#[laravel::test]
async fn checks_the_registered_document_of_a_client(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let unreadable = client(firm.id, "Nair Quintela Prado").await?;
    register_document(firm.id, unreadable.id, admin.id, "not a ciphertext").await?;
    let known = client(firm.id, "Rosa Amália Teixeira").await?;
    let cpf = laravel::crypt::encrypt_string("52998224725")?;
    register_document(firm.id, known.id, admin.id, &cpf).await?;
    let (lead, id) = opportunity(firm.id, "Pessoa atendida").await?;

    let party = json!({"party_name": "Outra Grafia Qualquer", "document": "529.982.247-25"});
    app.post(path(id, "partes-contrarias"))
        .acting_as(&admin)
        .json(party)
        .await
        .assert_ok()
        .assert_json_path("report.message", json!(null))
        .assert_json_path("report.unreadable_record", true)
        .assert_json_path("report.hits.0.kind", "document")
        .assert_json_path("report.hits.0.contact_id", known.id)
        .assert_json_count_at("report.hits", 1);

    let (_, own) = opportunity(firm.id, "Terceira Pessoa Distinta").await?;
    let contact_id = db::query!("SELECT contact_id FROM opportunities WHERE id = {own}")
        .scalar::<i64>()
        .await?
        .unwrap();
    register_document(firm.id, contact_id, admin.id, &cpf).await?;
    app.post(path(own, "verificacoes-de-conflito"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.kind", "document")
        .assert_json_path("report.hits.0.source", "lead_opponent")
        .assert_json_path("report.hits.0.contact_id", lead.id);
    Ok(())
}

/// "Não informado" with a CPF is somebody: the document is compared, in both directions, and the text is not.
#[laravel::test]
async fn a_party_without_a_name_is_compared_by_its_document(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let known = client(firm.id, "Noêmia Valverde Rocha").await?;
    let cpf = laravel::crypt::encrypt_string("52998224725")?;
    register_document(firm.id, known.id, admin.id, &cpf).await?;
    let (_, id) = opportunity(firm.id, "Pessoa Atendida Primeiro").await?;
    let party = json!({"party_name": "Não informado", "document": "529.982.247-25"});
    app.post(path(id, "partes-contrarias"))
        .acting_as(&admin)
        .json(party)
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.kind", "document")
        .assert_json_path("report.hits.0.contact_id", known.id);
    let won = stage(firm.id, "won").await?;
    app.patch(path(id, "etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id": won}))
        .await
        .assert_status(409);

    // The other direction: a new lead with that CPF.
    let (person, own) = opportunity(firm.id, "Terceira Pessoa Distinta").await?;
    register_document(firm.id, person.id, admin.id, &cpf).await?;
    app.post(path(own, "verificacoes-de-conflito"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.source", "lead_opponent")
        .assert_json_path("report.hits.0.kind", "document");
    Ok(())
}

/// Twice "Não informado" is not twice the same person.
#[laravel::test]
async fn two_parties_without_a_name_do_not_match(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    case_of(firm.id, None, "Não informado").await?;
    let (_, id) = opportunity(firm.id, "Pessoa Atendida Depois").await?;
    opposing_party(firm.id, id, "Não informado").await?;
    app.post(path(id, "verificacoes-de-conflito"))
        .acting_as(&admin)
        .await
        .assert_json_path("report.unnamed_party", true)
        .assert_json_count_at("report.hits", 0);
    Ok(())
}

/// The form "Novo cliente" (#525) keeps the CPF or CNPJ only in `finance_contact_documents`.
#[laravel::test]
async fn a_client_from_the_registration_form_is_found_by_the_document(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    app.post("/erp/crm/clientes")
        .acting_as(&admin)
        .json(json!({"kind": "company", "name": "Cerâmica Jatobá Ltda.", "document": "11.222.333/0001-81"}))
        .await
        .assert_redirect();
    let known = Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::name.eq("Cerâmica Jatobá Ltda."))
        .first_or_fail()
        .await?;
    app.assert_database_missing("domicilio_clients", json!({"contact_id": known.id}))
        .await;
    let (_, id) = opportunity(firm.id, "Pessoa atendida").await?;
    app.post(path(id, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name": "Outra Grafia Qualquer", "document": "11222333000181"}))
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.kind", "document")
        .assert_json_path("report.hits.0.contact_id", known.id)
        .assert_json_count_at("report.hits", 1);
    Ok(())
}

async fn register_document(firm_id: i64, contact_id: i64, user_id: i64, value: &str) -> laravel::Result<()> {
    let member = FirmUser::active_in_firm(user_id, firm_id).await?.unwrap();
    db::query!(
        "INSERT INTO finance_contact_documents (firm_id, contact_id, document_kind, document_encrypted, updated_by)
         VALUES ({firm_id}, {contact_id}, 'cpf', {value}, {member.id})"
    )
    .insert()
    .await?;
    Ok(())
}

async fn assert_document_is_encrypted_and_firm_indexed(firm_id: i64, id: i64) -> laravel::Result<()> {
    let (ciphertext, index) = db::query!(
        "SELECT document, document_index FROM opportunity_opposing_parties
        WHERE firm_id = {firm_id} AND opportunity_id = {id}"
    )
    .select_as::<(String, String)>()
    .await?
    .remove(0);
    assert_ne!(ciphertext, "11222333000181");
    assert_eq!(laravel::crypt::decrypt_string(&ciphertext)?, "11222333000181");
    let local_index = app::services::crm_conflicts::document_index(firm_id, "11222333000181")?;
    assert_eq!(index, local_index);
    let foreign = create!(Firm::factory() {}).await?;
    assert_ne!(
        index,
        app::services::crm_conflicts::document_index(foreign.id, "11222333000181")?
    );
    Ok(())
}

async fn assert_similar_name_hit(app: &Application, admin: &User, id: i64) -> laravel::Result<()> {
    app.post(path(id, "partes-contrarias"))
        .acting_as(admin)
        .json(json!({"party_name":"Escritorio Miranti"}))
        .await
        .assert_ok()
        .assert_json_path("report.similar_names_available", true)
        .assert_json_path("report.hits.1.kind", "similar_name");
    let similar = db::query!("SELECT crm_conflict_similarity('escritorio mirante', 'escritorio miranti') >= 0.6::real")
        .scalar::<bool>()
        .await?;
    assert_eq!(similar, Some(true));
    Ok(())
}

async fn assert_exact_only_fallback(app: &Application, admin: &User, id: i64) -> laravel::Result<()> {
    db::query!("DROP FUNCTION crm_conflict_similarity(text,text)")
        .statement()
        .await?;
    let fallback = app.post(path(id, "verificacoes-de-conflito")).acting_as(admin).await;
    fallback
        .assert_ok()
        .assert_json_path("report.similar_names_available", false);
    assert_eq!(fallback.json()["report"]["hits"].as_array().unwrap().len(), 1);
    Ok(())
}

#[laravel::test]
async fn screens_between_two_leads_in_each_direction(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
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
    let (firm, admin, lawyer, _) = seeded().await?;
    let (_, id) = opportunity(firm.id, "Titular da consulta").await?;
    let party_name = "Escritório Mirante";
    let case = sealed_case_with_party(firm.id, party_name).await?;
    assert_hit_is_redacted_for_unauthorized_lawyer(&app, &lawyer, id, party_name).await;
    app.post(path(id, "verificacoes-de-conflito"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("report.hits.0.case_id", case.id)
        .assert_json_path("report.hits.0.name", party_name)
        .assert_json_path("report.hits.0.kind", "similar_name");
    let stage = stage(firm.id, "won").await?;
    app.patch(path(id, "etapa"))
        .acting_as(&admin)
        .json(json!({"stage_id": stage}))
        .await
        .assert_status(409)
        .assert_json_path("hits.0.source", "withheld_case")
        .assert_json_path("hits.0.name", "Possível conflito com processo sigiloso")
        .assert_json_path("hits.0.case_id", json!(null));
    Ok(())
}

async fn sealed_case_with_party(firm_id: i64, party_name: &str) -> laravel::Result<LegalCase> {
    let mut case = create!(LegalCase::factory() { firm_id: firm_id }).await?;
    case.write_text(
        app::models::legal_case::CaseText {
            title: "Título protegido".into(),
            opposing_party: Some(party_name.into()),
            ..Default::default()
        },
        true,
    )
    .await?;
    Ok(case)
}

/// A similar sealed match is discovered without disclosing its identity in the error or to an unauthorized lawyer.
async fn assert_hit_is_redacted_for_unauthorized_lawyer(app: &Application, lawyer: &User, id: i64, party_name: &str) {
    let saved = app
        .post(path(id, "partes-contrarias"))
        .acting_as(lawyer)
        .json(json!({"party_name":"Escritório Miranti"}))
        .await;
    saved
        .assert_ok()
        .assert_json_path("report.hits.0.name", "Possível conflito com processo restrito")
        .assert_json_path("report.hits.0.case_id", json!(null))
        .assert_json_path("report.hits.0.kind", json!(null));
    assert!(!saved.json().to_string().contains(party_name));
}
