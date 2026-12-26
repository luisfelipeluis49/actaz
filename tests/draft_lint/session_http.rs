use crate::common::agents::{app_with_gemini, setup_firm_and_admin};
use crate::common::encrypted::{plain, text};
use app::models::agent_runtime::PROPOSAL_KIND_SAVE_VAULT_DRAFT;
use app::models::{
    AgentProposal, AgentRun, AgentSession, AgentSubtask, FirmUser, LegalCase, Permission, ProfilePermission, User,
};
use app::services::draft_lint::{
    RULE_CHATBOT_RESIDUE, RULE_DECORATIVE_MARKDOWN, RULE_FILLER_DISCLAIMER, RULE_FORCED_TRIAD,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use std::future::IntoFuture;

const ANSWER_TEXT: &str = concat!(
    "Claro! Aqui está o rascunho da análise.\n",
    "Vale ressaltar que o contrato estabelece foro de eleição em São Paulo."
);

const DRAFT_CONTENT: &str = concat!(
    "### Fatos\n### Direito\n### Pedidos\n",
    "A cláusula é não apenas válida, mas também exequível.\n",
    "📌 **Atenção:** revisar assinatura."
);

async fn seed_session_with_draft_proposal(
    firm_id: i64,
    user: &User,
    session_case_id: Option<i64>,
    proposal_case_id: Option<i64>,
) -> laravel::Result<(AgentSession, AgentRun, AgentProposal)> {
    let session = create!(AgentSession {
        firm_id: firm_id,
        user_id: user.id,
        legal_case_id: session_case_id,
        title_encrypted: "Sessão com rascunho".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm_id,
        session_id: session.id,
        user_id: user.id,
        legal_case_id: session_case_id,
        status: "completed".to_string(),
        prompt_encrypted: "Elabore minuta inicial".to_string(),
        answer_encrypted: Some(ANSWER_TEXT.to_string()),
        token_budget: 10_000,
        tokens_used: 120,
    })
    .await?;
    let proposal = seed_vault_draft_proposal(firm_id, proposal_case_id, &session, &run).await?;
    Ok((session, run, proposal))
}

async fn seed_vault_draft_proposal(
    firm_id: i64,
    legal_case_id: Option<i64>,
    session: &AgentSession,
    run: &AgentRun,
) -> laravel::Result<AgentProposal> {
    let subtask = create!(AgentSubtask {
        firm_id: firm_id,
        run_id: run.id,
        agent_type: "documentos".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Redigir minuta".to_string(),
        output_encrypted: Some("Minuta preparada.".to_string()),
        steps_used: 1,
        tokens_used: 40,
    })
    .await?;
    let payload = json!({
        "title": "Minuta de petição",
        "kind": "petition",
        "content": DRAFT_CONTENT,
    })
    .to_string();
    create!(AgentProposal {
        firm_id: firm_id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: subtask.id,
        legal_case_id: legal_case_id,
        agent_type: "documentos".to_string(),
        kind: PROPOSAL_KIND_SAVE_VAULT_DRAFT.to_string(),
        status: "pending".to_string(),
        title_encrypted: "Salvar minuta no Cofre".to_string(),
        payload_encrypted: payload,
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await
}

fn rule_ids(hints: &[Value]) -> Vec<&str> {
    hints.iter().filter_map(|h| h["rule_id"].as_str()).collect()
}

async fn assert_draft_unchanged(rendered_run: &Value, run_id: i64, proposal_id: i64) -> laravel::Result<()> {
    assert_eq!(rendered_run["answer"].as_str(), Some(ANSWER_TEXT));
    assert_eq!(
        rendered_run["proposals"][0]["payload"]["content"].as_str(),
        Some(DRAFT_CONTENT)
    );
    let reloaded_run = AgentRun::find(run_id).await?.expect("reloaded run");
    assert_eq!(
        plain(&reloaded_run.answer_encrypted).map(String::as_str),
        Some(ANSWER_TEXT)
    );
    let reloaded_prop = AgentProposal::find(proposal_id).await?.expect("reloaded proposal");
    let reloaded_payload: Value = serde_json::from_str(text(&reloaded_prop.payload_encrypted)).unwrap();
    assert_eq!(reloaded_payload["content"].as_str(), Some(DRAFT_CONTENT));
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn session_show_returns_draft_lint_hints_without_mutating_text(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (session, run, proposal) = seed_session_with_draft_proposal(firm.id, &admin, None, None).await?;

    let res = Box::pin(
        app.get(format!("/erp/juridico/agentes/{}", session.id))
            .acting_as(&admin)
            .into_future(),
    )
    .await;
    res.assert_ok();
    let page = res.assert_inertia();
    let rendered_run = &page.page().props["runs"][0];

    let run_hints = rendered_run["draft_lint_hints"].as_array().expect("run hints array");
    let run_rules = rule_ids(run_hints);
    assert!(run_rules.contains(&RULE_CHATBOT_RESIDUE));
    assert!(run_rules.contains(&RULE_FILLER_DISCLAIMER));
    assert!(
        run_hints
            .iter()
            .all(|h| !h["explanation"].as_str().unwrap_or("").is_empty())
    );

    let prop_hints = rendered_run["proposals"][0]["draft_lint_hints"]
        .as_array()
        .expect("proposal hints array");
    let prop_rules = rule_ids(prop_hints);
    assert!(prop_rules.contains(&RULE_DECORATIVE_MARKDOWN));
    assert!(prop_rules.contains(&RULE_FORCED_TRIAD));

    assert_draft_unchanged(rendered_run, run.id, proposal.id).await
}

async fn grant_agent_use(firm_id: i64, user: &User) -> laravel::Result<()> {
    let perm = Permission::query()
        .filter(Permission::key.eq("agentes.usar"))
        .first()
        .await?
        .expect("agentes.usar");
    let membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_id) & FirmUser::user_id.eq(user.id))
        .first()
        .await?
        .expect("membership");
    create!(ProfilePermission {
        profile_id: membership.profile_id,
        permission_id: perm.id,
    })
    .await?;
    Ok(())
}

async fn seal_case(case: &mut LegalCase) -> laravel::Result<()> {
    case.write_text(
        app::models::legal_case::CaseText {
            title: "Caso selado".to_string(),
            case_number: None,
            description: Some("Sigilo".to_string()),
            subject: None,
            opposing_party: None,
        },
        true,
    )
    .await
}

#[laravel::test(app = app_with_gemini)]
async fn redacted_sealed_run_returns_empty_draft_lint_hints(app: Application) -> laravel::Result<()> {
    let (firm, _, _) = setup_firm_and_admin().await?;
    let lawyer = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded autonomous lawyer");
    grant_agent_use(firm.id, &lawyer).await?;

    let mut case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso normal inicialmente".to_string(),
        status: "active".to_string(),
    })
    .await?;
    let (session, _, _) = seed_session_with_draft_proposal(firm.id, &lawyer, Some(case.id), Some(case.id)).await?;
    seal_case(&mut case).await?;

    let res = Box::pin(
        app.get(format!("/erp/juridico/agentes/{}", session.id))
            .acting_as(&lawyer)
            .into_future(),
    )
    .await;
    res.assert_ok();
    let page = res.assert_inertia();
    let rendered_run = &page.page().props["runs"][0];
    assert_eq!(rendered_run["draft_lint_hints"], json!([]));
    assert_eq!(rendered_run["proposals"][0]["draft_lint_hints"], json!([]));
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn redacted_proposal_only_sealed_case_returns_empty_draft_lint_hints(app: Application) -> laravel::Result<()> {
    let (firm, _, _) = setup_firm_and_admin().await?;
    let lawyer = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded autonomous lawyer");
    grant_agent_use(firm.id, &lawyer).await?;

    let mut case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso selado apenas na proposta".to_string(),
        status: "active".to_string(),
    })
    .await?;
    let (session, _, _) = seed_session_with_draft_proposal(firm.id, &lawyer, None, Some(case.id)).await?;
    seal_case(&mut case).await?;

    let res = Box::pin(
        app.get(format!("/erp/juridico/agentes/{}", session.id))
            .acting_as(&lawyer)
            .into_future(),
    )
    .await;
    res.assert_ok();
    let page = res.assert_inertia();
    let rendered_run = &page.page().props["runs"][0];
    assert_eq!(rendered_run["draft_lint_hints"], json!([]));
    assert_eq!(rendered_run["proposals"][0]["draft_lint_hints"], json!([]));
    Ok(())
}
