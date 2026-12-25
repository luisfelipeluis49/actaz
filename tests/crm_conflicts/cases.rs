//! The check of a registered case (#519): the case is saved, and the warning stands until somebody clears it.

use app::models::{LegalCase, User};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

use super::{JUSTIFICATION, client, opportunity, seeded};
use crate::common::crm::user;

pub(super) const CLIENT: &str = "Padaria Flor de Lis";

pub(super) fn form(opposing_party: &str) -> Value {
    json!({"case_type": "extrajudicial", "title": "Cobrança", "subject": "Dívida", "status": "active",
        "opposing_party": opposing_party})
}

pub(super) async fn register(app: &Application, actor: &User, form: Value) -> laravel::Result<LegalCase> {
    app.post("/erp/juridico/processos")
        .acting_as(actor)
        .json(form)
        .await
        .assert_redirect();
    LegalCase::query().order_by(LegalCase::id.desc()).first_or_fail().await
}

pub(super) async fn status(case: &LegalCase) -> laravel::Result<Option<String>> {
    Ok(LegalCase::find_or_fail(case.id).await?.conflict_status)
}

pub(super) fn address(case: &LegalCase, action: &str) -> String {
    format!("/erp/juridico/cases/{}/{action}", case.id)
}

pub(super) async fn check(app: &Application, actor: &User, case: &LegalCase) -> TestResponse {
    app.post(address(case, "verificacoes-de-conflito"))
        .acting_as(actor)
        .json(json!({}))
        .await
}

pub(super) async fn clear(
    app: &Application,
    actor: &User,
    case: &LegalCase,
    snapshot: &Value,
    reason: &str,
) -> TestResponse {
    app.post(address(case, "liberacoes-de-conflito"))
        .acting_as(actor)
        .json(json!({"snapshot": snapshot, "justification": reason}))
        .await
}

#[laravel::test]
async fn a_case_against_an_own_client_is_saved_and_warns_until_somebody_gives_a_reason(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded().await?;
    let known = client(firm.id, CLIENT).await?;
    let case = register(&app, &admin, form("PADARIA FLOR DE LIS LTDA.")).await?;
    assert_eq!(status(&case).await?.as_deref(), Some("possible"));
    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("conflict_status", "possible");

    let checked = check(&app, &admin, &case).await;
    checked
        .assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_json_path("report.hits.0.source", "client")
        .assert_json_path("report.hits.0.side", "opposing_party")
        .assert_json_path("report.hits.0.contact_id", known.id);
    let snapshot = checked.json()["report"]["snapshot"].clone();
    clear(&app, &admin, &case, &snapshot, "Curto").await.assert_status(422);
    clear(&app, &admin, &case, &json!("outra"), JUSTIFICATION)
        .await
        .assert_status(409);
    assert_eq!(status(&case).await?.as_deref(), Some("possible"));
    clear(&app, &admin, &case, &snapshot, JUSTIFICATION)
        .await
        .assert_ok()
        .assert_json_path("status", "released");
    assert_eq!(status(&case).await?.as_deref(), Some("released"));
    // The clearance covers this match: checking again does not ask for a second reason.
    check(&app, &admin, &case)
        .await
        .assert_ok()
        .assert_json_path("status", "released");
    // The lawyer is not on the list of this confidential case: for them it does not exist.
    check(&app, &lawyer, &case).await.assert_not_found();
    Ok(())
}

/// The activity log says that a check ran and how many matches it had: no name and no reason.
#[laravel::test]
async fn the_log_of_a_check_names_nobody(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    client(firm.id, CLIENT).await?;
    let case = register(&app, &admin, form(CLIENT)).await?;
    let snapshot = check(&app, &admin, &case).await.json()["report"]["snapshot"].clone();
    clear(&app, &admin, &case, &snapshot, JUSTIFICATION).await.assert_ok();
    let entries = db::query!(
        "SELECT action, metadata::text FROM activity_log
         WHERE firm_id = {firm.id} AND subject_id = {case.id} AND action LIKE 'legal_case.conflict%' ORDER BY id"
    )
    .select_as::<(String, String)>()
    .await?;
    let actions: Vec<_> = entries.iter().map(|(action, _)| action.as_str()).collect();
    assert_eq!(actions[0], "legal_case.conflict_checked");
    assert_eq!(actions.last(), Some(&"legal_case.conflict_cleared"));
    let first: Value = serde_json::from_str(&entries[0].1)?;
    assert_eq!(first, json!({"hits": 1, "unresolved": 1}));
    let everything = format!("{entries:?}");
    assert!(!everything.contains("Padaria") && !everything.contains(JUSTIFICATION));
    let stored = db::query!("SELECT justification FROM conflict_clearances WHERE legal_case_id = {case.id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_ne!(stored, JUSTIFICATION);
    Ok(())
}

#[laravel::test]
async fn a_new_opposing_party_is_checked_and_another_edit_keeps_the_status(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    client(firm.id, CLIENT).await?;
    let case = register(&app, &admin, form("Zuleica Wanderley Xisto")).await?;
    assert_eq!(status(&case).await?.as_deref(), Some("clear"));
    let save = async |form: Value| {
        app.put(format!("/erp/juridico/cases/{}", case.id))
            .acting_as(&admin)
            .json(form)
            .await
            .assert_redirect();
    };
    save(form(CLIENT)).await;
    assert_eq!(status(&case).await?.as_deref(), Some("possible"));

    db::query!("UPDATE legal_cases SET conflict_status = 'released' WHERE id = {case.id}")
        .update()
        .await?;
    let mut renamed = form(CLIENT);
    renamed["title"] = json!("Cobrança de aluguéis");
    save(renamed).await;
    assert_eq!(status(&case).await?.as_deref(), Some("released"));

    let mut without = form("");
    without["contact_id"] = Value::Null;
    save(without).await;
    assert_eq!(status(&case).await?, None, "nothing to compare is not \"no conflict\"");
    check(&app, &admin, &case)
        .await
        .assert_ok()
        .assert_json_path("report", Value::Null);
    Ok(())
}

/// The other direction: the client of the new case is the opposing party of a sealed one.
#[laravel::test]
async fn the_client_of_a_new_case_is_compared_with_the_other_side_of_sealed_cases(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let mut sealed = form(CLIENT);
    sealed["confidentiality_level"] = json!("sigiloso");
    let sealed = register(&app, &admin, sealed).await?;
    assert!(sealed.is_sealed);
    let person = client(firm.id, CLIENT).await?;
    let mut own = form("Zuleica Wanderley Xisto");
    own["contact_id"] = json!(person.id);
    let case = register(&app, &admin, own).await?;
    check(&app, &admin, &case)
        .await
        .assert_json_path("report.hits.0.side", "contact")
        .assert_json_path("report.hits.0.source", "case_opponent")
        .assert_json_path("report.hits.0.case_id", sealed.id);
    // Whoever was told about the sealed case is on its access record.
    app.assert_database_has(
        "sealed_case_views",
        json!({"legal_case_id": sealed.id, "user_id": admin.id, "surface": "crm_conflicts"}),
    )
    .await;
    Ok(())
}

/// Who may edit cases but not check opportunities learns only that something exists in the triage.
#[laravel::test]
async fn what_the_person_may_not_read_in_the_crm_stays_hidden(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let supervised = user("supervisionado").await?;
    let (contact, id) = opportunity(firm.id, "Noêmia Valverde Rocha").await?;
    app.post(super::path(id, "partes-contrarias"))
        .acting_as(&admin)
        .json(json!({"party_name": CLIENT}))
        .await
        .assert_ok();
    let person = client(firm.id, CLIENT).await?;
    let mut own = form("Zuleica Wanderley Xisto");
    own["contact_id"] = json!(person.id);
    let case = register(&app, &supervised, own).await?;
    let told = check(&app, &supervised, &case).await;
    told.assert_ok()
        .assert_json_path("report.hits.0.source", "restricted_crm")
        .assert_json_path("report.hits.0.contact_name", Value::Null)
        .assert_json_path("report.can_clear", false);
    assert!(!told.text().contains(&contact.name));
    check(&app, &admin, &case)
        .await
        .assert_json_path("report.hits.0.contact_name", contact.name)
        .assert_json_path("report.hits.0.contact_id", contact.id);
    Ok(())
}

/// A clearance needs an administrator or the lawyer who answers for the case.
#[laravel::test]
async fn only_the_responsible_lawyer_or_an_administrator_clears(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded().await?;
    client(firm.id, CLIENT).await?;
    let mut open = form(CLIENT);
    open["confidentiality_level"] = json!("normal");
    open["responsible_user_id"] = json!(admin.id);
    let case = register(&app, &admin, open).await?;
    let checked = check(&app, &lawyer, &case).await;
    checked.assert_ok().assert_json_path("report.can_clear", false);
    let snapshot = checked.json()["report"]["snapshot"].clone();
    clear(&app, &lawyer, &case, &snapshot, JUSTIFICATION)
        .await
        .assert_forbidden();
    db::query!("UPDATE legal_cases SET responsible_user_id = {lawyer.id} WHERE id = {case.id}")
        .update()
        .await?;
    let snapshot = check(&app, &lawyer, &case).await.json()["report"]["snapshot"].clone();
    clear(&app, &lawyer, &case, &snapshot, JUSTIFICATION).await.assert_ok();
    Ok(())
}

fn small_limit() -> Application {
    app::testing::configure()
        .with_env("CRM_CONFLICT_MAX_ROWS", "1")
        .create()
}

/// A check that hits a limit found nothing out. The case is saved all the same, and says that it was not checked.
#[laravel::test(app = small_limit)]
async fn an_incomplete_check_saves_the_case_and_says_so(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    for name in [CLIENT, "Zuleica Wanderley Xisto"] {
        client(firm.id, name).await?;
    }
    let case = register(&app, &admin, form(CLIENT)).await?;
    assert_eq!(status(&case).await?.as_deref(), Some("incomplete"));
    check(&app, &admin, &case)
        .await
        .assert_ok()
        .assert_json_path("status", "incomplete")
        .assert_json_path("report.message", "Verificação de conflitos não concluída.");
    clear(&app, &admin, &case, &json!("x"), JUSTIFICATION)
        .await
        .assert_status(409);
    assert_eq!(status(&case).await?.as_deref(), Some("incomplete"));
    Ok(())
}
