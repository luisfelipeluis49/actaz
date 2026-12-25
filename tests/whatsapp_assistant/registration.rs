//! "Registrar número" (ADR 0057): the PIN goes to Meta once and stays nowhere. No test reaches Meta.

use app::models::{Firm, User};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::connection::{
    Answer, NUMBER, accepted, answering, check_again, connection_of, firm_and_admin, full_token, meta_app, numbers,
    platform, save, state, subscribed,
};

pub(super) const PIN: &str = "048213";
/// What the page accepts. `json()` alone would get the errors as JSON, and no session.
const HTML: &str = "text/html, application/xhtml+xml";

fn not_registered() -> [Answer; 4] {
    [
        full_token(),
        numbers("PENDING"),
        platform("NOT_APPLICABLE"),
        subscribed(),
    ]
}

/// What Meta sends for an error. Its words repeat the PIN, the worst case for a log.
fn refusal(status: u16, code: i64, details: &str) -> Answer {
    let error = json!({"code": code, "message": format!("secret detail {PIN}"), "error_data": {"details": details}});
    Some((status, json!({ "error": error })))
}

/// A firm whose saved number waits for its registration.
pub(super) async fn waiting_firm(app: &Application) -> laravel::Result<(Firm, User)> {
    let (firm, admin) = firm_and_admin().await?;
    answering(app, not_registered());
    save(app, &firm, &admin, "system-user-token").await;
    assert_eq!(state(&firm).await, waiting());
    Ok((firm, admin))
}

pub(super) fn waiting() -> (String, Option<String>) {
    ("error".to_string(), Some("number_not_registered".to_string()))
}

/// As the page sends it: Inertia posts JSON and gets a redirect with the errors in the session.
pub(super) async fn register(app: &Application, firm: &Firm, user: &User, pin: Value) -> TestResponse {
    let revision = connection_of(firm.id).await.map(|conn| conn.revision);
    app.post(format!("/adm/whatsapp/{}/register", firm.id))
        .acting_as(user)
        .header("x-inertia", "true")
        .json(json!({ "pin": pin, "expected_revision": revision }))
        .header("accept", HTML)
        .await
}

async fn audit_results(firm: &Firm) -> Vec<String> {
    laravel::db::query!(
        "SELECT metadata->>'result' FROM activity_log
         WHERE firm_id = {firm.id} AND action = 'whatsapp.number.registration' ORDER BY id"
    )
    .select_as::<(String,)>()
    .await
    .unwrap()
    .into_iter()
    .map(|(result,)| result)
    .collect()
}

/// Looks for the PIN in everything that the request left behind: the rows of the firm, the page and its props.
async fn assert_pin_is_nowhere(app: &Application, firm: &Firm, admin: &User) {
    let rows = laravel::db::query!(
        "SELECT (SELECT count(*) FROM activity_log a WHERE a::text LIKE '%048213%')
              + (SELECT count(*) FROM whatsapp_connections c WHERE c::text LIKE '%048213%')
              + (SELECT count(*) FROM jobs j WHERE j::text LIKE '%048213%')
              + (SELECT count(*) FROM failed_jobs f WHERE f::text LIKE '%048213%')"
    )
    .scalar::<i64>()
    .await
    .unwrap();
    assert_eq!(rows, Some(0));
    let conn = connection_of(firm.id).await.unwrap();
    assert!(!format!("{:?}", conn.last_error_code).contains(PIN));
    let page = app.get("/adm/whatsapp").acting_as(admin).await;
    page.assert_status(200);
    assert!(!page.text().contains(PIN));
}

/// The messages of a refusal. The form comes back as old input, but without the PIN.
pub(super) fn refused_with(response: &TestResponse) -> String {
    response.assert_invalid(&["pin"]);
    response.assert_session_missing("_old_input.pin");
    assert!(
        response.session("_old_input.expected_revision").is_some(),
        "the form is flashed"
    );
    let errors = response.session("errors").expect("errors in the session").to_string();
    assert!(!errors.contains("4821"), "{errors}");
    errors
}

#[laravel::test(app = meta_app)]
async fn a_registration_ends_connected_and_the_pin_stays_nowhere(app: Application) -> laravel::Result<()> {
    let (firm, admin) = waiting_firm(&app).await?;
    let mut answers = vec![subscribed()];
    answers.extend(accepted());
    let meta = answering(&app, answers);

    let response = register(&app, &firm, &admin, json!(PIN)).await;

    response.assert_redirect_to("/adm/whatsapp");
    assert!(!response.text().contains(PIN));
    response.assert_session_missing("_old_input");
    let calls = meta.calls();
    assert_eq!(
        calls.len(),
        4,
        "one registration, then the three questions of the check"
    );
    assert_eq!(
        calls[0],
        format!("POST https://graph.facebook.com/v25.0/{NUMBER}/register")
    );
    let bodies = meta.bodies.lock().unwrap().clone();
    assert_eq!(bodies[0], json!({"messaging_product": "whatsapp", "pin": PIN}));
    assert!(!bodies[1..].iter().any(|body| body.to_string().contains(PIN)));
    assert_eq!(state(&firm).await, ("connected".to_string(), None));
    assert_eq!(audit_results(&firm).await, ["accepted"]);
    assert_pin_is_nowhere(&app, &firm, &admin).await;

    // A second click finds the number registered: nothing is sent, and nothing changes.
    let meta = answering(&app, []);
    let again = register(&app, &firm, &admin, json!("999999")).await;
    again.assert_redirect_to("/adm/whatsapp");
    assert!(meta.calls().is_empty());
    assert_eq!(state(&firm).await, ("connected".to_string(), None));
    Ok(())
}

fn refusals() -> Vec<(Answer, &'static str, &'static str)> {
    vec![
        (refusal(400, 133_005, ""), "wrong_pin", "O PIN não confere"),
        (
            refusal(400, 131_031, ""),
            "wrong_pin_or_restricted",
            "um de dois motivos",
        ),
        (
            refusal(400, 133_008, "Too many guesses. Try again after 30 minutes."),
            "pin_blocked",
            "Espere 30 minutos",
        ),
        (
            refusal(400, 133_009, "Slow down."),
            "pin_blocked",
            "não informou por quanto tempo",
        ),
        (refusal(400, 133_016, ""), "too_many_requests", "Espere 72 horas"),
        (
            refusal(400, 133_006, ""),
            "number_not_verified",
            "Ferramentas da conta > Telefones",
        ),
        (refusal(400, 133_015, ""), "recently_deleted", "Espere 5 minutos"),
        (
            refusal(400, 133_000, ""),
            "deregistration_failed",
            "cancelamento anterior",
        ),
        (refusal(401, 190, ""), "token_invalid", "recusou o token"),
        (refusal(403, 200, ""), "no_access", "whatsapp_business_messaging"),
        (refusal(400, 100, ""), "wrong_id", "Phone number ID"),
        (refusal(400, 987_654, ""), "refused", "não reconhece"),
        (None, "network", "Não foi possível falar com a Meta"),
    ]
}

#[laravel::test(app = meta_app)]
async fn every_refusal_says_what_to_do_and_keeps_the_field(app: Application) -> laravel::Result<()> {
    let (firm, admin) = waiting_firm(&app).await?;
    for (answer, code, sentence) in refusals() {
        let meta = answering(&app, [answer]);

        let response = register(&app, &firm, &admin, json!(PIN)).await;

        let errors = refused_with(&response);
        assert!(errors.contains(sentence), "{code}: {errors}");
        assert!(!errors.contains("secret detail"), "{code}");
        assert_eq!(meta.calls().len(), 1, "{code}: no second request");
        assert_eq!(audit_results(&firm).await.pop().as_deref(), Some(code));
        assert_eq!(state(&firm).await, waiting(), "{code}");
    }
    assert_pin_is_nowhere(&app, &firm, &admin).await;
    Ok(())
}

/// Meta may have registered the number although its answer never came.
#[laravel::test(app = meta_app)]
async fn an_unconfirmed_registration_is_looked_up(app: Application) -> laravel::Result<()> {
    let (firm, admin) = waiting_firm(&app).await?;

    // No answer in time, a failure of Meta or an answer without its yes, and the check does not get through either: the
    // field stays, for the same PIN.
    let unclear = || {
        [
            Some((0, json!(null))),
            refusal(500, 133_004, ""),
            Some((200, json!({}))),
            Some((200, json!({"success": false}))),
        ]
    };
    for answer in unclear() {
        let meta = answering(&app, [answer, None, None]);
        let response = register(&app, &firm, &admin, json!(PIN)).await;
        assert!(refused_with(&response).contains("com o mesmo"));
        assert_eq!(meta.calls().len(), 3, "the registration, then the check");
        assert_eq!(state(&firm).await, waiting());
        assert_eq!(audit_results(&firm).await.pop().as_deref(), Some("unconfirmed"));
    }

    for answer in unclear() {
        let mut answers = vec![answer];
        answers.extend(accepted());
        answering(&app, answers);
        register(&app, &firm, &admin, json!(PIN))
            .await
            .assert_redirect_to("/adm/whatsapp");
        assert_eq!(state(&firm).await, ("connected".to_string(), None));
        laravel::db::query!(
            "UPDATE whatsapp_connections SET status = 'error', last_error_code = 'number_not_registered' WHERE firm_id = {firm.id}"
        )
        .update()
        .await?;
    }
    Ok(())
}

#[laravel::test(app = meta_app)]
async fn an_accepted_registration_that_meta_does_not_show_yet_is_no_failure(app: Application) -> laravel::Result<()> {
    let (firm, admin) = waiting_firm(&app).await?;
    let mut answers = vec![subscribed()];
    answers.extend(not_registered());
    answering(&app, answers);

    register(&app, &firm, &admin, json!(PIN))
        .await
        .assert_redirect_to("/adm/whatsapp");
    let pending = ("error".to_string(), Some("registration_pending".to_string()));
    assert_eq!(state(&firm).await, pending);

    let meta = answering(&app, []);
    register(&app, &firm, &admin, json!(PIN))
        .await
        .assert_redirect_to("/adm/whatsapp");
    assert!(meta.calls().is_empty(), "a retry sends nothing");

    answering(&app, accepted());
    check_again(&app, &firm, &admin).await;
    assert_eq!(state(&firm).await, ("connected".to_string(), None));
    Ok(())
}

#[laravel::test(app = meta_app)]
async fn nothing_is_sent_without_six_digits_or_for_another_state(app: Application) -> laravel::Result<()> {
    let (firm, admin) = waiting_firm(&app).await?;
    let meta = answering(&app, []);
    for wrong in [
        json!(null),
        json!(""),
        json!("04821"),
        json!("0482134"),
        json!("04821a"),
        json!(48213),
    ] {
        refused_with(&register(&app, &firm, &admin, wrong).await);
    }

    // Another tab has saved the connection since: the PIN could go to another number.
    let stale = app
        .post(format!("/adm/whatsapp/{}/register", firm.id))
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({ "pin": PIN, "expected_revision": 99 }))
        .header("accept", HTML)
        .await;
    assert!(refused_with(&stale).contains("não foi enviado"));
    laravel::db::query!("UPDATE whatsapp_connections SET last_error_code = 'wrong_id' WHERE firm_id = {firm.id}")
        .update()
        .await?;
    register(&app, &firm, &admin, json!(PIN)).await.assert_invalid(&["pin"]);
    assert!(meta.calls().is_empty());
    assert!(audit_results(&firm).await.is_empty());
    Ok(())
}

/// Two clicks that arrive together: the second one finds the lock and sends nothing.
#[laravel::test(app = meta_app)]
async fn a_registration_on_its_way_holds_the_next_one_back(app: Application) -> laravel::Result<()> {
    let (firm, admin) = waiting_firm(&app).await?;
    let meta = answering(&app, []);
    let name = format!("whatsapp.register_number:{}", firm.id);
    let lock = laravel::cache::lock(&name, std::time::Duration::from_secs(30))?;
    assert!(lock.acquire().await?);

    register(&app, &firm, &admin, json!(PIN)).await.assert_invalid(&["pin"]);

    assert!(meta.calls().is_empty());
    lock.release().await?;
    Ok(())
}

#[laravel::test(app = meta_app)]
async fn only_who_may_change_the_connection_can_register(app: Application) -> laravel::Result<()> {
    let (firm, _) = waiting_firm(&app).await?;
    let (_, other_admin) = firm_and_admin().await?;
    let colleague = super::seed_user_with_permission(firm.id, "Collaborator", Some("whatsapp.gerir")).await?;
    let meta = answering(&app, []);

    register(&app, &firm, &other_admin, json!(PIN)).await.assert_status(404);
    register(&app, &firm, &colleague, json!(PIN)).await.assert_status(403);

    assert!(meta.calls().is_empty());
    assert_eq!(state(&firm).await, waiting());
    Ok(())
}
