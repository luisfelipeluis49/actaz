//! Who may change the access to a confidential case, who always stays, and what the activity log says (#519).

use app::models::{
    ActivityLog, CaseMember, Firm, FirmUser, LEVEL_CONFIDENCIAL, LEVEL_NORMAL, LegalCase, Profile, User,
};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::case_access::{
    add_member, case_of, case_path, change_level, grant_emergency_access, new_case, remove_member,
};
use super::{create_member, setup_fixture};

async fn viewer(firm: &Firm) -> laravel::Result<User> {
    let profile = Profile::query()
        .filter(Profile::name.eq("Collaborator"))
        .first_or_fail()
        .await?;
    create_member(firm.id, &profile, "Pessoa Leitora", "leitora-519@example.test").await
}

async fn suspend(user: &User) -> laravel::Result<()> {
    let mut member = FirmUser::query()
        .filter(FirmUser::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    update!(member { active: false }).await
}

/// The metadata of the entries with this action about the case, the oldest first.
async fn logged(case: &LegalCase, action: &str) -> laravel::Result<Vec<Value>> {
    let logs = ActivityLog::query()
        .filter(ActivityLog::subject_id.eq(case.id) & ActivityLog::action.eq(action))
        .order_by(ActivityLog::id.asc())
        .get()
        .await?;
    Ok(logs.into_iter().map(|log| log.metadata).collect())
}

fn edit(responsible: Option<i64>) -> Vec<(&'static str, String)> {
    let mut form = new_case(LEVEL_CONFIDENCIAL, &[]);
    form.push((
        "responsible_user_id",
        responsible.map(|id| id.to_string()).unwrap_or_default(),
    ));
    form
}

#[laravel::test]
async fn a_member_who_only_views_changes_nothing(app: Application) -> laravel::Result<()> {
    let (firm, _, _, lawyer, assistant, _) = setup_fixture().await?;
    let case = case_of(&firm, &lawyer, LEVEL_CONFIDENCIAL).await?;
    let reader = viewer(&firm).await?;
    CaseMember::add(firm.id, case.id, reader.id, None).await?;

    app.get(case_path(&case))
        .acting_as(&reader)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("access.can_manage", false);
    add_member(&app, &reader, &case, assistant.id).await.assert_forbidden();
    remove_member(&app, &reader, &case, reader.id).await.assert_forbidden();
    change_level(&app, &reader, &case, LEVEL_NORMAL, "Para todos verem.")
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn a_person_whose_profile_does_not_see_cases_is_no_choice(app: Application) -> laravel::Result<()> {
    let (firm, _, _, lawyer, _, _) = setup_fixture().await?;
    let case = case_of(&firm, &lawyer, LEVEL_CONFIDENCIAL).await?;
    let empty = Profile::factory().create().await?;
    let without = create_member(firm.id, &empty, "Sem Processos", "sem-processos-519@example.test").await?;

    add_member(&app, &lawyer, &case, without.id)
        .await
        .assert_invalid(&["user_id"]);
    assert!(!CaseMember::is_member(case.id, without.id).await?);
    Ok(())
}

#[laravel::test]
async fn a_confidential_case_keeps_an_active_person(app: Application) -> laravel::Result<()> {
    let (firm, _, admin, lawyer, assistant, _) = setup_fixture().await?;
    let mut case = case_of(&firm, &lawyer, LEVEL_CONFIDENCIAL).await?;

    // Nobody is on the team, so the responsible lawyer can only be replaced.
    let put = async |form| app.put(case_path(&case)).acting_as(&admin).form(form).await;
    put(edit(None)).await.assert_invalid(&["responsible_user_id"]);
    put(edit(Some(assistant.id))).await.assert_redirect();

    update!(case {
        responsible_user_id: None
    })
    .await?;
    CaseMember::add(firm.id, case.id, lawyer.id, None).await?;
    CaseMember::add(firm.id, case.id, assistant.id, None).await?;
    suspend(&assistant).await?;
    // The suspended person is on the list, but they do not count as somebody who sees the case.
    remove_member(&app, &admin, &case, lawyer.id)
        .await
        .assert_invalid(&["user_id"]);
    app.get(case_path(&case))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .satisfies("access.people", |people: Vec<Value>| {
            let blocked = |id: i64| {
                people
                    .iter()
                    .find(|p| p["user_id"] == id)
                    .map(|p| p["without_access"].clone())
            };
            blocked(lawyer.id) == Some(json!(false)) && blocked(assistant.id) == Some(json!(true))
        });
    remove_member(&app, &admin, &case, assistant.id).await.assert_redirect();
    assert!(CaseMember::is_member(case.id, lawyer.id).await?);
    Ok(())
}

#[laravel::test]
async fn every_change_of_access_is_logged_with_ids(app: Application) -> laravel::Result<()> {
    let (_, _, _, lawyer, assistant, _) = setup_fixture().await?;
    app.post("/erp/juridico/processos")
        .acting_as(&lawyer)
        .form(new_case(LEVEL_CONFIDENCIAL, &[assistant.id]))
        .await
        .assert_redirect();
    let case = LegalCase::query()
        .order_by(LegalCase::id.desc())
        .first_or_fail()
        .await?;
    assert_eq!(
        logged(&case, "legal_case.member_added").await?,
        [json!({ "user_id": lawyer.id }), json!({ "user_id": assistant.id })]
    );

    app.put(case_path(&case))
        .acting_as(&lawyer)
        .form(edit(Some(assistant.id)))
        .await
        .assert_redirect();
    assert_eq!(
        logged(&case, "legal_case.responsible_changed").await?,
        [json!({ "from": null, "to": assistant.id })]
    );
    app.get(case_path(&case))
        .acting_as(&lawyer)
        .await
        .assert_inertia()
        .equals("activity.0.action", "legal_case.responsible_changed")
        .equals("activity.0.person_name", assistant.name.clone());
    Ok(())
}

#[laravel::test]
async fn raising_the_level_logs_who_joins_the_team(app: Application) -> laravel::Result<()> {
    let (firm, _, _, lawyer, assistant, _) = setup_fixture().await?;
    let case = case_of(&firm, &lawyer, LEVEL_NORMAL).await?;
    change_level(&app, &assistant, &case, LEVEL_CONFIDENCIAL, "")
        .await
        .assert_redirect();
    assert_eq!(
        logged(&case, "legal_case.member_added").await?,
        [json!({ "user_id": assistant.id }), json!({ "user_id": lawyer.id })]
    );
    Ok(())
}

/// Sealing puts the person on the allow-list, which would make the emergency access permanent.
#[laravel::test]
async fn emergency_access_does_not_seal_the_case(app: Application) -> laravel::Result<()> {
    let (firm, _, admin, lawyer, substitute, _) = setup_fixture().await?;
    let case = case_of(&firm, &lawyer, LEVEL_CONFIDENCIAL).await?;
    let sealer = Profile::factory().create().await?;
    for key in ["law.cases.view", "law.cases.manage", "law.cases.sealed.manage"] {
        laravel::db::query!(
            "INSERT INTO profile_permission (profile_id, permission_id)
             SELECT {sealer.id}, id FROM permissions WHERE key = {key}"
        )
        .insert()
        .await?;
    }
    let mut member = FirmUser::query()
        .filter(FirmUser::user_id.eq(substitute.id))
        .first_or_fail()
        .await?;
    update!(member { profile_id: sealer.id }).await?;
    grant_emergency_access(&app, &substitute, &admin, &case).await?;

    let mut form = edit(Some(lawyer.id));
    form.push(("is_sealed", "1".to_string()));
    app.put(case_path(&case))
        .acting_as(&substitute)
        .form(form)
        .await
        .assert_invalid(&["is_sealed"]);
    assert!(!LegalCase::find_or_fail(case.id).await?.is_sealed);
    assert!(!CaseMember::is_member(case.id, substitute.id).await?);
    Ok(())
}
