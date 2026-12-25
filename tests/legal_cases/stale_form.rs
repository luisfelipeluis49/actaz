//! An edit page that was opened before somebody else saved the case does not overwrite the newer values (#519).

use laravel::db;
use laravel::testing::TestResponse;

use super::*;
use crate::common::second_connection::{commit, own_pid, second, until_it_waits};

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

/// Both saves pass the first look at the case. The one that gets the row second compares again, with the row it locked.
#[laravel::test]
async fn a_save_that_waited_for_another_one_does_not_overwrite_it(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let legal_case = create!(LegalCase::factory() { firm_id: f.firm_a.id, title: "Original" }).await?;
    let seen = opened_with(&app, &f, &legal_case).await;
    let pid = own_pid().await?;
    commit(db::default_connection()?).await?;

    second()?
        .query(
            "UPDATE legal_cases SET title = 'Da outra aba', updated_at = updated_at + interval '1 second' WHERE id = $1",
        )
        .bind(legal_case.id)
        .update()
        .await?;
    let other_tab = async {
        until_it_waits(pid).await?;
        commit(second()?).await
    };
    let (answer, other_tab) = tokio::join!(save(&app, &f, &legal_case, "Aba antiga", &seen), other_tab);

    other_tab?;
    answer.assert_invalid_messages(&[("updated_at", "abra a versão atual em outra aba")]);
    assert_eq!(LegalCase::find_or_fail(legal_case.id).await?.title, "Da outra aba");
    Ok(())
}
