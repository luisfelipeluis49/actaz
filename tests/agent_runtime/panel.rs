//! What the assistant panel of the ERP shell lists, links and hides (#393, ADR 0083).

use super::erasure::read_case_summary;
use super::sealed::{assert_secret_free, create_sealed_case};
use super::seed::{
    Asks, BASE, Links, get_json, panel, run_ids, seed_contact, seed_executed, seed_proposal, seed_run, seed_session,
    seed_subtask, send,
};
use super::tools::agent_only_user;
use super::{app_with_gemini, enable_erp_ai, grant_agent_use, seeded_user, setup_firm_and_admin};
use crate::common::agents::app_with_ai_disabled;
use app::models::{AgentRun, AgentSession, LegalCase, User};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::Notify;

const HIDDEN: &str = "Conteúdo oculto por restrição de acesso ao processo.";
const ANSWER: &str = "RESPOSTA_COM_DADOS_DO_PROCESSO";

async fn open_case(firm_id: i64, title: &str) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm_id,
        title: title.to_string(),
        case_number: Some("0000001-23.2026.8.26.0100".to_string()),
    })
    .await
}

/// Two running and two waiting runs of the user, newest first.
async fn seed_open_runs(session: &AgentSession) -> laravel::Result<Vec<i64>> {
    let plan_to_approve = seed_run(session, "aguardando_aprovacao").await?.id;
    let undecided = seed_run(session, "completed").await?;
    seed_proposal(&undecided, "Memória por decidir").await?;
    let queued = seed_run(session, "queued").await?.id;
    let running = seed_run(session, "running").await?;
    // Counted once, as running: the proposal waits until the run ends.
    seed_proposal(&running, "Memória em andamento").await?;
    Ok(vec![running.id, queued, undecided.id, plan_to_approve])
}

#[laravel::test(app = app_with_gemini)]
async fn the_latest_finished_runs_fill_the_list_up_to_twelve(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let session = seed_session(firm.id, admin.id, Links::default()).await?;
    let open = seed_open_runs(&session).await?;
    let mut finished = Vec::new();
    for status in ["completed", "partial", "failed", "cancelled"].repeat(3) {
        finished.push(seed_run(&session, status).await?.id);
    }
    let colleague = seeded_user("autonomo@gammarogoncalves.com.br").await?;
    seed_run(&seed_session(firm.id, colleague.id, Links::default()).await?, "running").await?;

    let listed = panel(&app, &admin).await;
    assert_eq!(listed["ai_enabled"], true);
    assert_eq!(listed["counts"], json!({ "running": 2, "waiting": 2 }));
    let mut expected: Vec<i64> = finished.into_iter().rev().take(8).collect();
    expected.extend(open);
    assert_eq!(run_ids(&listed), expected);
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn no_open_run_is_dropped_for_the_limit(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let session = seed_session(firm.id, admin.id, Links::default()).await?;
    let mut expected = seed_open_runs(&session).await?;
    for _ in 0..9 {
        expected.insert(0, seed_run(&session, "aguardando_aprovacao").await?.id);
    }
    seed_run(&session, "completed").await?;

    let listed = panel(&app, &admin).await;
    assert_eq!(listed["counts"], json!({ "running": 2, "waiting": 11 }));
    assert_eq!(run_ids(&listed), expected, "thirteen open runs and no finished one");
    Ok(())
}

/// Nothing ends the wait for a decision, so the finished runs that wait are listed up to the newest twelve, too.
#[laravel::test(app = app_with_gemini)]
async fn all_waiting_runs_are_counted_and_the_newest_are_listed(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let session = seed_session(firm.id, admin.id, Links::default()).await?;
    // Its undecided run is the oldest of thirteen.
    let oldest = seed_open_runs(&session).await?;
    let mut expected = vec![oldest[0], oldest[1], oldest[3]];
    for status in ["completed", "partial", "failed", "cancelled"].repeat(3) {
        let undecided = seed_run(&session, status).await?;
        seed_proposal(&undecided, "Memória por decidir").await?;
        expected.insert(0, undecided.id);
        if status == "failed" {
            expected.insert(0, seed_run(&session, "queued").await?.id);
        }
    }
    seed_run(&session, "completed").await?;

    let listed = panel(&app, &admin).await;
    assert_eq!(listed["counts"], json!({ "running": 5, "waiting": 14 }));
    assert_eq!(run_ids(&listed), expected, "twelve that wait and six unfinished ones");
    Ok(())
}

/// The panel asks most often just when runs end. One that ends while the list is read stays what it was at first.
#[laravel::test(app = app_with_gemini)]
async fn a_run_that_ends_while_the_list_is_read_is_listed_once(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let session = seed_session(firm.id, admin.id, Links::default()).await?;
    let mut run = seed_run(&session, "running").await?;
    let run_id = run.id;
    seed_proposal(&run, "Memória por decidir").await?;

    // A test has one connection, and queries wait for it in line: the update comes right after the first query about runs.
    let reading = Arc::new(Notify::new());
    let first_query = reading.clone();
    db::manager().before_executing(move |query| {
        if query.sql.contains("\"agent_runs\"") {
            first_query.notify_one();
        }
        Ok(())
    });
    let end_run = async {
        reading.notified().await;
        update!(run {
            status: "completed".to_string()
        })
        .await
    };
    let (listed, ended) = tokio::join!(panel(&app, &admin), end_run);
    ended?;

    assert_eq!(AgentRun::find_or_fail(run_id).await?.status, "completed");
    assert_eq!(listed["counts"], json!({ "running": 1, "waiting": 0 }));
    assert_eq!(run_ids(&listed), [run_id]);
    assert_eq!(listed["runs"][0]["status"], "running");
    Ok(())
}

/// The fields of `AgentRun`, of its steps and of its proposals in the contract of #393.
const RUN_FIELDS: &str = "answer attachments can_stop case citations contact created_at draft_disclaimer \
     draft_lint_hints error_code fabricated_citations finished_at has_uncited_claims id plan plan_revision \
     plan_revisions plan_unreadable prompt prompt_version proposals session_id session_title stalled started_at \
     status subtasks token_budget tokens_used workflow_key workflow_label";
const STEP_FIELDS: &str = "activity agent_label agent_type error_message finished_at id objective output started_at \
     status steps_used tokens_used";
const PROPOSAL_FIELDS: &str = "agent_label agent_type created_at decided_at draft_lint_hints executed_record_id \
     executed_record_type executed_url id kind legal_case_id payload status title";

fn fields(item: &Value) -> String {
    let mut names: Vec<&str> = item.as_object().unwrap().keys().map(String::as_str).collect();
    names.sort_unstable();
    names.join(" ")
}

#[laravel::test(app = app_with_gemini)]
async fn a_run_carries_every_field_of_the_contract(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case = open_case(firm.id, "Ação de Cobrança").await?;
    let contact = seed_contact(firm.id, "Marina Prado").await?;
    let links = Links {
        case_id: Some(case.id),
        contact_id: Some(contact.id),
    };
    let run = seed_run(&seed_session(firm.id, admin.id, links).await?, "completed").await?;
    seed_proposal(&run, "Memória").await?;

    let listed = panel(&app, &admin).await;
    assert_eq!(fields(&listed), "agent_types ai_enabled ai_off counts runs");
    assert_eq!(fields(&listed["agent_types"][0]), "label value");
    let run = &listed["runs"][0];
    assert_eq!(fields(run), RUN_FIELDS);
    assert_eq!(fields(&run["subtasks"][0]), STEP_FIELDS);
    assert_eq!(fields(&run["proposals"][0]), PROPOSAL_FIELDS);
    let label = "Ação de Cobrança (0000001-23.2026.8.26.0100)";
    assert_eq!(
        run["case"],
        json!({ "id": case.id, "label": label, "is_sealed": false })
    );
    assert_eq!(run["contact"], json!({ "id": contact.id, "label": "Marina Prado" }));
    assert_eq!(run["session_title"], "Conversa de teste");
    assert_eq!((&run["stalled"], &run["can_stop"]), (&json!(false), &json!(false)));
    assert_eq!(run["proposals"][0]["executed_url"], Value::Null);
    Ok(())
}

/// A run with an answer, a finished step, a tool call and an approved proposal about `case_id`.
async fn seed_revealing_run(user: &User, session: &AgentSession, case_id: i64) -> laravel::Result<AgentRun> {
    let mut run = seed_run(session, "completed").await?;
    let citations = json!({
        "citations": [{ "kind": "processo", "id": case_id, "label": ANSWER }],
        "has_uncited_claims": true,
        "fabricated_citations": [ANSWER],
    });
    update!(run {
        answer_encrypted: Some(ANSWER.to_string()),
        plan_json_encrypted: Some(json!([{ "agent_type": "processo", "objective": ANSWER }]).to_string()),
        citations_json_encrypted: Some(citations.to_string()),
    })
    .await?;
    let mut subtask = seed_subtask(&run, "done").await?;
    update!(subtask {
        objective_encrypted: ANSWER.to_string(),
        output_encrypted: Some(ANSWER.to_string()),
    })
    .await?;
    read_case_summary(user, (run.firm_id, run.id, subtask.id), case_id, "tc-reveal").await?;
    let mut proposal = seed_proposal(&run, ANSWER).await?;
    update!(proposal {
        status: "approved".to_string(),
        executed_record_type: Some("FirmMemory".to_string()),
        executed_record_id: Some(1),
    })
    .await?;
    Ok(run)
}

/// The runs of the session page, which the panel must match.
async fn session_page_runs(app: &Application, user: &User, session_id: i64) -> Vec<Value> {
    let page = Box::pin(app.get(format!("{BASE}/{session_id}")).acting_as(user).into_future()).await;
    page.assert_ok();
    page.assert_inertia().page().props["runs"].as_array().unwrap().clone()
}

/// The run shows nothing about its case, in the panel, on its own and on the session page alike.
async fn assert_hidden_everywhere(app: &Application, user: &User, run: &AgentRun) {
    let listed = panel(app, user).await;
    let in_panel = listed["runs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == run.id)
        .unwrap();
    assert_eq!(
        &get_json(app, user, &format!("{BASE}/runs/{}", run.id)).await.json(),
        in_panel
    );
    let page_runs = session_page_runs(app, user, run.session_id).await;
    assert_eq!(page_runs.iter().find(|r| r["id"] == run.id).unwrap(), in_panel);

    assert!(!in_panel.to_string().contains(ANSWER), "{in_panel}");
    assert_secret_free(&in_panel.to_string(), "the panel");
    assert_eq!(in_panel["answer"], HIDDEN);
    assert_eq!(in_panel["plan"][0]["objective"], HIDDEN);
    assert_eq!(
        (&in_panel["citations"], &in_panel["fabricated_citations"]),
        (&json!([]), &json!([]))
    );
    assert_eq!(in_panel["contact"], Value::Null);
    let step = &in_panel["subtasks"][0];
    assert_eq!(
        (&step["objective"], &step["output"], &step["activity"]),
        (&json!(HIDDEN), &json!(HIDDEN), &json!([]))
    );
    let proposal = &in_panel["proposals"][0];
    assert_eq!(proposal["title"], HIDDEN);
    assert_eq!(proposal["payload"], json!({ "redacted": HIDDEN }));
    assert_eq!(proposal["executed_url"], Value::Null);
}

#[laravel::test(app = app_with_gemini)]
async fn a_sealed_case_is_hidden_exactly_as_on_the_session_page(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let sealed = create_sealed_case(firm.id).await?;
    let contact = seed_contact(firm.id, "Parte Do Processo Sigiloso").await?;
    let placeholder =
        json!({ "id": sealed.id, "label": format!("Processo restrito (#{})", sealed.id), "is_sealed": true });

    // Linked to the case.
    let links = Links {
        case_id: Some(sealed.id),
        contact_id: Some(contact.id),
    };
    let linked = seed_revealing_run(&admin, &seed_session(firm.id, admin.id, links).await?, sealed.id).await?;
    assert_hidden_everywhere(&app, &admin, &linked).await;
    assert_eq!(panel(&app, &admin).await["runs"][0]["case"], placeholder);

    // Not linked, but one of its tools read the case.
    let about_contact = Links {
        case_id: None,
        contact_id: Some(contact.id),
    };
    let session = seed_session(firm.id, admin.id, about_contact).await?;
    let touched = seed_revealing_run(&admin, &session, sealed.id).await?;
    assert_hidden_everywhere(&app, &admin, &touched).await;
    assert_eq!(panel(&app, &admin).await["runs"][0]["case"], Value::Null);
    let shown = panel(&app, &admin).await.to_string();
    assert!(
        !shown.contains("Parte Do Processo Sigiloso"),
        "the contact names the party: {shown}"
    );
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn a_case_out_of_reach_and_a_hidden_contact_look_restricted(app: Application) -> laravel::Result<()> {
    let (firm, _, _) = setup_firm_and_admin().await?;
    let case = open_case(firm.id, "TITULO_FORA_DE_ALCANCE").await?;
    let contact = seed_contact(firm.id, "Nome Fora De Alcance").await?;
    let user = agent_only_user(firm.id, "Só Assistente").await?;

    let links = Links {
        case_id: Some(case.id),
        contact_id: Some(contact.id),
    };
    let run = seed_revealing_run(&user, &seed_session(firm.id, user.id, links).await?, case.id).await?;
    assert_hidden_everywhere(&app, &user, &run).await;
    let shown = panel(&app, &user).await;
    let label = format!("Processo restrito (#{})", case.id);
    assert_eq!(
        shown["runs"][0]["case"],
        json!({ "id": case.id, "label": label, "is_sealed": true })
    );
    assert!(!shown.to_string().contains("TITULO_FORA_DE_ALCANCE"));

    // Without a case nothing is redacted, but the name still needs access to the contacts.
    let links = Links {
        case_id: None,
        contact_id: Some(contact.id),
    };
    seed_run(&seed_session(firm.id, user.id, links).await?, "completed").await?;
    let shown = panel(&app, &user).await;
    let label = format!("Contato restrito (#{})", contact.id);
    assert_eq!(shown["runs"][0]["contact"], json!({ "id": contact.id, "label": label }));
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn finished_tool_calls_show_while_the_run_is_unfinished(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case = open_case(firm.id, "Ação em andamento").await?;
    let links = Links {
        case_id: Some(case.id),
        contact_id: None,
    };
    let run = seed_run(&seed_session(firm.id, admin.id, links).await?, "running").await?;
    let first = seed_subtask(&run, "running").await?;
    let second = seed_subtask(&run, "running").await?;
    for (step, call_id) in [(&first, "tc-1"), (&first, "tc-2"), (&second, "tc-3")] {
        read_case_summary(&admin, (firm.id, run.id, step.id), case.id, call_id).await?;
    }

    let shown = panel(&app, &admin).await["runs"][0].clone();
    assert_eq!(
        (&shown["status"], &shown["finished_at"]),
        (&json!("running"), &Value::Null)
    );
    let activity = shown["subtasks"][0]["activity"].as_array().unwrap();
    assert_eq!(activity.len(), 2);
    assert!(activity[0]["id"].as_i64() < activity[1]["id"].as_i64(), "oldest first");
    for call in activity {
        assert_eq!(call.as_object().unwrap().len(), 5, "no args/results: {call}");
        assert_eq!(call["tool"], "get_case_summary");
        assert_eq!(call["title"], "Consultando os dados do processo");
        assert_eq!(call["outcome"], "ok");
        assert!(call["at"].as_str().unwrap().parse::<Timestamp>().is_ok());
    }
    assert_eq!(shown["subtasks"][1]["activity"].as_array().unwrap().len(), 1);
    Ok(())
}

/// Runs with a case, a contact, a step, a tool call and a proposal each.
async fn seed_full_runs(admin: &User, firm_id: i64, count: usize) -> laravel::Result<()> {
    for index in 0..count {
        let case = open_case(firm_id, &format!("Ação {index}")).await?;
        let mut contact = seed_contact(firm_id, &format!("Contato {index}")).await?;
        update!(contact {
            email: Some(format!("contato{index}@example.test"))
        })
        .await?;
        let links = Links {
            case_id: Some(case.id),
            contact_id: Some(contact.id),
        };
        let run = seed_run(&seed_session(firm_id, admin.id, links).await?, "running").await?;
        let step = seed_subtask(&run, "running").await?;
        read_case_summary(admin, (firm_id, run.id, step.id), case.id, &format!("tc-{index}")).await?;
        seed_executed(&run, "Task", 1).await?;
    }
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn the_panel_needs_no_more_queries_for_ten_runs_than_for_two(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let queries = Arc::new(AtomicUsize::new(0));
    let counter = queries.clone();
    db::listen(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    });

    let mut needed = Vec::new();
    for (more, total) in [(2, 2), (8, 10)] {
        seed_full_runs(&admin, firm.id, more).await?;
        panel(&app, &admin).await;
        queries.store(0, Ordering::SeqCst);
        assert_eq!(run_ids(&panel(&app, &admin).await).len(), total);
        needed.push(queries.load(Ordering::SeqCst));
    }
    assert!(needed[0] > 0);
    assert_eq!(needed[0], needed[1], "queries for two and for ten runs");
    Ok(())
}

#[laravel::test(app = app_with_ai_disabled)]
async fn the_panel_and_the_stop_work_with_the_assistant_turned_off(app: Application) -> laravel::Result<()> {
    let (firm, _, _) = setup_firm_and_admin().await?;
    let user = seeded_user("autonomo@gammarogoncalves.com.br").await?;
    grant_agent_use(firm.id, &user).await?;
    let session = seed_session(firm.id, user.id, Links::default()).await?;
    let run = seed_run(&session, "running").await?;

    let shown = panel(&app, &user).await;
    assert_eq!((&shown["ai_enabled"], run_ids(&shown)), (&json!(false), vec![run.id]));
    assert_eq!(shown["runs"][0]["can_stop"], true);
    let path = format!("{BASE}/{}/runs/{}/parar", session.id, run.id);
    send(&app, &user, ("POST", &path), json!({}), Asks::Json)
        .await
        .assert_ok()
        .assert_json_path("run.status", "cancelled");
    Ok(())
}
