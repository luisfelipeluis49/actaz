//! An edit page that was opened before somebody else saved the case does not overwrite the newer values (#519).

use laravel::db;
use laravel::testing::TestResponse;

use super::*;

async fn opened_with(app: &Application, f: &Fixture, legal_case: &LegalCase) -> String {
    let page = app
        .get(format!("/erp/juridico/cases/{}/editar", legal_case.id))
        .acting_as(&f.admin_a)
        .await;
    let page = page.assert_ok().assert_inertia();
    page.prop("legal_case.updated_at")
        .and_then(|at| at.as_str())
        .expect("updated_at")
        .to_string()
}

async fn save(app: &Application, f: &Fixture, legal_case: &LegalCase, title: &str, seen: &str) -> TestResponse {
    app.put(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&f.admin_a)
        .form(with(judicial_form(title), "updated_at", seen))
        .await
}

#[laravel::test]
async fn an_old_tab_does_not_overwrite_newer_values(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let legal_case = create!(LegalCase::factory() { firm_id: f.firm_a.id, title: "Original" }).await?;
    let seen = opened_with(&app, &f, &legal_case).await;

    app.travel(1.minutes());
    save(&app, &f, &legal_case, "Salvo pela primeira aba", &seen)
        .await
        .assert_redirect_to(format!("/erp/juridico/cases/{}", legal_case.id));

    save(&app, &f, &legal_case, "Aba antiga", &seen)
        .await
        .assert_invalid_messages(&[("updated_at", "abra a versão atual em outra aba")]);
    assert_eq!(
        LegalCase::find_or_fail(legal_case.id).await?.title,
        "Salvo pela primeira aba"
    );

    let current = opened_with(&app, &f, &legal_case).await;
    assert_ne!(current, seen);
    save(&app, &f, &legal_case, "Com a versão atual", &current)
        .await
        .assert_redirect_to(format!("/erp/juridico/cases/{}", legal_case.id));
    assert_eq!(
        LegalCase::find_or_fail(legal_case.id).await?.title,
        "Com a versão atual"
    );
    Ok(())
}

/// The change may also come from another place, such as the hand-over of the cases of a member who leaves.
#[laravel::test]
async fn a_change_outside_the_form_counts_too(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let legal_case = create!(LegalCase::factory() { firm_id: f.firm_a.id, title: "Original" }).await?;
    let seen = opened_with(&app, &f, &legal_case).await;
    db::query!(
        "UPDATE legal_cases SET court = 'TJRJ', updated_at = updated_at + interval '1 second' WHERE id = {legal_case.id}"
    )
    .update()
    .await?;

    save(&app, &f, &legal_case, "Aba antiga", &seen)
        .await
        .assert_invalid(&["updated_at"]);
    let stored = LegalCase::find_or_fail(legal_case.id).await?;
    assert_eq!(
        (stored.title.as_str(), stored.court.as_deref()),
        ("Original", Some("TJRJ"))
    );
    Ok(())
}
