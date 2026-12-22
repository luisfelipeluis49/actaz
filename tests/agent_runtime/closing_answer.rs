//! What the closing answer is told about the proposals of its run (#426).

use super::interruption::case_session;
use super::seed::{one_step_plan, seed_proposal, seed_run};
use super::{ScriptedProvider, app_with_gemini, completion};
use app::services::agent_runtime::{RuntimeBudgets, execute_run_with_budgets};
use app::services::agents::{AgentTurn, CompletionRequest};
use laravel::model::update;
use laravel::testing::prelude::*;

const ASKS_AGAIN: &str = "Preparei a tarefa. Você confirma a criação? [sem fonte vinculada]";

/// The two texts of the request that writes the closing answer: its rules and what it is written from.
fn closing_request(provider: &ScriptedProvider) -> (String, String) {
    let requests = provider.requests();
    let last: &CompletionRequest = requests.last().expect("a closing request");
    let texts: Vec<String> = last
        .turns
        .iter()
        .filter_map(|turn| match turn {
            AgentTurn::Message(message) => Some(message.content.clone()),
            _ => None,
        })
        .collect();
    (texts[0].clone(), texts[1].clone())
}

fn scripted() -> ScriptedProvider {
    ScriptedProvider::new([
        completion(&one_step_plan(), vec![], 10, "plan"),
        completion(ASKS_AGAIN, vec![], 10, "step"),
        completion("Tudo pronto [sem fonte vinculada]", vec![], 10, "closing"),
    ])
}

#[laravel::test(app = app_with_gemini)]
async fn the_closing_answer_knows_what_the_user_decided(_: Application) -> laravel::Result<()> {
    let (admin, _, session) = case_session().await?;
    let run = seed_run(&session, "queued").await?;
    for (title, status) in [
        ("Ligar para a cliente", "approved"),
        ("Conferir custas", "rejected"),
        ("Pedir certidão", "pending"),
    ] {
        let mut proposal = seed_proposal(&run, title).await?;
        update!(proposal {
            status: status.to_string()
        })
        .await?;
    }
    let other_run = seed_run(&session, "completed").await?;
    seed_proposal(&other_run, "Proposta de outra execução").await?;

    let provider = scripted();
    let finished = execute_run_with_budgets(&provider, &admin, run, RuntimeBudgets::default()).await?;
    assert_eq!(finished.status, "completed");

    let (rules, input) = closing_request(&provider);
    for line in [
        "- Ligar para a cliente: aprovada pelo usuário e já registrada",
        "- Conferir custas: recusada pelo usuário",
        "- Pedir certidão: pendente, à espera da decisão no cartão",
    ] {
        assert!(input.contains(line), "{line} is missing from:\n{input}");
    }
    assert!(!input.contains("Proposta de outra execução"));
    assert!(
        rules.contains("Nunca peça confirmação ou aprovação no texto"),
        "{rules}"
    );
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn a_run_without_proposals_does_not_mention_any(_: Application) -> laravel::Result<()> {
    let (admin, _, session) = case_session().await?;
    let run = seed_run(&session, "queued").await?;
    let provider = scripted();
    let finished = execute_run_with_budgets(&provider, &admin, run, RuntimeBudgets::default()).await?;
    assert_eq!(finished.status, "completed");
    let (_, input) = closing_request(&provider);
    assert!(!input.contains("Propostas desta execução"), "{input}");
    Ok(())
}
