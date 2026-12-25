//! Who may see a confidential case, and who may change that (#519, ADR 0064).

use app::models::{
    ActivityLog, BreakGlassRequest, CaseMember, Firm, LEVEL_CONFIDENCIAL, LEVEL_NORMAL, LegalCase, User,
};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::setup_fixture;

pub(super) async fn case_of(firm: &Firm, responsible: &User, level: &str) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Reservado",
        responsible_user_id: responsible.id,
        confidentiality_level: level.to_string(),
    })
    .await
}

fn members_path(case: &LegalCase) -> String {
    format!("/erp/juridico/cases/{}/membros", case.id)
}

pub(super) fn case_path(case: &LegalCase) -> String {
    format!("/erp/juridico/cases/{}", case.id)
}

pub(super) async fn grant_emergency_access(
    app: &Application,
    requester: &User,
    admin: &User,
    case: &LegalCase,
) -> laravel::Result<()> {
    app.post(format!("/erp/juridico/cases/{}/acesso-emergencial", case.id))
        .acting_as(requester)
        .form([("justification", "Audiência de um colega doente hoje.")])
        .await
        .assert_redirect();
    let request = BreakGlassRequest::query()
        .filter(BreakGlassRequest::legal_case_id.eq(case.id))
        .first_or_fail()
        .await?;
    app.post(format!("/adm/acesso-emergencial/{}/aprovar", request.id))
        .acting_as(admin)
        .json(json!({ "expected_revision": request.revision }))
        .await
        .assert_redirect();
    Ok(())
}

pub(super) async fn add_member(app: &Application, actor: &User, case: &LegalCase, user_id: i64) -> TestResponse {
    app.post(members_path(case))
        .acting_as(actor)
        .form([("user_id", user_id)])
        .await
}

pub(super) async fn remove_member(app: &Application, actor: &User, case: &LegalCase, user_id: i64) -> TestResponse {
    app.delete(format!("{}/{user_id}", members_path(case)))
        .acting_as(actor)
        .await
}

pub(super) async fn change_level(
    app: &Application,
    actor: &User,
    case: &LegalCase,
    level: &str,
    reason: &str,
) -> TestResponse {
    app.patch(format!("{}/confidencialidade", case_path(case)))
        .acting_as(actor)
        .form([("confidentiality_level", level), ("reason", reason)])
        .await
}

#[laravel::test]
async fn the_responsible_lawyer_shares_the_case_and_takes_it_back(app: Application) -> laravel::Result<()> {
    let (firm, _, _, lawyer, assistant, admin_b) = setup_fixture().await?;
    let case = case_of(&firm, &lawyer, LEVEL_CONFIDENCIAL).await?;
    app.get(case_path(&case)).acting_as(&assistant).await.assert_not_found();

    add_member(&app, &lawyer, &case, assistant.id).await.assert_redirect();
    app.get(case_path(&case))
        .acting_as(&assistant)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("access.level", "confidencial")
        .equals("access.can_manage", true)
        .satisfies("access.people", |people: Vec<Value>| {
            let reason = |id: i64| people.iter().find(|p| p["user_id"] == id).map(|p| p["reason"].clone());
            reason(lawyer.id) == Some(json!("responsible")) && reason(assistant.id) == Some(json!("member"))
        });
    app.assert_database_has(
        "activity_log",
        json!({ "action": "legal_case.member_added", "subject_id": case.id, "user_id": lawyer.id }),
    )
    .await;

    // Somebody of another firm is no choice, and a responsible lawyer stays.
    add_member(&app, &lawyer, &case, admin_b.id)
        .await
        .assert_invalid(&["user_id"]);
    remove_member(&app, &lawyer, &case, assistant.id)
        .await
        .assert_redirect();
    app.get(case_path(&case)).acting_as(&assistant).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn whoever_leaves_the_team_goes_to_the_list_and_the_responsible_stays(app: Application) -> laravel::Result<()> {
    let (firm, _, _, lawyer, assistant, _) = setup_fixture().await?;
    let case = case_of(&firm, &lawyer, LEVEL_CONFIDENCIAL).await?;
    CaseMember::add(firm.id, case.id, lawyer.id, None).await?;
    CaseMember::add(firm.id, case.id, assistant.id, None).await?;

    remove_member(&app, &assistant, &case, lawyer.id)
        .await
        .assert_invalid(&["user_id"]);
    remove_member(&app, &assistant, &case, assistant.id)
        .await
        .assert_redirect_to("/erp/juridico/processos");
    assert!(CaseMember::is_member(case.id, lawyer.id).await?);
    assert!(!CaseMember::is_member(case.id, assistant.id).await?);
    Ok(())
}

/// The responsible lawyer sees the case for good, so this would make the emergency access permanent.
async fn assert_cannot_become_responsible(app: &Application, person: &User, case: &LegalCase) {
    app.put(case_path(case))
        .acting_as(person)
        .form([
            ("case_type", "extrajudicial".to_string()),
            ("title", "Caso Reservado".to_string()),
            ("subject", "Consultoria".to_string()),
            ("status", "active".to_string()),
            ("responsible_user_id", person.id.to_string()),
        ])
        .await
        .assert_invalid(&["responsible_user_id"]);
}

#[laravel::test]
async fn emergency_access_opens_the_case_but_does_not_share_it(app: Application) -> laravel::Result<()> {
    let (firm, _, admin, lawyer, substitute, _) = setup_fixture().await?;
    let case = case_of(&firm, &lawyer, LEVEL_CONFIDENCIAL).await?;
    grant_emergency_access(&app, &substitute, &admin, &case).await?;

    app.get(case_path(&case))
        .acting_as(&substitute)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("access.can_manage", false)
        .has_count("access.candidates", 0);
    add_member(&app, &substitute, &case, substitute.id)
        .await
        .assert_forbidden();
    change_level(&app, &substitute, &case, LEVEL_NORMAL, "Quero que todos vejam.")
        .await
        .assert_forbidden();
    assert_cannot_become_responsible(&app, &substitute, &case).await;

    let kept = LegalCase::find_or_fail(case.id).await?;
    assert_eq!(kept.responsible_user_id, Some(lawyer.id));
    assert_eq!(kept.confidentiality_level, LEVEL_CONFIDENCIAL);
    Ok(())
}

#[laravel::test]
async fn lowering_the_level_needs_a_reason_and_is_logged(app: Application) -> laravel::Result<()> {
    let (firm, _, _, lawyer, assistant, _) = setup_fixture().await?;
    let case = case_of(&firm, &lawyer, LEVEL_CONFIDENCIAL).await?;

    change_level(&app, &lawyer, &case, LEVEL_NORMAL, "")
        .await
        .assert_invalid(&["reason"]);
    change_level(&app, &lawyer, &case, LEVEL_NORMAL, "Toda a equipe trabalha nele.")
        .await
        .assert_redirect_to(case_path(&case));

    app.get(case_path(&case))
        .acting_as(&assistant)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("access.level", "normal")
        .has_count("access.people", 0);
    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("legal_case.confidentiality_changed") & ActivityLog::subject_id.eq(case.id))
        .first_or_fail()
        .await?;
    assert_eq!(
        log.metadata,
        json!({ "from": "confidencial", "to": "normal", "reason": "Toda a equipe trabalha nele." })
    );

    // The whole firm sees a normal case: it has no team.
    add_member(&app, &lawyer, &case, assistant.id).await.assert_not_found();
    Ok(())
}

pub(super) fn new_case(level: &str, team: &[i64]) -> Vec<(&'static str, String)> {
    let mut form = vec![
        ("case_type", "extrajudicial".to_string()),
        ("title", "Consulta nova".to_string()),
        ("subject", "Consultoria".to_string()),
        ("status", "active".to_string()),
        ("confidentiality_level", level.to_string()),
    ];
    form.extend(team.iter().map(|id| ("member_ids[]", id.to_string())));
    form
}

#[laravel::test]
async fn a_new_case_starts_with_the_chosen_level_and_team(app: Application) -> laravel::Result<()> {
    let (_, _, admin, lawyer, assistant, admin_b) = setup_fixture().await?;
    let created = async || LegalCase::query().order_by(LegalCase::id.desc()).first_or_fail().await;

    app.get("/erp/juridico/processos/novo")
        .acting_as(&lawyer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("default_level", LEVEL_CONFIDENCIAL)
        .has_count("team_candidates", 2);
    app.post("/erp/juridico/processos")
        .acting_as(&lawyer)
        .form(new_case(LEVEL_CONFIDENCIAL, &[assistant.id, admin.id]))
        .await
        .assert_redirect();
    let shared = created().await?;
    for person in [&admin, &lawyer, &assistant] {
        assert!(CaseMember::is_member(shared.id, person.id).await?);
    }

    app.post("/erp/juridico/processos")
        .acting_as(&lawyer)
        .form(new_case(LEVEL_CONFIDENCIAL, &[admin_b.id]))
        .await
        .assert_invalid(&["member_ids"]);
    app.post("/erp/juridico/processos")
        .acting_as(&lawyer)
        .form(new_case(LEVEL_NORMAL, &[assistant.id]))
        .await
        .assert_redirect();
    let open = created().await?;
    assert_eq!(open.confidentiality_level, LEVEL_NORMAL);
    assert!(
        CaseMember::for_case(open.id).await?.is_empty(),
        "a normal case has no team"
    );
    Ok(())
}
