//! A new version that takes the place of only some of the fees in force (#519, ADR 0099).
use super::agreed_fees::{Scene, codes, planned, scene};
use super::*;
use app::services::case_fees;
use app::services::fee_billing::PlanInput;

/// R$ 1.500,00 a month since January, and R$ 6.000,00 on top for the defence.
async fn two_fees(s: &Scene) -> laravel::Result<()> {
    s.retainer().await?;
    s.agree_as("contratual_fixo", 600_000, "2027-01-01", Some(true)).await?;
    let plan = PlanInput {
        first_month: Some("2027-01"),
        instalments: planned(&[("2027-03-20", 600_000)]),
        ..s.plan(1)
    };
    s.save(plan).await
}

fn fees_path(s: &Scene) -> String {
    format!("/erp/juridico/cases/{}/honorarios/acordos", s.case.id)
}

#[laravel::test]
async fn the_person_ticks_which_fees_a_new_version_replaces(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    two_fees(&s).await?;
    let page = app.get(fees_path(&s).replace("/acordos", "")).acting_as(&s.admin).await;
    let page = page.assert_ok().assert_inertia();
    let standing = page.prop("standing_fees").unwrap().as_array().unwrap().clone();
    let listed: Vec<_> = standing.iter().map(|fee| (&fee["id"], &fee["amount_cents"])).collect();
    assert_eq!(listed, [(&json!(1), &json!("150000")), (&json!(2), &json!("600000"))]);

    let post = async |form: Value| app.post(fees_path(&s)).acting_as(&s.admin).json(form).await;
    let mut form = json!({"fee_kind":"contratual_fixo","amount_brl":"8.000,00","effective_on":"2027-03-05",
        "previous_fee":"substitui"});
    post(form.clone()).await.assert_invalid(&["replaced_versions"]);
    // Version 7 does not exist, as when somebody else changed the fees while the form was open.
    for unknown in [json!([]), json!([7]), json!([2, 7])] {
        form["replaced_versions"] = unknown;
        post(form.clone()).await.assert_invalid(&["replaced_versions"]);
    }
    // A form sends text.
    form["replaced_versions"] = json!(["2"]);
    post(form).await.assert_redirect();

    let months = [s.month("2027-01"), s.month("2027-02"), s.month("2027-03")];
    assert_eq!(codes(&s.due().await?), months, "the monthly fee goes on");
    assert_eq!(
        s.missing().await?,
        [("cobranca_diferente".to_owned(), "800000".to_owned())]
    );
    let stored = query!("SELECT array_to_string(replaced_versions,',') FROM case_fee_agreements WHERE legal_case_id={s.case.id} AND version=3")
        .scalar::<String>()
        .await?;
    assert_eq!(stored.as_deref(), Some("2"));
    Ok(())
}

/// A colleague replaces both fees by one while the form with the two is open. The old list must not end the new fee.
#[laravel::test]
async fn an_old_list_is_refused_when_one_fee_is_left(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    two_fees(&s).await?;
    let post = async |form: Value| app.post(fees_path(&s)).acting_as(&s.admin).json(form).await;
    post(
        json!({"fee_kind":"contratual_mensal","amount_brl":"2.000,00","effective_on":"2027-03-01",
        "previous_fee":"substitui","replaced_versions":["1","2"]}),
    )
    .await
    .assert_redirect();
    let mut form = json!({"fee_kind":"contratual_fixo","amount_brl":"8.000,00","effective_on":"2027-03-05",
        "previous_fee":"substitui","replaced_versions":["2"]});
    post(form.clone()).await.assert_invalid(&["previous_fee"]);
    form["replaced_versions"] = json!([]);
    post(form).await.assert_redirect();
    Ok(())
}

/// An agreement from before the list existed: it replaced every fee, and it still does.
#[laravel::test]
async fn a_stored_replacement_without_a_list_still_ends_every_fee(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    two_fees(&s).await?;
    query!(
        "INSERT INTO case_fee_agreements(firm_id,legal_case_id,client_contact_id,version,supersedes_id,fee_kind,amount_cents,effective_on,created_by,adds_to_previous)
         SELECT firm_id,legal_case_id,client_contact_id,3,id,'contratual_fixo',800000,'2027-02-01',created_by,FALSE
         FROM case_fee_agreements WHERE legal_case_id={s.case.id} AND version=2"
    )
    .insert()
    .await?;
    assert_eq!(codes(&s.due().await?), [s.month("2027-01")]);
    Ok(())
}

#[laravel::test]
async fn both_fees_can_be_ticked_and_one_fee_asks_for_no_list(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    two_fees(&s).await?;
    s.agree_in_place_of("contratual_mensal", 250_000, "2027-03-01", (Some(false), &[1, 2]))
        .await?;
    let march = (s.month("2027-03"), "250000".to_owned());
    assert_eq!(s.due().await?.last(), Some(&march));
    let standing = case_fees::standing_fees(s.firm.id, s.case.id, None).await?;
    assert_eq!(standing.len(), 1);
    s.agree("contratual_mensal", 260_000, "2027-04-01").await?;
    let changed = query!(
        "UPDATE case_fee_agreements SET replaced_versions='{{1}}' WHERE legal_case_id={s.case.id} AND version=4"
    );
    assert!(changed.update().await.is_err(), "a version never changes");
    Ok(())
}

/// The version that was never answered came after two fees, so its answer has the same list.
#[laravel::test]
async fn an_old_version_is_answered_with_the_same_list(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    two_fees(&s).await?;
    let old = query!(
        "INSERT INTO case_fee_agreements(firm_id,legal_case_id,client_contact_id,version,supersedes_id,fee_kind,amount_cents,effective_on,created_by)
         SELECT firm_id,legal_case_id,client_contact_id,3,id,'contratual_fixo',700000,'2027-02-01',created_by
         FROM case_fee_agreements WHERE legal_case_id={s.case.id} AND version=2 RETURNING id"
    );
    let old = old.scalar::<i64>().await?.expect("version 3");
    assert_eq!(s.missing().await?[0].0, "sem_resposta");
    let path = format!("{}/{old}/valor-anterior", fees_path(&s));
    let put = async |form: Value| app.put(&path).acting_as(&s.admin).json(form).await;
    put(json!({"previous_fee":"substitui"}))
        .await
        .assert_invalid(&["replaced_versions"]);
    put(json!({"previous_fee":"substitui","replaced_versions":["2"]}))
        .await
        .assert_redirect();
    let months = [s.month("2027-01"), s.month("2027-02"), s.month("2027-03")];
    assert_eq!(codes(&s.due().await?), months);
    Ok(())
}

/// A month is one line for one client, so two clients cannot have a monthly fee for the same days.
#[laravel::test]
async fn a_second_client_does_not_add_a_monthly_fee(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let next = create!(Contact::factory() { firm_id: s.firm.id, contact_type: "client", name: "Nova cliente" }).await?;
    query!("UPDATE legal_cases SET contact_id={next.id} WHERE id={s.case.id}")
        .update()
        .await?;
    let form = |answer: &str| json!({"fee_kind":"contratual_mensal","amount_brl":"2.000,00","effective_on":"2027-03-01","previous_fee":answer});
    let post = async |form: Value| app.post(fees_path(&s)).acting_as(&s.admin).json(form).await;
    post(form("soma")).await.assert_invalid(&["previous_fee"]);
    post(form("substitui")).await.assert_redirect();
    let rows = invoicing::agreed_fees(s.firm.id).await?.due;
    let own = rows.iter().filter(|row| row.legal_case_id == s.case.id);
    let clients: Vec<i64> = own.map(|row| row.client_id).collect();
    assert_eq!(clients, [s.client.id, s.client.id, next.id]);
    Ok(())
}

/// The billing settings of the case list every fee in force, not the version that came last.
#[laravel::test]
async fn the_billing_page_shows_every_fee_in_force(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    s.agree_as("exito", 0, "2027-02-01", None).await?;
    let fixed_before = fixed_total(&app, &s).await?;
    s.agree_as("contratual_fixo", 600_000, "2027-02-01", Some(true)).await?;
    s.agree_as("contratual_fixo", 100_000, "2027-06-01", Some(true)).await?;
    let page = app
        .get("/erp/juridico/faturamento")
        .acting_as(&s.admin)
        .await
        .assert_ok()
        .assert_inertia();
    let rows = page.prop("listing.rows").unwrap().as_array().unwrap().clone();
    let row = rows.iter().find(|row| row["case_id"] == s.case.id).expect("case");
    let terms = row["terms"].as_array().expect("terms").iter();
    let terms: Vec<_> = terms
        .map(|fee| (fee["kind"].clone(), fee["amount_cents"].clone()))
        .collect();
    let expected = [
        (json!("contratual_mensal"), json!("150000")),
        (json!("exito"), Value::Null),
        (json!("contratual_fixo"), json!("600000")),
    ];
    assert_eq!(terms, expected, "the one from June is not in force yet");
    assert_eq!(fixed_total(&app, &s).await? - fixed_before, 600_000);
    Ok(())
}

async fn fixed_total(app: &Application, s: &Scene) -> laravel::Result<i64> {
    let page = app
        .get("/erp/juridico/faturamento")
        .acting_as(&s.admin)
        .await
        .assert_ok()
        .assert_inertia();
    let total = page
        .prop("listing.fixed_fees_cents")
        .unwrap()
        .as_str()
        .expect("cents")
        .to_owned();
    Ok(total.parse().expect("cents"))
}
