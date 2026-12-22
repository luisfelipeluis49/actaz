//! What the planner and the agents are told (#393): the types, the tools and today's date.

use super::super::{ScriptedProvider, app_with_gemini, completion, enable_erp_ai, system_prompt};
use super::{SubagentType, WEDNESDAY, setup_firm_and_admin};
use crate::common::parse::instant;
use app::models::{AgentRun, AgentSession};
use app::services::agent_runtime::tools::find;
use app::services::agent_runtime::{RuntimeBudgets, execute_run_with_budgets};
use app::services::pii_redaction::{PlaceholderMap, redact};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::SignedDuration;
use serde_json::json;

fn everyday_agents() -> impl Iterator<Item = SubagentType> {
    SubagentType::ALL.into_iter().filter(|agent| !agent.is_legal_workflow())
}

#[laravel::test]
async fn every_agent_knows_the_local_date_and_the_coming_days(app: Application) {
    app.travel_to(instant(WEDNESDAY));
    for agent in SubagentType::ALL {
        let prompt = agent.system_prompt();
        let today = "Hoje é quarta-feira, 14/03/2029 (data ISO 2029-03-14), 12:00 no horário de Brasília.";
        assert!(prompt.contains(today), "{}: {prompt}", agent.as_str());
        assert!(prompt.contains("quinta-feira = 2029-03-15; sexta-feira = 2029-03-16;"));
    }
    // 23:30 in São Paulo is already the next day in UTC.
    app.travel_to(instant("2029-03-15T02:30:00Z"));
    assert!(
        SubagentType::Agenda
            .system_prompt()
            .contains("Hoje é quarta-feira, 14/03/2029")
    );
}

/// The gate in front of the provider replaces what looks like a phone number or a document. A date it replaced would
/// reach the model as a placeholder.
#[laravel::test]
async fn no_date_in_a_prompt_looks_like_personal_data(app: Application) {
    let first_day = instant("2028-01-01T13:21:00Z");
    for day in 0..366 {
        app.travel_to(first_day + SignedDuration::from_hours(24 * day));
        let prompt = SubagentType::Agenda.system_prompt();
        assert_eq!(redact(&prompt, &mut PlaceholderMap::default()), prompt);
    }
    for agent in SubagentType::ALL {
        let prompt = agent.system_prompt();
        assert_eq!(
            redact(&prompt, &mut PlaceholderMap::default()),
            prompt,
            "{}",
            agent.as_str()
        );
    }
}

#[laravel::test]
async fn agents_are_told_about_their_own_tools_only(_: Application) {
    for agent in SubagentType::ALL {
        let prompt = agent.system_prompt();
        let quoted = prompt.split('`').skip(1).step_by(2);
        for name in quoted.filter(|name| find(name).is_some()) {
            assert!(
                agent.allowed_tools().contains(&name),
                "{} is told about {name}, which it can't call",
                agent.as_str()
            );
        }
    }
    for agent in everyday_agents() {
        let prompt = agent.system_prompt();
        let told = |name: &str| {
            prompt.contains(&format!("`{name}`")) || (name.starts_with("propose_") && prompt.contains("`propose_*`"))
        };
        for name in agent.allowed_tools() {
            assert!(told(name), "{} never hears about {name}", agent.as_str());
        }
    }
}

#[test]
fn the_new_agents_have_a_name_and_a_label() {
    for (agent, name, label) in [
        (SubagentType::Agenda, "agenda", "Agenda"),
        (SubagentType::Atendimento, "atendimento", "Atendimento"),
    ] {
        assert_eq!((agent.as_str(), agent.label_pt()), (name, label));
        assert_eq!(SubagentType::from_str_name(name), Some(agent));
        assert!(!agent.is_legal_workflow());
    }
}

/// The planner chooses among the everyday agents; the legal workflows are started by a person.
#[laravel::test(app = app_with_gemini)]
async fn the_planner_is_offered_every_everyday_agent(_: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        title_encrypted: "Minha semana".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        status: "queued".to_string(),
        prompt_encrypted: "O que tenho na agenda?".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let plan = json!({ "subtasks": [{ "agent_type": "agenda", "objective": "Listar os compromissos da semana" }] });
    let provider = ScriptedProvider::new([completion(&plan.to_string(), vec![], 10, "plan")]);
    let budgets = RuntimeBudgets::default();
    Box::pin(execute_run_with_budgets(&provider, &admin, run, budgets)).await?;

    let requests = provider.requests();
    let planner = system_prompt(&requests[0]);
    assert!(planner.contains("orquestrador"));
    for agent in SubagentType::ALL {
        let offered = planner.contains(&format!("`{}` (", agent.as_str()));
        assert_eq!(offered, !agent.is_legal_workflow(), "{}", agent.as_str());
    }
    assert!(system_prompt(&requests[1]).contains("especializado em Agenda"));
    Ok(())
}
