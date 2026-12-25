//! A fixed fee that is corrected, given up or left behind by another client (#519, ADR 0099). The numbers are those of
//! the review of #540; `fee_billing::book::histories` tries thousands of other orders of events.
use super::agreed_fee_changes::{bill, thousands, travel};
use super::agreed_fees::{Scene, planned, scene};
use super::*;
use app::services::client_funds;
use app::services::fee_billing::PlanInput;

async fn page(app: &Application, s: &Scene) -> laravel::Result<Value> {
    let page = app.get(format!("/erp/juridico/cases/{}/honorarios", s.case.id));
    let page = page.acting_as(&s.admin).await.assert_ok().assert_inertia();
    Ok(page.prop("billing_plan").expect("plan").clone())
}

/// The case is of somebody else now.
async fn pass_on(s: &mut Scene) -> laravel::Result<Contact> {
    let next = create!(Contact::factory() { firm_id: s.firm.id, contact_type: "client", name: "Cliente B" }).await?;
    query!("UPDATE legal_cases SET contact_id={next.id} WHERE id={s.case.id}")
        .update()
        .await?;
    Ok(std::mem::replace(&mut s.client, next))
}

fn missing(code: &str, cents: i64) -> Vec<(String, String)> {
    vec![(code.to_owned(), cents.to_string())]
}

/// 12 of R$ 1.000,00, three of them billed. Then the firm mends the price to R$ 10.000,00 from the same day.
#[laravel::test]
async fn a_corrected_fixed_fee_is_not_billed_again(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    thousands(&s, 12).await?;
    bill(&s, 3).await?;
    travel(&app, "2027-04-05")?;
    s.agree("contratual_fixo", 1_000_000, "2027-01-01").await?;
    assert_eq!(
        (s.due().await?, s.missing().await?),
        (vec![], missing("cobranca_diferente", 700_000))
    );
    let shown = page(&app, &s).await?;
    assert_eq!(
        (&shown["left_cents"], &shown["billed_cents"]),
        (&json!("700000"), &json!("300000"))
    );

    let open = s.open().await?;
    assert_eq!(open.len(), 9);
    let plan = |cents| PlanInput {
        open_instalments: &open,
        instalments: planned(&[("2027-04-10", 100_000), ("2027-05-10", cents)]),
        ..s.plan(1)
    };
    assert!(s.save(plan(900_000)).await.is_err(), "the whole new price");
    s.save(plan(600_000)).await?;
    travel(&app, "2028-06-10")?;
    let due: Vec<String> = s.due().await?.into_iter().map(|due| due.1).collect();
    assert_eq!(due, ["100000", "600000"]);
    assert_eq!(s.missing().await?, vec![]);
    Ok(())
}

/// R$ 10.000,00 for the first instance, all billed. The fee of R$ 5.000,00 for the appeal is typed as if it took its
/// place. The case and the billing page say so, and the way that they name brings the R$ 5.000,00 back.
#[laravel::test]
async fn a_further_fee_typed_as_a_replacement_does_not_disappear(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.fixed(&[("2027-03-20", 1_000_000)]).await?;
    bill(&s, 1).await?;
    travel(&app, "2027-04-05")?;
    let above = async || -> laravel::Result<Value> { Ok(page(&app, &s).await?["above_price"].clone()) };
    assert_eq!((s.missing().await?, above().await?), (vec![], json!([])));
    s.agree("contratual_fixo", 500_000, "2027-04-01").await?;
    let shown = json!([{"version":1,"amount_cents":"500000","client":null}]);
    assert_eq!(
        (s.missing().await?, above().await?),
        (missing("fixo_ja_cobrado", 500_000), shown.clone())
    );

    // Somebody saves the plan as it is: it leaves the list, and the case still says it.
    s.save(s.plan(1)).await?;
    assert_eq!((s.missing().await?, above().await?), (vec![], shown));

    s.agree("contratual_fixo", 1_500_000, "2027-04-01").await?;
    assert_eq!(
        (s.missing().await?, above().await?),
        (missing("sem_cobranca", 500_000), json!([]))
    );
    s.save(PlanInput {
        instalments: planned(&[("2027-04-10", 500_000)]),
        ..s.plan(2)
    })
    .await?;
    let due: Vec<String> = s.due().await?.into_iter().map(|due| due.1).collect();
    assert_eq!((due, s.missing().await?), (vec!["500000".to_owned()], vec![]));
    Ok(())
}

/// Hours take the place of the fixed fee from its first day.
#[laravel::test]
async fn a_fixed_fee_replaced_from_its_first_day_is_listed_until_it_is_given_up(
    app: Application,
) -> laravel::Result<()> {
    let s = scene(&app).await?;
    thousands(&s, 12).await?;
    bill(&s, 3).await?;
    travel(&app, "2027-04-05")?;
    s.agree("hora", 0, "2027-01-01").await?;
    assert_eq!(
        (s.due().await?, s.missing().await?),
        (vec![], missing("parcelas_substituidas", 900_000))
    );
    let parts = page(&app, &s).await?["instalments"].as_array().expect("list").clone();
    let left: Vec<i64> = parts
        .iter()
        .filter(|part| part["hold"] == "anterior")
        .filter_map(|part| part["id"].as_i64())
        .collect();
    assert_eq!(left.len(), 9);
    s.save(PlanInput {
        given_up: &left,
        ..s.plan(1)
    })
    .await?;
    assert_eq!((s.due().await?, s.missing().await?), (vec![], vec![]));
    Ok(())
}

/// Nobody planned the fixed fee before hours took its place.
#[laravel::test]
async fn a_fixed_fee_that_was_never_planned_is_not_forgotten(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let version = s.agree("contratual_fixo", 500_000, "2027-01-01").await?;
    s.agree("hora", 0, "2027-03-01").await?;
    assert_eq!(s.missing().await?, missing("fixo_sem_cobranca", 500_000));
    assert_eq!(page(&app, &s).await?["unplanned"][0]["amount_cents"], "500000");
    let path = format!("/erp/juridico/cases/{}/honorarios/cobranca", s.case.id);
    let give_up = |version: i64| json!({"revision":0,"pauses":[],"open_instalments":[],"instalments":[],"given_up_rests":[version]});
    let put = async |form: Value| app.put(&path).acting_as(&s.admin).json(form).await;
    put(give_up(9)).await.assert_invalid(&["revision"]);
    put(give_up(1)).await.assert_redirect();
    assert_eq!(s.missing().await?, vec![]);
    assert_eq!(page(&app, &s).await?["instalments"][0]["hold"], "desistida");
    let kept = query!("SELECT count(*) FROM case_fee_agreements WHERE id={version}").scalar::<i64>();
    assert_eq!(kept.await?, Some(1));
    Ok(())
}

/// A agreed R$ 6.000,00, half of it billed. The case passes to B, who adds R$ 4.000,00, and the firm gives up what A
/// owes when it plans the new fee. Answers the instalment that was given up.
async fn given_up(app: &Application, s: &mut Scene) -> laravel::Result<i64> {
    s.fixed(&[("2027-03-20", 300_000), ("2027-03-25", 300_000)]).await?;
    bill(s, 1).await?;
    let first = pass_on(s).await?;
    s.agree_as("contratual_fixo", 400_000, "2027-03-01", Some(true)).await?;
    let shown = page(app, s).await?;
    assert_eq!(shown["left_cents"], "400000", "of B only");
    let owed = shown["instalments"][1].clone();
    assert_eq!(
        (&owed["hold"], &owed["client"]),
        (&json!("anterior"), &json!(first.name))
    );
    let id = owed["id"].as_i64().expect("id");
    s.save(PlanInput {
        given_up: &[id],
        instalments: planned(&[("2027-03-30", 400_000)]),
        ..s.plan(1)
    })
    .await?;
    Ok(id)
}

#[laravel::test]
async fn what_the_firm_gives_up_is_asked_of_nobody(app: Application) -> laravel::Result<()> {
    let mut s = scene(&app).await?;
    let gone = given_up(&app, &mut s).await?;
    assert_eq!(s.missing().await?, vec![]);

    // It still counts as done when somebody saves the plan again.
    let open = s.open().await?;
    let shown = page(&app, &s).await?;
    assert_eq!((&shown["left_cents"], open.len()), (&json!("400000"), 1));
    let again = PlanInput {
        open_instalments: &open,
        instalments: planned(&[("2027-04-05", 400_000)]),
        ..s.plan(2)
    };
    s.save(again).await?;
    let due: Vec<String> = s.due().await?.into_iter().map(|due| due.1).collect();
    assert_eq!((due, s.missing().await?), (vec!["400000".to_owned()], vec![]));
    let changed = query!("UPDATE case_fee_instalments SET given_up=false WHERE id={gone}")
        .update()
        .await;
    assert!(changed.is_err());
    Ok(())
}

/// An agreement without a client, planned while the case was of A. Then the case passes to B.
#[laravel::test]
async fn an_instalment_is_billed_to_the_client_that_is_written_on_it(app: Application) -> laravel::Result<()> {
    let mut s = scene(&app).await?;
    let old = query!(
        "INSERT INTO case_fee_agreements(firm_id,legal_case_id,version,fee_kind,amount_cents,effective_on,created_by)
         VALUES({s.firm.id},{s.case.id},1,'contratual_fixo',300000,'2027-01-01',{s.member}) RETURNING id"
    );
    old.scalar::<i64>().await?.expect("agreement");
    s.save(PlanInput {
        instalments: planned(&[("2027-03-20", 300_000)]),
        ..s.plan(0)
    })
    .await?;
    let first = pass_on(&mut s).await?;

    // Whoever says what an amount stands for reads of whom the instalment is.
    let named = format!("Honorários contratuais, de {}", first.name);
    assert_eq!(page(&app, &s).await?["open_sources"][0]["description"], named);
    let choices = client_funds::fee_choices(s.firm.id).await?;
    let choice = choices.iter().find(|choice| choice.case_id == s.case.id).expect("case");
    assert_eq!(choice.sources[0].description, named);
    assert!(choice.contact_ids.contains(&first.id));

    s.client = first;
    let due = s.due().await?;
    let draft = s.draft(&[&due[0].0]).await?;
    s.emit(draft).await?;
    Ok(())
}
