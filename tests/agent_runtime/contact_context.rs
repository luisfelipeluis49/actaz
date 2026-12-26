//! Conversations about a contact: who may start one, what the model sees, and what is left of them once the contact is
//! merged or erased (#393, ADR 0083).

use super::proposals::limited_proposer;
use super::seed::{
    Asks, BASE, Links, about, ask, count_runs, install_planner, panel, seed_client_with_case, seed_contact,
    seed_proposal, seed_run, seed_session, seed_subtask, send,
};
use super::{app_with_gemini, enable_erp_ai, setup_firm_and_admin};
use crate::common::encrypted::text;
use app::config::filesystems::VAULT_DISK;
use app::models::{
    AgentProposal, AgentRun, AgentRunAttachment, AgentSession, AgentSubtask, Contact, Firm, LegalCase, User,
    VaultDocument,
};
use app::services::agents::{AgentTurn, CompletionRequest, MessageRole};
use app::services::{contact_merge, crm_retention, lgpd_requests};
use laravel::http::client::Attachment;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const NAME: &str = "Marina Sigilosa Prado";

/// The first message of the user in the request.
fn user_message(request: &CompletionRequest) -> &str {
    let messages = request.turns.iter().filter_map(|turn| match turn {
        AgentTurn::Message(message) if message.role == MessageRole::User => Some(message.content.as_str()),
        _ => None,
    });
    messages.into_iter().next().expect("user message")
}

#[laravel::test(app = app_with_gemini)]
async fn only_the_ids_of_the_case_and_the_contact_reach_the_model(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let provider = install_planner(&app, 1);
    let contact = seed_contact(firm.id, NAME).await?;
    let title = "TITULO_QUE_NAO_VAI_AO_MODELO";
    let case = create!(LegalCase::factory() { firm_id: firm.id, title: title.to_string() }).await?;

    let body = json!({ "prompt": "Prepare o retorno", "legal_case_id": case.id, "contact_id": contact.id });
    let created = send(&app, &admin, ("POST", BASE), body, Asks::Json).await;
    created
        .assert_status(201)
        .assert_json_path("run.status", "completed")
        .assert_json_path("run.case.id", case.id)
        .assert_json_path("run.contact.id", contact.id)
        .assert_json_path("run.contact.label", NAME);

    let requests = provider.requests();
    assert_eq!(requests.len(), 3, "plan, step and synthesis");
    let plan = format!(
        "Processo vinculado: ID {}\nContato vinculado: ID {}\nSolicitação: Prepare o retorno",
        case.id, contact.id
    );
    assert_eq!(user_message(&requests[0]), plan);
    let step = format!(
        "Processo vinculado (legal_case_id): {}\nContato vinculado (contact_id): {}\nObjetivo: Consultar o processo",
        case.id, contact.id
    );
    assert_eq!(user_message(&requests[1]), step);
    let sent = format!("{requests:?}");
    for private in ["Marina", "Prado", "contato.sigiloso", "987654321", title] {
        assert!(!sent.contains(private), "{private} reached the model");
    }
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn follow_ups_stay_about_the_same_contact(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let provider = install_planner(&app, 2);
    let contact = seed_contact(firm.id, NAME).await?;

    let body = json!({ "prompt": "Prepare o retorno", "contact_id": contact.id.to_string() });
    let created = send(&app, &admin, ("POST", BASE), body, Asks::Json).await;
    created.assert_status(201).assert_json_path("run.case", Value::Null);
    let session_id = created.json()["run"]["session_id"].as_i64().unwrap();
    let session = AgentSession::find_or_fail(session_id).await?;
    assert_eq!(session.contact_id, Some(contact.id));

    let followed = ask(
        &app,
        &admin,
        &format!("{BASE}/{session_id}/runs"),
        "E agora?",
        Asks::Json,
    )
    .await;
    followed
        .assert_status(201)
        .assert_json_path("run.contact.id", contact.id);
    let plan = format!("Contato vinculado: ID {}\nSolicitação: E agora?", contact.id);
    assert!(provider.requests().iter().any(|request| user_message(request) == plan));
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn a_conversation_about_nobody_says_nothing_of_a_contact(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let provider = install_planner(&app, 1);

    let created = ask(&app, &admin, BASE, "Resuma o dia", Asks::Json).await;
    created.assert_status(201).assert_json_path("run.contact", Value::Null);
    let requests = provider.requests();
    assert_eq!(user_message(&requests[0]), "Solicitação: Resuma o dia");
    assert_eq!(user_message(&requests[1]), "Consultar o processo");
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn a_contact_out_of_reach_does_not_exist_for_the_assistant(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let own = seed_contact(firm.id, NAME).await?.id;
    let other_firm = create!(Firm::factory() {}).await?;
    let foreign = seed_contact(other_firm.id, "De Outro Escritório").await?.id;
    let anonymized = create!(Contact::factory() {
        firm_id: firm.id,
        anonymized_at: Some(laravel::now().timestamp()),
    })
    .await?;
    // Holds `agentes.usar`, not `crm.contacts.view`.
    let without_crm = limited_proposer(firm.id).await?;

    let before = count_runs().await?;
    for (user, contact_id) in [
        (&admin, 999_999_999),
        (&admin, foreign),
        (&admin, anonymized.id),
        (&without_crm, own),
    ] {
        let body = json!({ "prompt": "Prepare o retorno", "contact_id": contact_id });
        let refused = send(&app, user, ("POST", BASE), body, Asks::Json).await;
        assert_eq!(refused.status(), 404, "contact {contact_id} for {}", user.email);
    }
    assert_eq!(count_runs().await?, before);
    Ok(())
}

/// Somebody who lost the access to contacts cannot go on with an older conversation about one.
#[laravel::test(app = app_with_gemini)]
async fn a_follow_up_checks_the_contact_again(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let contact = seed_contact(firm.id, NAME).await?;
    let without_crm = limited_proposer(firm.id).await?;
    let session = seed_session(firm.id, without_crm.id, about(contact.id)).await?;

    let path = format!("{BASE}/{}/runs", session.id);
    ask(&app, &without_crm, &path, "E agora?", Asks::Json)
        .await
        .assert_status(404);
    assert_eq!(count_runs().await?, (1, 0));
    Ok(())
}

/// Starts a conversation with an attached PDF and returns the document that holds it.
pub(super) async fn attach_pdf(
    app: &Application,
    user: &User,
    links: &[(&str, String)],
) -> laravel::Result<VaultDocument> {
    let mut form = vec![("prompt", "Analise o anexo".to_string())];
    form.extend_from_slice(links);
    let request = app
        .post(BASE)
        .acting_as(user)
        .header("accept", "application/json")
        .form(form)
        .attach(
            "attachments",
            Attachment::from_data(b"%PDF-1.7\n%binary\x80\x81\n%%EOF".to_vec(), "anexo.pdf"),
        );
    let created = Box::pin(request.into_future()).await;
    created.assert_status(201);
    let run_id = created.json()["run"]["id"].as_i64().unwrap();
    let attachment = AgentRunAttachment::query()
        .filter(AgentRunAttachment::run_id.eq(run_id))
        .first_or_fail()
        .await?;
    VaultDocument::find_or_fail(attachment.vault_document_id).await
}

/// Documents of a contact are erased, merged and exported with them, so an attachment needs the link.
#[laravel::test(app = app_with_gemini)]
async fn an_attachment_is_filed_under_the_case_or_else_under_the_contact(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    install_planner(&app, 0);
    let contact = seed_contact(firm.id, NAME).await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    let contact_field = ("contact_id", contact.id.to_string());

    let document = attach_pdf(&app, &admin, std::slice::from_ref(&contact_field)).await?;
    assert_eq!((document.legal_case_id, document.contact_id), (None, Some(contact.id)));
    let document = attach_pdf(&app, &admin, &[contact_field, ("legal_case_id", case.id.to_string())]).await?;
    assert_eq!((document.legal_case_id, document.contact_id), (Some(case.id), None));
    Ok(())
}

/// Starts a conversation about the contact with a file, which the vault files under them.
async fn attach_about(app: &Application, user: &User, contact_id: i64) -> laravel::Result<VaultDocument> {
    install_planner(app, 0);
    let document = attach_pdf(app, user, &[("contact_id", contact_id.to_string())]).await?;
    assert_eq!(document.contact_id, Some(contact_id));
    Ok(document)
}

/// The document after an erasure, which must have cut its link to the run.
async fn detached(document: &VaultDocument) -> laravel::Result<VaultDocument> {
    let links = AgentRunAttachment::query()
        .filter(AgentRunAttachment::vault_document_id.eq(document.id))
        .count()
        .await?;
    assert_eq!(links, 0, "the run still holds the file");
    VaultDocument::find_or_fail(document.id).await
}

/// A finished run with an undecided proposal, one in execution and one waiting for approval, all about the contact.
async fn seed_work_about(firm_id: i64, user_id: i64, contact_id: i64) -> laravel::Result<[AgentRun; 3]> {
    let session = seed_session(firm_id, user_id, about(contact_id)).await?;
    let mut finished = seed_run(&session, "completed").await?;
    update!(finished {
        answer_encrypted: Some(format!("Resposta sobre {NAME}"))
    })
    .await?;
    seed_proposal(&finished, NAME).await?;
    let running = seed_run(&session, "running").await?;
    seed_subtask(&running, "running").await?;
    let waiting = seed_run(&session, "aguardando_aprovacao").await?;
    Ok([finished, running, waiting])
}

#[laravel::test(app = app_with_gemini)]
async fn a_merge_moves_the_conversations_to_the_kept_contact(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let source = seed_contact(firm.id, NAME).await?;
    let target = create!(Contact::factory() { firm_id: firm.id, name: "Marina Prado".to_string() }).await?;
    let document = attach_about(&app, &admin, source.id).await?;
    let runs = seed_work_about(firm.id, admin.id, source.id).await?;

    Box::pin(contact_merge::merge(&admin, firm.id, source.id, target.id)).await?;
    assert!(Contact::find(source.id).await?.is_none());
    let document = VaultDocument::find_or_fail(document.id).await?;
    assert_eq!((document.contact_id, document.erased_at), (Some(target.id), None));
    let session = AgentSession::find_or_fail(runs[0].session_id).await?;
    assert_eq!(session.contact_id, Some(target.id));
    for run in &runs {
        let after = AgentRun::find_or_fail(run.id).await?;
        assert_eq!((after.contact_id, &after.status), (Some(target.id), &run.status));
    }
    assert_eq!(panel(&app, &admin).await["runs"][0]["contact"]["label"], "Marina Prado");
    Ok(())
}

/// Nothing about the contact is left in the three runs, and nothing of them can go on.
async fn assert_work_erased(app: &Application, user: &User, runs: &[AgentRun; 3], left: &str) -> laravel::Result<()> {
    let session = AgentSession::find_or_fail(runs[0].session_id).await?;
    assert_eq!((session.contact_id, text(&session.title_encrypted)), (None, left));
    for (run, status) in runs.iter().zip(["completed", "cancelled", "cancelled"]) {
        let after = AgentRun::find_or_fail(run.id).await?;
        assert_eq!((after.contact_id, after.status.as_str()), (None, status));
        assert_eq!(text(&after.prompt_encrypted), left);
        assert!(after.answer_encrypted.is_none() && after.plan_json_encrypted.is_none());
    }
    let step = AgentSubtask::query()
        .filter(AgentSubtask::run_id.eq(runs[1].id))
        .first_or_fail()
        .await?;
    assert_eq!(
        (step.status.as_str(), text(&step.objective_encrypted)),
        ("failed", left)
    );
    let proposal = AgentProposal::query()
        .filter(AgentProposal::run_id.eq(runs[0].id))
        .first_or_fail()
        .await?;
    assert_eq!((proposal.status.as_str(), proposal.decided_by_id), ("rejected", None));
    assert_eq!(
        (text(&proposal.title_encrypted), text(&proposal.payload_encrypted)),
        (left, left)
    );
    let shown = panel(app, user).await;
    assert_eq!(shown["counts"], json!({ "running": 0, "waiting": 0 }));
    assert!(!shown.to_string().contains(NAME));
    Ok(())
}

/// A run about nobody, which an erasure must leave alone.
async fn seed_bystander(firm_id: i64, user_id: i64) -> laravel::Result<AgentRun> {
    seed_run(&seed_session(firm_id, user_id, Links::default()).await?, "completed").await
}

#[laravel::test(app = app_with_gemini)]
async fn erasing_a_lead_erases_the_assistant_work_about_them(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let disk = storage::fake(VAULT_DISK)?;
    let lead = seed_contact(firm.id, NAME).await?;
    let document = attach_about(&app, &admin, lead.id).await?;
    disk.assert_exists(&document.storage_path).await;
    let runs = seed_work_about(firm.id, admin.id, lead.id).await?;
    let bystander = seed_bystander(firm.id, admin.id).await?;

    assert!(Box::pin(crm_retention::request_erasure(firm.id, lead.id, admin.id)).await?);
    assert_work_erased(&app, &admin, &runs, "[eliminado]").await?;
    let erased = detached(&document).await?;
    assert_eq!(
        (erased.contact_id, erased.lifecycle_state.as_str()),
        (None, "descartado")
    );
    assert!(erased.erased_at.is_some() && erased.title_encrypted.is_empty());
    disk.assert_missing(&document.storage_path).await;
    let untouched = AgentRun::find_or_fail(bystander.id).await?;
    assert_eq!(text(&untouched.prompt_encrypted), "Pedido de teste");
    Ok(())
}

/// A client with an open case is only anonymized in part, and the assistant's work about them goes too.
#[laravel::test(app = app_with_gemini)]
async fn a_partial_erasure_reaches_the_assistant_too(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let client = seed_client_with_case(firm.id, NAME).await?;
    let document = attach_about(&app, &admin, client.id).await?;
    let runs = seed_work_about(firm.id, admin.id, client.id).await?;
    let request = lgpd_requests::create_portal_request(firm.id, client.id, "eliminacao").await?;

    let decision = app
        .post(format!("/adm/lgpd/{}/decisao-eliminacao", request.id))
        .acting_as(&admin)
        .form([
            ("expected_revision", request.revision.to_string()),
            ("status", "atendida".to_string()),
            ("reason", "Processo judicial ativo (LGPD art. 7º, VI).".to_string()),
        ]);
    Box::pin(decision.into_future()).await.assert_redirect();
    assert!(Contact::find(client.id).await?.is_some());
    // The firm must keep the client's documents, so only the link to the run goes.
    let kept = detached(&document).await?;
    assert_eq!((kept.contact_id, kept.erased_at), (Some(client.id), None));
    assert_work_erased(&app, &admin, &runs, "[removido]").await
}
