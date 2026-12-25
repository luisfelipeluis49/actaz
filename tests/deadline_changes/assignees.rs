use app::models::{CaseMember, Deadline, LegalCase, User};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::Value;

use super::support::{LAWYER, World, counted, facts, page, with, world};
use crate::common::members::member_with_permissions;

const FORM: &str = "/erp/juridico/prazos/novo";

/// The case with a level that hides it from `lawyer`, who is not on its team.
async fn confidential(w: &World) -> laravel::Result<LegalCase> {
    let mut case = w.case.clone();
    update!(case {
        confidentiality_level: "confidencial".to_string()
    })
    .await?;
    Ok(case)
}

async fn people(app: &Application, user: &User, case_id: i64) -> Value {
    let url = format!("/erp/juridico/prazos/responsaveis?legal_case_id={case_id}");
    app.get(url).acting_as(user).await.json()
}

fn has(list: &Value, user: &User) -> bool {
    list.as_array()
        .is_some_and(|people| people.iter().any(|person| person["id"] == user.id))
}

#[laravel::test]
async fn a_person_who_cannot_see_the_case_joins_its_team_or_is_refused(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let case = confidential(&w).await?;
    let offered = people(&app, &w.admin, case.id).await;
    assert!(has(&offered["addable"], &w.lawyer) && !has(&offered["eligible"], &w.lawyer));

    let form = with(facts(case.id), "assignee_id", &w.lawyer.id.to_string());
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .from(FORM)
        .form(form.clone())
        .await
        .assert_invalid_messages(&[("assignee_id", "não tem acesso ao processo")]);
    assert_eq!(
        Deadline::query()
            .filter(Deadline::legal_case_id.eq(case.id))
            .count()
            .await?,
        0
    );
    assert!(!CaseMember::is_member(case.id, w.lawyer.id).await?);

    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .from(FORM)
        .form(with(form, "add_to_team", "1"))
        .await
        .assert_redirect_to("/erp/juridico/prazos");
    assert!(CaseMember::is_member(case.id, w.lawyer.id).await?);
    assert_the_new_member_opens_the_deadline(&app, &w.lawyer, case.id).await
}

async fn assert_the_new_member_opens_the_deadline(app: &Application, user: &User, case_id: i64) -> laravel::Result<()> {
    app.assert_database_has(
        "activity_log",
        json!({ "action": "legal_case.member_added", "subject_id": case_id }),
    )
    .await;
    let deadline = Deadline::query()
        .filter(Deadline::legal_case_id.eq(case_id))
        .first()
        .await?
        .expect("a deadline");
    app.get(page(&deadline)).acting_as(user).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn a_sealed_case_tells_nothing_about_access(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    let mut case = w.case.clone();
    case.seal(w.admin.id).await?;
    let offered = people(&app, &w.admin, case.id).await;
    assert_eq!(offered["addable"], json!([]));
    assert!(!has(&offered["eligible"], &w.lawyer));

    // The same words for a member without access and for someone who does not exist, also with the box ticked.
    for id in [w.lawyer.id, 9_999_999] {
        app.post(format!("{}/atribuicao", page(&deadline)))
            .acting_as(&w.admin)
            .from(&page(&deadline))
            .form([("assignee_id", id.to_string()), ("add_to_team", "1".to_string())])
            .await
            .assert_invalid_messages(&[(
                "assignee_id",
                "Selecione um advogado ativo do escritório, com acesso a este processo.",
            )]);
    }
    assert!(!CaseMember::is_member(case.id, w.lawyer.id).await?);
    app.get(format!("/erp/juridico/prazos/responsaveis?legal_case_id={}", case.id))
        .acting_as(&w.lawyer)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn creation_and_change_follow_one_rule(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let deadline = counted(&app, &w, None).await?;
    let reader = member_with_permissions(&w.firm, &["law.cases.view"]).await?;
    assert!(!has(&people(&app, &w.admin, w.case.id).await["eligible"], &reader));
    app.post("/erp/juridico/prazos")
        .acting_as(&w.admin)
        .from(FORM)
        .form(with(facts(w.case.id), "assignee_id", &reader.id.to_string()))
        .await
        .assert_invalid(&["assignee_id"]);
    app.post(format!("{}/atribuicao", page(&deadline)))
        .acting_as(&w.admin)
        .from(&page(&deadline))
        .form([("assignee_id", reader.id.to_string())])
        .await
        .assert_invalid(&["assignee_id"]);
    Ok(())
}

#[laravel::test]
async fn new_deadline_selects_only_the_case_it_was_opened_from(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    app.get(FORM)
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("selected_case_id", Value::Null);
    app.get(format!("{FORM}?processo={}", w.case.id))
        .acting_as(&w.admin)
        .await
        .assert_inertia()
        .equals("selected_case_id", w.case.id);
    let outside = member_with_permissions(&w.firm, &LAWYER).await?;
    let mut case = w.case.clone();
    case.seal(w.admin.id).await?;
    app.get(format!("{FORM}?processo={}", case.id))
        .acting_as(&outside)
        .await
        .assert_not_found();
    Ok(())
}
