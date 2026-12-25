//! A fee agreement that changes, ends or passes to another client: nothing is billed twice and nothing is lost (#519).
use super::agreed_fees::{LIST, codes, planned, scene};
use super::*;
use app::services::fee_billing::{self, PlanInput};

fn missing(code: &str, cents: i64) -> Vec<(String, String)> {
    vec![(code.to_owned(), cents.to_string())]
}

/// A draft of R$ 10.000,00, and then the parties agree R$ 3.000,00.
#[laravel::test]
async fn a_draft_with_an_instalment_of_the_old_fee_is_not_issued(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.fixed(&[("2027-03-20", 1_000_000)]).await?;
    let due = s.due().await?;
    let draft = s.draft(&[&due[0].0]).await?;
    s.agree("contratual_fixo", 300_000, "2027-03-05").await?;
    assert!(s.emit(draft).await.is_err());
    let status = query!("SELECT status FROM invoices WHERE id={draft}")
        .scalar::<String>()
        .await?;
    assert_eq!(status.as_deref(), Some("rascunho"));
    Ok(())
}

/// The same amount, but the fee is a monthly one now.
#[laravel::test]
async fn a_draft_with_an_instalment_of_another_kind_of_fee_is_not_issued(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.fixed(&[("2027-03-20", 1_000_000)]).await?;
    let due = s.due().await?;
    let draft = s.draft(&[&due[0].0]).await?;
    s.agree("contratual_mensal", 1_000_000, "2027-03-05").await?;
    assert!(s.emit(draft).await.is_err());
    Ok(())
}

#[laravel::test]
async fn a_closed_case_bills_until_the_month_of_its_closing(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let march = s.draft(&[&s.month("2027-03")]).await?;
    let id = s.case.id;
    query!("UPDATE legal_cases SET status='closed',closed_on='2027-02-10' WHERE id={id}")
        .update()
        .await?;
    app.travel_to("2027-06-10T15:00:00Z".parse::<Timestamp>()?);
    assert_eq!(codes(&s.due().await?), [s.month("2027-01"), s.month("2027-02")]);
    assert!(
        s.emit(march).await.is_err(),
        "the draft holds a month after the closing"
    );
    Ok(())
}

/// Nobody planned the fee before the case was closed: its months still wait for somebody.
#[laravel::test]
async fn closing_a_case_does_not_hide_a_fee_that_nobody_planned(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.agree("contratual_mensal", 150_000, "2027-01-01").await?;
    query!("UPDATE legal_cases SET status='closed',closed_on='2027-02-10' WHERE id={s.case.id}")
        .update()
        .await?;
    assert_eq!(s.missing().await?, missing("sem_cobranca", 150_000));
    // Nothing is owed: a first month after the closing says so.
    let nothing = PlanInput {
        first_month: Some("2027-03"),
        ..s.plan(0)
    };
    s.save(nothing).await?;
    assert_eq!((s.missing().await?, s.due().await?), (vec![], vec![]));
    Ok(())
}

/// A fixed fee, then hours, then a fixed fee again from 5 March.
#[laravel::test]
async fn a_fixed_fee_that_begins_again_has_no_instalment_from_before(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.fixed(&[("2027-01-20", 600_000)]).await?;
    s.draft(&[&s.due().await?[0].0]).await?;
    s.agree("hora", 0, "2027-02-01").await?;
    s.agree("contratual_fixo", 500_000, "2027-03-05").await?;
    assert_eq!(s.missing().await?, missing("sem_cobranca", 500_000));
    let from = |due_on| PlanInput {
        instalments: planned(&[(due_on, 500_000)]),
        ..s.plan(1)
    };
    assert!(
        s.save(from("2027-03-04")).await.is_err(),
        "once billed, nothing would count it"
    );
    s.save(from("2027-03-05")).await?;
    s.draft(&[&s.due().await?[0].0]).await?;
    assert_eq!((s.missing().await?, s.due().await?), (vec![], vec![]));
    Ok(())
}

#[laravel::test]
async fn a_success_fee_comes_on_top_of_the_monthly_one(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let before = s.due().await?;
    s.agree_as("exito", 0, "2027-02-01", None).await?;
    assert_eq!(s.due().await?, before);
    assert_eq!(s.missing().await?, vec![]);
    Ok(())
}

#[laravel::test]
async fn the_months_before_an_hourly_fee_stay_due(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    // This hour is from February, when the monthly fee paid for it. Today the case bills by the hour.
    let entry = approved_entry(s.firm.id, s.admin.id, s.case.id, 35_000).await?;
    s.agree("hora", 0, "2027-03-01").await?;
    assert_eq!(codes(&s.due().await?), [s.month("2027-01"), s.month("2027-02")]);
    let page = app.get(LIST).acting_as(&s.admin).await.assert_ok().assert_inertia();
    let queue = page.prop("queue").unwrap().as_array().unwrap().clone();
    let hour = queue
        .iter()
        .find(|row| row["time_entry_id"] == entry)
        .expect("in the queue");
    assert_eq!(hour["covered_by_fee"], true, "by the terms of the day of the work");
    Ok(())
}

/// The plan ended in January, and a new monthly fee began in February.
#[laravel::test]
async fn a_monthly_fee_outside_of_its_plan_is_listed(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let ended = PlanInput {
        first_month: Some("2027-01"),
        last_month: Some("2027-01"),
        ..s.plan(1)
    };
    s.save(ended).await?;
    assert_eq!(s.missing().await?, vec![], "it ended as planned");
    s.agree("contratual_mensal", 200_000, "2027-02-01").await?;
    assert_eq!(s.missing().await?, missing("fora_do_periodo", 200_000));
    let open = PlanInput {
        first_month: Some("2027-01"),
        ..s.plan(2)
    };
    s.save(open).await?;
    assert_eq!(s.missing().await?, vec![]);
    assert_eq!(s.due().await?.len(), 3);
    Ok(())
}

/// R$ 6.000,00 are billed when the parties agree R$ 4.000,00.
#[laravel::test]
async fn a_second_fixed_fee_asks_about_the_first_one(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.fixed(&[("2027-03-20", 600_000)]).await?;
    let draft = s.draft(&[&s.due().await?[0].0]).await?;
    s.emit(draft).await?;
    let page = format!("/erp/juridico/cases/{}/honorarios", s.case.id);
    let mut form = json!({"fee_kind":"contratual_fixo","amount_brl":"4.000,00","effective_on":"2027-03-05"});
    let post = async |form: &Value| {
        app.post(format!("{page}/acordos"))
            .acting_as(&s.admin)
            .json(form.clone())
            .await
    };
    post(&form).await.assert_invalid(&["previous_fee"]);
    form["previous_fee"] = json!("soma");
    post(&form).await.assert_redirect();
    assert_eq!(s.missing().await?, missing("sem_cobranca", 400_000));
    let shown = app.get(&page).acting_as(&s.admin).await.assert_ok().assert_inertia();
    assert_eq!(shown.prop("billing_plan.fixed_cents").unwrap(), "1000000");
    assert_eq!(shown.prop("billing_plan.left_cents").unwrap(), "400000");
    Ok(())
}

/// A version from before the question was asked.
#[laravel::test]
async fn an_old_second_fixed_fee_waits_for_its_answer(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.fixed(&[("2027-03-20", 600_000)]).await?;
    let draft = s.draft(&[&s.due().await?[0].0]).await?;
    s.emit(draft).await?;
    let old = query!(
        "INSERT INTO case_fee_agreements(firm_id,legal_case_id,client_contact_id,version,supersedes_id,fee_kind,amount_cents,effective_on,created_by)
         SELECT firm_id,legal_case_id,client_contact_id,2,id,fee_kind,400000,'2027-03-05',created_by
         FROM case_fee_agreements WHERE firm_id={s.firm.id} AND legal_case_id={s.case.id} RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("version 2");
    assert_eq!(s.missing().await?, missing("sem_resposta", 400_000));

    let path = format!(
        "/erp/juridico/cases/{}/honorarios/acordos/{old}/valor-anterior",
        s.case.id
    );
    let put = async |answer: &str| {
        app.put(&path)
            .acting_as(&s.admin)
            .json(json!({"previous_fee":answer}))
            .await
    };
    put("talvez").await.assert_invalid(&["previous_fee"]);
    put("soma").await.assert_redirect();
    assert_eq!(s.missing().await?, missing("sem_cobranca", 400_000));
    put("substitui").await.assert_status(404);
    let changed = query!("UPDATE case_fee_agreements SET amount_cents=1 WHERE id={old}")
        .update()
        .await;
    assert!(changed.is_err(), "the version itself never changes");
    Ok(())
}

#[laravel::test]
async fn old_months_belong_to_the_client_who_agreed_them(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let next = create!(Contact::factory() { firm_id: s.firm.id, contact_type: "client", name: "Nova cliente" }).await?;
    query!("UPDATE legal_cases SET contact_id={next.id} WHERE id={s.case.id}")
        .update()
        .await?;
    let rows = invoicing::agreed_fees(s.firm.id).await?.due.into_iter();
    let rows: Vec<_> = rows.filter(|row| row.legal_case_id == s.case.id).collect();
    assert_eq!(rows.len(), 3);
    for row in &rows {
        assert_eq!(row.client_id, s.client.id);
        assert!(row.notes[0].contains("não é mais o cliente"), "{:?}", row.notes);
    }
    let form = json!({"client_id":next.id,"fees":[s.month("2027-01")],"competence_month":"2027-03-01"});
    app.post(LIST).acting_as(&s.admin).json(form).await.assert_status(404);
    let draft = s.draft(&[&s.month("2027-01")]).await?;
    s.emit(draft).await?;
    Ok(())
}

/// Two instalments are left of a fixed fee that hours replaced. A draft takes the second one while a form is open.
#[laravel::test]
async fn an_old_form_does_not_plan_an_instalment_of_a_draft_again(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.fixed(&[("2027-03-20", 600_000), ("2027-03-25", 400_000)]).await?;
    s.agree("hora", 0, "2027-04-01").await?;
    let open = s.open().await?;
    let second = format!("parcela:{}", open[1]);
    s.draft(&[&second]).await?;
    let old_form = PlanInput {
        open_instalments: &open,
        instalments: planned(&[("2027-03-25", 400_000)]),
        ..s.plan(1)
    };
    assert!(s.save(old_form).await.is_err());
    assert_eq!(s.due().await?.len(), 1, "only the first one is left");
    Ok(())
}

#[laravel::test]
async fn an_instalment_keeps_the_number_that_the_client_read(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.fixed(&[("2027-03-20", 600_000), ("2027-08-20", 400_000)]).await?;
    s.draft(&[&s.due().await?[0].0]).await?;
    let open = s.open().await?;
    let again = PlanInput {
        open_instalments: &open,
        instalments: planned(&[("2027-03-10", 100_000), ("2027-09-20", 300_000)]),
        ..s.plan(1)
    };
    s.save(again).await?;
    let book = fee_billing::book(s.firm.id, s.case.id).await?;
    let mut parts: Vec<_> = book.instalments.iter().map(|part| (part.number, part.total)).collect();
    parts.sort_unstable();
    assert_eq!(
        parts,
        [(1, 2), (2, 3), (3, 3)],
        "the first is on a draft, and no number comes twice"
    );
    Ok(())
}
