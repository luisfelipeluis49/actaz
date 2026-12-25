//! What a later edit, a broken record or another firm does to the check of a registered case (#519).

use app::models::{LegalCase, User};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

use super::cases::{CLIENT, check, clear, form, register, status};
use super::{JUSTIFICATION, client, seeded};

const NOBODY: &str = "Zuleica Wanderley Xisto";

fn with_client(opposing_party: &str, contact_id: i64) -> Value {
    let mut form = form(opposing_party);
    form["contact_id"] = json!(contact_id);
    form
}

async fn save(app: &Application, actor: &User, case: &LegalCase, form: Value) -> TestResponse {
    app.put(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(actor)
        .json(form)
        .await
}

/// A record that makes the query of its source fail: its parties are no list.
async fn break_a_former_record(firm_id: i64) -> laravel::Result<()> {
    let text = laravel::crypt::encrypt_string("[]")?;
    db::query!(
        "INSERT INTO crm_conflict_records
             (firm_id, kind, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on)
         VALUES ({firm_id}, 'ex_lead', {text}, '\"broken\"'::jsonb, {text}, '2026-12-04', '2026-12-04', '2031-12-04')"
    )
    .insert()
    .await?;
    Ok(())
}

#[laravel::test]
async fn a_new_client_alone_runs_the_check(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    register(&app, &admin, form(CLIENT)).await?;
    let first = client(firm.id, "Noêmia Valverde Rocha").await?;
    let named_on_the_other_side = client(firm.id, CLIENT).await?;
    let case = register(&app, &admin, with_client(NOBODY, first.id)).await?;
    assert_eq!(status(&case).await?.as_deref(), Some("clear"));

    save(&app, &admin, &case, with_client(NOBODY, named_on_the_other_side.id))
        .await
        .assert_redirect();
    assert_eq!(status(&case).await?.as_deref(), Some("possible"));
    check(&app, &admin, &case)
        .await
        .assert_json_path("report.hits.0.side", "contact")
        .assert_json_path("report.hits.0.source", "case_opponent");
    Ok(())
}

/// The reason was about helping the first client against this person. It says nothing about the second one.
#[laravel::test]
async fn a_clearance_does_not_carry_over_to_a_new_client(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    client(firm.id, CLIENT).await?;
    let first = client(firm.id, "Noêmia Valverde Rocha").await?;
    let second = client(firm.id, "Hélio Damásio Pinto").await?;
    let case = register(&app, &admin, with_client(CLIENT, first.id)).await?;
    let snapshot = check(&app, &admin, &case).await.json()["report"]["snapshot"].clone();
    clear(&app, &admin, &case, &snapshot, JUSTIFICATION).await.assert_ok();
    assert_eq!(status(&case).await?.as_deref(), Some("released"));

    save(&app, &admin, &case, with_client(CLIENT, second.id))
        .await
        .assert_redirect();
    assert_eq!(status(&case).await?.as_deref(), Some("possible"));
    clear(&app, &admin, &case, &snapshot, JUSTIFICATION)
        .await
        .assert_status(409);
    Ok(())
}

#[laravel::test]
async fn an_error_during_the_check_still_saves_the_case(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let person = client(firm.id, CLIENT).await?;
    break_a_former_record(firm.id).await?;
    let case = register(&app, &admin, with_client(NOBODY, person.id)).await?;
    assert_eq!(case.opposing_party.as_deref(), Some(NOBODY));
    assert_eq!(status(&case).await?.as_deref(), Some("incomplete"));

    let mut renamed = with_client("Tomé Brandão Quevedo", person.id);
    renamed["title"] = json!("Cobrança de aluguéis");
    save(&app, &admin, &case, renamed).await.assert_redirect();
    let saved = LegalCase::find_or_fail(case.id).await?;
    assert_eq!(saved.title, "Cobrança de aluguéis");
    assert_eq!(saved.conflict_status.as_deref(), Some("incomplete"));
    app.assert_database_has(
        "activity_log",
        json!({"subject_id": case.id, "action": "legal_case.conflict_checked", "metadata": {"completed": false}}),
    )
    .await;
    Ok(())
}

/// Whichever edit comes last, the status belongs to the opposing party that stays.
#[laravel::test]
async fn two_edits_at_once_leave_the_status_of_the_last_one(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    client(firm.id, CLIENT).await?;
    let case = register(&app, &admin, form(NOBODY)).await?;
    for _ in 0..4 {
        let (first, second) = tokio::join!(
            save(&app, &admin, &case, form(CLIENT)),
            save(&app, &admin, &case, form(NOBODY))
        );
        first.assert_redirect();
        second.assert_redirect();
        let saved = LegalCase::find_or_fail(case.id).await?;
        let expected = if saved.opposing_party.as_deref() == Some(CLIENT) {
            "possible"
        } else {
            "clear"
        };
        assert_eq!(saved.conflict_status.as_deref(), Some(expected));
    }
    Ok(())
}

/// The counts of the log include cases that the reader may not know of.
#[laravel::test]
async fn the_page_of_a_case_tells_nobody_how_many_matches_there_were(app: Application) -> laravel::Result<()> {
    let (firm, admin, lawyer, _) = seeded().await?;
    client(firm.id, CLIENT).await?;
    let mut open = form(CLIENT);
    open["confidentiality_level"] = json!("normal");
    let case = register(&app, &admin, open).await?;
    app.assert_database_has(
        "activity_log",
        json!({"subject_id": case.id, "metadata": {"hits": 1, "unresolved": 1}}),
    )
    .await;
    let page = app
        .get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&lawyer)
        .await;
    page.assert_ok().assert_see("legal_case.conflict_checked");
    assert!(!page.text().contains("unresolved"));
    Ok(())
}

#[laravel::test]
async fn a_case_of_another_firm_does_not_exist(app: Application) -> laravel::Result<()> {
    let (_, admin, _, _) = seeded().await?;
    let foreign = laravel::model::create!(app::models::Firm::factory() {}).await?;
    let case = super::matrix::case_of(foreign.id, None, CLIENT).await?;
    check(&app, &admin, &case).await.assert_not_found();
    clear(&app, &admin, &case, &json!("x"), JUSTIFICATION)
        .await
        .assert_not_found();
    assert_eq!(status(&case).await?, None);
    app.assert_database_missing(
        "activity_log",
        json!({"subject_type": "LegalCase", "subject_id": case.id}),
    )
    .await;
    Ok(())
}

/// The client of the moved case has other names and documents now, so the old outcome says nothing (#519).
#[laravel::test]
async fn a_merge_of_the_client_takes_the_result_of_the_check_away(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let source = client(firm.id, "Noêmia Valverde").await?;
    let target = client(firm.id, "Noêmia Valverde Rocha").await?;
    let mut own = form("Zuleica Wanderley Xisto");
    own["contact_id"] = json!(source.id);
    let moved = register(&app, &admin, own.clone()).await?;
    own["contact_id"] = json!(target.id);
    let kept = register(&app, &admin, own).await?;
    assert_eq!(status(&moved).await?.as_deref(), Some("clear"));
    let before = status(&kept).await?;

    app.post(format!("/erp/crm/contatos/{}/mesclar", source.id))
        .acting_as(&admin)
        .json(json!({ "target_contact_id": target.id }))
        .await
        .assert_redirect();

    assert_eq!(status(&moved).await?, None);
    assert_eq!(status(&kept).await?, before);
    let page = |id: i64| app.get(format!("/erp/juridico/cases/{id}")).acting_as(&admin);
    page(moved.id)
        .await
        .assert_inertia()
        .equals("conflict_client_merged", true);
    page(kept.id)
        .await
        .assert_inertia()
        .equals("conflict_client_merged", false);
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "action": "legal_case.conflict_reset", "subject_id": moved.id, "metadata": {}}),
    )
    .await;

    check(&app, &admin, &moved).await.assert_ok();
    page(moved.id)
        .await
        .assert_inertia()
        .equals("conflict_client_merged", false);
    Ok(())
}
