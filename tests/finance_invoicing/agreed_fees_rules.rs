//! Who may bill an agreed fee, and what stops it (#519, ADR 0099).
use super::agreed_fees::{LIST, Scene, codes, scene};
use super::*;
use crate::common::members::member_with_permissions;
use app::services::case_fees;
use app::services::fee_billing::PlanInput;
use laravel::testing::TestResponse;

fn plan_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}/honorarios/cobranca")
}

async fn bill(app: &Application, user: &User, client: i64, fee: &str) -> TestResponse {
    app.post(LIST)
        .acting_as(user)
        .json(json!({"client_id":client,"fees":[fee],"competence_month":"2027-03-01"}))
        .await
}

fn monthly_plan(revision: i32) -> Value {
    json!({"revision":revision,"first_month":"2027-01","last_month":"","pauses":[],"instalments":[],"charged_before_brl":"0,00"})
}

#[laravel::test]
async fn a_fee_without_a_plan_is_said_and_the_plan_makes_it_due(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.agree("contratual_mensal", 150_000, "2027-01-15").await?;
    let page = app.get(LIST).acting_as(&s.admin).await.assert_ok().assert_inertia();
    let blocked = page.prop("blocked").unwrap().as_array().unwrap().clone();
    let own = blocked
        .iter()
        .find(|row| row["legal_case_id"] == s.case.id)
        .expect("blocked");
    assert_eq!(
        (&own["kind"], &own["missing"]),
        (&json!("honorario"), &json!("sem_cobranca"))
    );

    let path = plan_path(s.case.id);
    let mut early = monthly_plan(0);
    early["first_month"] = json!("2026-12");
    let refused = app.put(&path).acting_as(&s.admin).json(early).await;
    refused.assert_invalid(&["first_month"]);
    app.put(&path)
        .acting_as(&s.admin)
        .json(monthly_plan(0))
        .await
        .assert_redirect();
    let page = app.get(LIST).acting_as(&s.admin).await.assert_ok().assert_inertia();
    let queue = page.prop("fee_queue").unwrap().as_array().unwrap().clone();
    let own: Vec<_> = queue.iter().filter(|row| row["client_id"] == s.client.id).collect();
    assert_eq!(own.len(), 3);
    assert_eq!(own[0]["description"], "Honorários mensais — 01/2027");
    Ok(())
}

#[laravel::test]
async fn a_plan_that_somebody_else_changed_is_not_overwritten(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.agree("contratual_mensal", 150_000, "2027-01-15").await?;
    let path = plan_path(s.case.id);
    app.put(&path)
        .acting_as(&s.admin)
        .json(monthly_plan(0))
        .await
        .assert_redirect();
    let stale = app.put(&path).acting_as(&s.admin).json(monthly_plan(0)).await;
    stale.assert_invalid(&["revision"]);
    let fees = app
        .get(format!("/erp/juridico/cases/{}/honorarios", s.case.id))
        .acting_as(&s.admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(fees.prop("billing_plan.revision").unwrap(), 1);
    assert_eq!(fees.prop("billing_plan.first_month").unwrap(), "2027-01");
    Ok(())
}

#[laravel::test]
async fn hours_of_a_case_with_a_retainer_are_marked(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let entry = approved_entry(s.firm.id, s.admin.id, s.case.id, 35_000).await?;
    let covered = async || -> Value {
        let page = app.get(LIST).acting_as(&s.admin).await.assert_ok().assert_inertia();
        let queue = page.prop("queue").unwrap().as_array().unwrap().clone();
        let row = queue.into_iter().find(|row| row["time_entry_id"] == entry);
        row.expect("the hour is in the queue")["covered_by_fee"].clone()
    };
    assert_eq!(covered().await, false);
    s.retainer().await?;
    assert_eq!(covered().await, true);
    Ok(())
}

#[laravel::test]
async fn a_changed_fee_stops_the_draft_that_has_the_old_amount(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let draft = s.draft(&[&s.month("2027-03")]).await?;
    s.agree("contratual_mensal", 200_000, "2027-03-01").await?;
    assert!(s.emit(draft).await.is_err());
    app.delete(format!("{LIST}/{draft}"))
        .acting_as(&s.admin)
        .await
        .assert_redirect();
    let amounts: Vec<String> = s.due().await?.into_iter().map(|(_, cents)| cents).collect();
    assert_eq!(
        amounts,
        ["150000", "150000", "200000"],
        "each month at the fee of its first day"
    );
    let draft = s.draft(&[&s.month("2027-03")]).await?;
    s.emit(draft).await?;
    Ok(())
}

async fn event(s: &Scene, agreement: i64, day: &str) -> laravel::Result<i64> {
    let event = case_fees::NewFeeEvent {
        case_id: s.case.id,
        agreement_id: Some(agreement),
        kind: "contratual",
        amount_cents: 150_000,
        recognition_on: day,
        client_contact_id: Some(s.client.id),
        opposing_contact_id: None,
        responsible_membership_id: None,
        evidence_reference: None,
        membership_id: s.member,
        actor_id: s.admin.id,
    };
    case_fees::create_event(s.firm.id, event).await
}

async fn receivable(s: &Scene, event: i64) -> laravel::Result<()> {
    let (firm, actor) = (s.firm.id, s.admin.id);
    case_fees::transition_event(
        firm,
        event,
        "a_receber",
        "2027-03-01",
        "Contrato",
        None,
        s.member,
        actor,
    )
    .await?;
    Ok(())
}

/// Fee events and invoices are two ways to a receivable: one amount takes only one of them.
#[laravel::test]
async fn a_fee_event_and_an_invoice_never_charge_the_same_month(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let agreement = s.agree("contratual_mensal", 150_000, "2027-01-01").await?;
    let plan = PlanInput {
        first_month: Some("2027-01"),
        ..s.plan(0)
    };
    s.save(plan).await?;
    let january = event(&s, agreement, "2027-01-10").await?;
    receivable(&s, january).await?;
    assert_eq!(codes(&s.due().await?), [s.month("2027-02"), s.month("2027-03")]);

    s.draft(&[&s.month("2027-02")]).await?;
    let february = event(&s, agreement, "2027-02-10").await?;
    assert!(receivable(&s, february).await.is_err());
    Ok(())
}

#[laravel::test]
async fn the_fee_of_another_client_or_firm_is_not_found(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let other =
        create!(Contact::factory() { firm_id: s.firm.id, contact_type: "client", name: "Outra cliente" }).await?;
    let elsewhere = create!(Firm::factory() {}).await?;
    let foreign = create!(LegalCase::factory() { firm_id: elsewhere.id }).await?;
    let foreign_fee = format!("mensal:{}:2027-03", foreign.id);
    for (client, fee) in [(other.id, s.month("2027-03")), (s.client.id, foreign_fee)] {
        bill(&app, &s.admin, client, &fee).await.assert_status(404);
    }
    app.put(plan_path(foreign.id))
        .acting_as(&s.admin)
        .json(monthly_plan(0))
        .await
        .assert_status(404);
    Ok(())
}

#[laravel::test]
async fn the_fee_of_a_hidden_case_is_counted_and_not_named(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let mut case = LegalCase::find_or_fail(s.case.id).await?;
    case.seal(s.admin.id).await?;
    let clerk = member_with_permissions(&s.firm, &["finance.view", "finance.manage"]).await?;
    bill(&app, &clerk, s.client.id, &s.month("2027-03"))
        .await
        .assert_status(404);
    let page = app.get(LIST).acting_as(&clerk).await.assert_ok().assert_inertia();
    let rows = page.prop("fee_queue").unwrap().as_array().unwrap().clone();
    assert!(rows.iter().all(|row| row["client_id"] != s.client.id), "{rows:?}");
    let hidden = page.prop("restricted_fees").unwrap().as_array().unwrap().clone();
    let own = hidden
        .iter()
        .find(|row| row["client_id"] == s.client.id)
        .expect("counted");
    assert_eq!((&own["count"], &own["amount_cents"]), (&json!(3), &json!("450000")));
    Ok(())
}

#[laravel::test]
async fn a_plan_needs_the_right_to_manage_fees(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.agree("contratual_mensal", 150_000, "2027-01-01").await?;
    let reader = member_with_permissions(&s.firm, &["finance.view", "law.cases.view"]).await?;
    let refused = app
        .put(plan_path(s.case.id))
        .acting_as(&reader)
        .json(monthly_plan(0))
        .await;
    assert!([403, 404].contains(&refused.status().as_u16()));
    let saved = query!("SELECT count(*) FROM case_fee_plans WHERE firm_id={s.firm.id} AND legal_case_id={s.case.id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(saved, Some(0));
    Ok(())
}
