//! The panel's JSON answers next to the redirects of the pages, one handler per action (#393, ADR 0083).

use super::seed::{
    Asks, BASE, Links, ask, get_json, install_planner, seed_proposal, seed_run, seed_session, seed_subtask, send,
};
use super::{app_with_gemini, disable_auto_run, enable_erp_ai, grant_agent_use, seeded_user, setup_firm_and_admin};
use app::models::{AgentProposal, AgentRun, AgentSession, Firm, FirmUser, User};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// The firm with AI on and plans waiting for approval, and its administrator.
async fn firm_with_plan_approval() -> laravel::Result<(Firm, User)> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    disable_auto_run(&mut firm).await?;
    Ok((firm, admin))
}

/// `{ run }` with the given status, never cached.
fn assert_run_answer(response: &TestResponse, http_status: u16, run_status: &str) -> Value {
    response
        .assert_status(http_status)
        .assert_header("cache-control", "private, no-store")
        .assert_json_path("run.status", run_status);
    response.json()["run"].clone()
}

/// A refusal with the given status. No cache may keep it either.
fn assert_refused(response: &TestResponse, http_status: u16, request: &str) {
    assert_eq!(response.status(), http_status, "{request}");
    response.assert_header("cache-control", "private, no-store");
}

async fn latest_run() -> laravel::Result<AgentRun> {
    AgentRun::query().order_by(AgentRun::id.desc()).first_or_fail().await
}

#[laravel::test(app = app_with_gemini)]
async fn new_requests_answer_the_run_or_redirect_to_the_conversation(app: Application) -> laravel::Result<()> {
    let (_firm, admin) = firm_with_plan_approval().await?;
    install_planner(&app, 4);

    let created = ask(&app, &admin, BASE, "Resuma o dia", Asks::Json).await;
    let run = assert_run_answer(&created, 201, "aguardando_aprovacao");
    let session_id = run["session_id"].as_i64().unwrap();
    assert_eq!(run["session_title"], "Resuma o dia");
    assert_eq!(run["plan"][0]["objective"], "Consultar o processo");
    assert_eq!(run["can_stop"], false);

    let follow_up = format!("{BASE}/{session_id}/runs");
    let continued = ask(&app, &admin, &follow_up, "E amanhã?", Asks::Json).await;
    let second = assert_run_answer(&continued, 201, "aguardando_aprovacao");
    assert_eq!(second["session_id"], session_id);
    assert_ne!(second["id"], run["id"]);

    let page = ask(&app, &admin, &follow_up, "E depois?", Asks::Page).await;
    page.assert_redirect_to(format!("{BASE}/{session_id}"));
    let page = ask(&app, &admin, BASE, "Outra conversa", Asks::Page).await;
    page.assert_redirect_to(format!("{BASE}/{}", latest_run().await?.session_id));
    Ok(())
}

/// Sends the action twice, on two equal runs: as the panel, which must get `{ run }`, and as a page, which must be sent
/// to its conversation.
async fn assert_run_action(
    app: &Application,
    user: &User,
    (method, action): (&str, &str),
    body: Value,
    expected: &str,
) {
    let session = seed_session(user_firm(user).await, user.id, Links::default())
        .await
        .unwrap();
    for asks in [Asks::Json, Asks::Page] {
        let before = if action == "parar" {
            "running"
        } else {
            "aguardando_aprovacao"
        };
        let run = seed_run(&session, before).await.unwrap();
        let path = format!("{BASE}/{}/runs/{}/{action}", session.id, run.id);
        let response = send(app, user, (method, &path), body.clone(), asks).await;
        match asks {
            Asks::Json => assert_eq!(assert_run_answer(&response, 200, expected)["id"], run.id, "{action}"),
            Asks::Page => {
                response.assert_redirect_to(format!("{BASE}/{}", session.id));
            }
        }
        assert_eq!(
            AgentRun::find_or_fail(run.id).await.unwrap().status,
            expected,
            "{action}"
        );
    }
}

async fn user_firm(user: &User) -> i64 {
    let membership = FirmUser::query()
        .filter(FirmUser::user_id.eq(user.id))
        .first_or_fail()
        .await;
    membership.expect("membership").firm_id
}

#[laravel::test(app = app_with_gemini)]
async fn plan_actions_and_stop_answer_the_run_or_redirect(app: Application) -> laravel::Result<()> {
    let (_firm, admin) = firm_with_plan_approval().await?;
    install_planner(&app, 0);
    let plan = json!({
        "plan_revision": 0,
        "subtasks": [{ "agent_type": "prazos", "objective": "Listar os prazos" }]
    });
    let revision = json!({ "plan_revision": 0 });

    assert_run_action(&app, &admin, ("PUT", "plan"), plan, "aguardando_aprovacao").await;
    assert_run_action(&app, &admin, ("POST", "plan/aprovar"), revision.clone(), "completed").await;
    assert_run_action(&app, &admin, ("POST", "plan/cancelar"), revision, "cancelled").await;
    assert_run_action(&app, &admin, ("POST", "parar"), json!({}), "cancelled").await;
    Ok(())
}

/// Decides a new proposal of the run, as the panel and as a page.
async fn assert_decision(app: &Application, user: &User, run: &AgentRun, (action, decided): (&str, &str)) {
    for asks in [Asks::Json, Asks::Page] {
        let proposal = seed_proposal(run, &format!("Memória {action}")).await.unwrap();
        let path = format!("{BASE}/{}/propostas/{}/{action}", run.session_id, proposal.id);
        let response = send(app, user, ("POST", &path), json!({}), asks).await;
        if matches!(asks, Asks::Page) {
            response.assert_redirect_to(format!("{BASE}/{}", run.session_id));
            continue;
        }
        let answer = assert_run_answer(&response, 200, "completed");
        let listed = answer["proposals"].as_array().unwrap().last().unwrap();
        assert_eq!(
            (&listed["id"], &listed["status"]),
            (&json!(proposal.id), &json!(decided))
        );
    }
}

#[laravel::test(app = app_with_gemini)]
async fn proposal_decisions_answer_the_run_or_redirect(app: Application) -> laravel::Result<()> {
    let (firm, admin) = firm_with_plan_approval().await?;
    let session = seed_session(firm.id, admin.id, Links::default()).await?;
    let run = seed_run(&session, "completed").await?;
    assert_decision(&app, &admin, &run, ("aprovar", "approved")).await;
    assert_decision(&app, &admin, &run, ("rejeitar", "rejected")).await;

    let decided = AgentProposal::query()
        .order_by(AgentProposal::id.desc())
        .first_or_fail()
        .await?;
    let path = format!("{BASE}/{}/propostas/{}/rejeitar", session.id, decided.id);
    let again = send(&app, &admin, ("POST", &path), json!({}), Asks::Json).await;
    assert_refused(&again, 409, "a second decision");
    Ok(())
}

fn assert_field_error(response: &TestResponse, field: &str, message: &str) {
    assert_refused(response, 422, field);
    let body = response.json();
    assert_eq!(body["errors"][field][0], message, "{body}");
}

#[laravel::test(app = app_with_gemini)]
async fn a_refused_request_is_a_422_for_the_panel_and_a_redirect_back_for_pages(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin) = firm_with_plan_approval().await?;
    let provider = install_planner(&app, 1);

    let short = json!({ "prompt": "Oi" });
    let refused = send(&app, &admin, ("POST", BASE), short.clone(), Asks::Json).await;
    assert_field_error(&refused, "prompt", "Escreva pelo menos 3 caracteres.");
    let page = send(&app, &admin, ("POST", BASE), short, Asks::Page).await;
    page.assert_redirect_back_with_errors(&["prompt"]);

    for (field, message) in [
        ("contact_id", "Contato inválido."),
        ("legal_case_id", "Processo inválido."),
    ] {
        let body = json!({ "prompt": "Resuma o contato", field: "abc" });
        assert_field_error(
            &send(&app, &admin, ("POST", BASE), body, Asks::Json).await,
            field,
            message,
        );
    }

    let session = seed_session(firm.id, admin.id, Links::default()).await?;
    let waiting = seed_run(&session, "aguardando_aprovacao").await?;
    let path = format!("{BASE}/{}/runs/{}/plan/aprovar", session.id, waiting.id);
    let stale = send(&app, &admin, ("POST", &path), json!({ "plan_revision": 7 }), Asks::Json).await;
    let message = "Este plano já foi alterado ou aprovado em outra aba. Recarregue a página.";
    assert_field_error(&stale, "plan", message);

    let path = format!("{BASE}/{}/runs/{}/parar", session.id, waiting.id);
    let nothing_to_stop = send(&app, &admin, ("POST", &path), json!({}), Asks::Json).await;
    let message = "Esta execução não está em andamento e não pode ser interrompida.";
    assert_field_error(&nothing_to_stop, "run", message);
    assert!(provider.requests().is_empty());
    Ok(())
}

/// Every route that names a run, a conversation or a proposal.
async fn routes_of(session: &AgentSession, run: &AgentRun) -> laravel::Result<Vec<(&'static str, String, Value)>> {
    let proposal = seed_proposal(run, "Memória alheia").await?;
    let runs = format!("{BASE}/{}/runs", session.id);
    let one = format!("{runs}/{}", run.id);
    let proposals = format!("{BASE}/{}/propostas/{}", session.id, proposal.id);
    let revision = json!({ "plan_revision": 0 });
    let plan = json!({ "plan_revision": 0, "subtasks": [{ "agent_type": "prazos", "objective": "Listar" }] });
    Ok(vec![
        ("POST", runs, json!({ "prompt": "Continuar" })),
        ("PUT", format!("{one}/plan"), plan),
        ("POST", format!("{one}/plan/aprovar"), revision.clone()),
        ("POST", format!("{one}/plan/cancelar"), revision),
        ("POST", format!("{one}/parar"), json!({})),
        ("POST", format!("{proposals}/aprovar"), json!({})),
        ("POST", format!("{proposals}/rejeitar"), json!({})),
    ])
}

/// Somebody of another firm with the same profile as `member`.
async fn counterpart_in_another_firm(member: &User) -> laravel::Result<User> {
    let profile_id = FirmUser::query()
        .filter(FirmUser::user_id.eq(member.id))
        .first_or_fail()
        .await?
        .profile_id;
    let firm = create!(Firm::factory() {}).await?;
    let user = create!(User::factory() {}).await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id: profile_id,
        active: true
    })
    .await?;
    Ok(user)
}

#[laravel::test(app = app_with_gemini)]
async fn runs_of_another_user_or_firm_do_not_exist(app: Application) -> laravel::Result<()> {
    let (firm, admin) = firm_with_plan_approval().await?;
    install_planner(&app, 0);
    let session = seed_session(firm.id, admin.id, Links::default()).await?;
    let run = seed_run(&session, "running").await?;
    let colleague = seeded_user("autonomo@gammarogoncalves.com.br").await?;
    grant_agent_use(firm.id, &colleague).await?;
    let outsider = counterpart_in_another_firm(&colleague).await?;

    for stranger in [&colleague, &outsider] {
        let hidden = get_json(&app, stranger, &format!("{BASE}/runs/{}", run.id)).await;
        assert_refused(&hidden, 404, "one run");
        for (method, path, body) in routes_of(&session, &run).await? {
            let refused = send(&app, stranger, (method, &path), body, Asks::Json).await;
            assert_refused(&refused, 404, &format!("{method} {path}"));
        }
        assert_eq!(super::seed::panel(&app, stranger).await["runs"], json!([]));
    }
    assert_eq!(AgentRun::find_or_fail(run.id).await?.status, "running");

    // A run of the user's own other conversation is not reachable through this one either.
    let other = seed_session(firm.id, admin.id, Links::default()).await?;
    let path = format!("{BASE}/{}/runs/{}/parar", other.id, run.id);
    send(&app, &admin, ("POST", &path), json!({}), Asks::Json)
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn the_assistant_permission_is_required_everywhere(app: Application) -> laravel::Result<()> {
    let (firm, _admin) = firm_with_plan_approval().await?;
    install_planner(&app, 0);
    // Only administrators hold `agentes.usar` by default.
    let member = seeded_user("autonomo@gammarogoncalves.com.br").await?;
    let session = seed_session(firm.id, member.id, Links::default()).await?;
    let run = seed_run(&session, "running").await?;
    seed_subtask(&run, "running").await?;

    for path in [format!("{BASE}/painel"), format!("{BASE}/runs/{}", run.id)] {
        assert_refused(&get_json(&app, &member, &path).await, 403, &path);
    }
    let mut writes = routes_of(&session, &run).await?;
    writes.push(("POST", BASE.to_string(), json!({ "prompt": "Resuma" })));
    for (method, path, body) in writes {
        let refused = send(&app, &member, (method, &path), body, Asks::Json).await;
        assert_refused(&refused, 403, &format!("{method} {path}"));
    }
    assert_eq!(AgentRun::find_or_fail(run.id).await?.status, "running");

    let panel = app.get(format!("{BASE}/painel")).header("accept", "application/json");
    assert_refused(&panel.await, 401, "without a login");
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn a_page_visit_of_the_json_routes_lands_on_the_matching_page(app: Application) -> laravel::Result<()> {
    let (firm, admin) = firm_with_plan_approval().await?;
    let session = seed_session(firm.id, admin.id, Links::default()).await?;
    let run = seed_run(&session, "completed").await?;

    app.get(format!("{BASE}/painel"))
        .acting_as(&admin)
        .await
        .assert_redirect_to(BASE);
    app.get(format!("{BASE}/runs/{}", run.id))
        .acting_as(&admin)
        .await
        .assert_redirect_to(format!("{BASE}/{}", session.id));
    let one = get_json(&app, &admin, &format!("{BASE}/runs/{}", run.id)).await;
    one.assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_json_path("id", run.id);
    Ok(())
}
