//! Fee events and invoices are two ways to a receivable: one month or instalment takes only one of them (#519).
use super::agreed_fees::{Scene, codes, scene};
use super::*;
use crate::common::members::member_with_permissions;
use app::services::case_fees;

/// A contractual event of these cents, recognised on this day.
async fn event(s: &Scene, (day, amount_cents): (&str, i64), target: Option<&str>) -> laravel::Result<i64> {
    let event = case_fees::NewFeeEvent {
        case_id: s.case.id,
        agreement_id: None,
        kind: "contratual",
        amount_cents,
        recognition_on: day,
        fee_target: target,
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
    let to = "a_receber";
    case_fees::transition_event(firm, event, to, "2027-03-01", "Contrato", None, s.member, actor).await?;
    Ok(())
}

/// The months of the queue, each with its notes.
async fn noted(s: &Scene) -> laravel::Result<Vec<(String, Vec<String>)>> {
    let fees = invoicing::agreed_fees(s.firm.id).await?;
    let own = fees.due.into_iter().filter(|row| row.legal_case_id == s.case.id);
    Ok(own.map(|row| (row.fee, row.notes)).collect())
}

/// January's fee, dated 5 February and without an agreement: January goes, February stays.
#[laravel::test]
async fn an_event_takes_the_month_it_names_and_no_other(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let january = event(&s, ("2027-02-05", 150_000), Some("mes:2027-01")).await?;
    assert_eq!(s.due().await?.len(), 3, "a forecast charges nothing");
    receivable(&s, january).await?;
    assert_eq!(codes(&s.due().await?), [s.month("2027-02"), s.month("2027-03")]);

    // An invoice took February meanwhile, and a second event for January comes too late.
    let february = event(&s, ("2027-02-10", 150_000), Some("mes:2027-02")).await?;
    s.draft(&[&s.month("2027-02")]).await?;
    assert!(receivable(&s, february).await.is_err());
    assert!(event(&s, ("2027-02-10", 150_000), Some("mes:2027-01")).await.is_err());
    Ok(())
}

/// R$ 500,00 of January are charged by an event.
async fn part_of_january(s: &Scene) -> laravel::Result<i64> {
    s.retainer().await?;
    let small = event(s, ("2027-01-20", 50_000), Some("mes:2027-01")).await?;
    receivable(s, small).await?;
    Ok(small)
}

/// The invoice takes the other R$ 1.000,00, and the two never pass the price.
#[laravel::test]
async fn an_event_below_the_price_leaves_the_rest_to_bill(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    part_of_january(&s).await?;
    let months = noted(&s).await?;
    assert_eq!(months.len(), 3);
    let note = &months[0].1[0];
    assert!(
        note.contains("20/01/2027") && note.contains("R$ 500,00 já cobrados"),
        "{note}"
    );
    assert!(months[1].1.is_empty() && months[2].1.is_empty());
    let january = s.month("2027-01");
    assert_eq!(s.due().await?[0], (january.clone(), "100000".to_owned()));
    let more = event(&s, ("2027-02-10", 100_001), Some("mes:2027-01")).await;
    assert!(format!("{:?}", more.expect_err("refused")).contains("passa do que falta"));
    let draft = s.draft(&[&january]).await?;
    let (amount, left_out): (i64, i64) =
        query!("SELECT amount_cents,fee_subtracted_cents FROM invoice_items WHERE invoice_id={draft}")
            .select_one_as()
            .await?
            .expect("item");
    assert_eq!((amount, left_out), (100_000, 50_000));
    s.emit(draft).await?;
    assert_eq!((s.due().await?.len(), s.missing().await?), (2, vec![]));
    Ok(())
}

/// The event goes away after the invoice: nothing charges its R$ 500,00 any more, and nobody forgets them.
#[laravel::test]
async fn a_part_whose_event_is_cancelled_is_listed(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let small = part_of_january(&s).await?;
    let draft = s.draft(&[&s.month("2027-01")]).await?;
    s.emit(draft).await?;
    let (firm, actor, day, reason) = (s.firm.id, s.admin.id, "2027-03-10", Some("Engano"));
    case_fees::transition_event(firm, small, "cancelado", day, "Engano", reason, s.member, actor).await?;
    assert_eq!(
        s.missing().await?,
        [("abatimento_desfeito".to_owned(), "50000".to_owned())]
    );
    let again = event(&s, ("2027-03-10", 50_000), Some("mes:2027-01")).await?;
    receivable(&s, again).await?;
    assert_eq!(s.missing().await?, vec![]);
    Ok(())
}

/// An event that is charged while a draft has the whole month: the draft is not issued with too much.
#[laravel::test]
async fn an_instalment_is_billed_without_the_part_that_an_event_charged(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.fixed(&[("2027-03-20", 200_000)]).await?;
    let part = s.open().await?[0];
    let target = format!("parcela:{part}");
    let small = event(&s, ("2027-03-05", 50_000), Some(&target)).await?;
    let whole = s.draft(&[&target]).await?;
    assert!(receivable(&s, small).await.is_err(), "the draft has it");
    invoicing::delete_draft(s.firm.id, whole, s.admin.id).await?;
    receivable(&s, small).await?;
    assert_eq!(s.due().await?, [(target.clone(), "150000".to_owned())]);
    let removed = query!("UPDATE case_fee_instalments SET removed_at=now() WHERE id={part}")
        .update()
        .await;
    assert!(removed.is_err(), "a part of it is charged");
    let rest = s.draft(&[&target]).await?;
    s.emit(rest).await?;
    assert_eq!((s.due().await?, s.missing().await?), (vec![], vec![]));
    Ok(())
}

/// Events from before the question was asked have no answer.
#[laravel::test]
async fn an_old_event_takes_nothing_out_until_somebody_answers(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let old = event(&s, ("2027-02-05", 150_000), None).await?;
    receivable(&s, old).await?;
    s.retainer().await?;
    let months = noted(&s).await?;
    let has_note: Vec<bool> = months.iter().map(|(_, notes)| !notes.is_empty()).collect();
    assert_eq!(has_note, [true, true, false], "{months:?}");

    let path = format!("/erp/juridico/cases/{}/honorarios/eventos/{old}/referencia", s.case.id);
    let put = async |user: &User, target: &str| app.put(&path).acting_as(user).json(json!({"fee_target":target})).await;
    let reader = member_with_permissions(&s.firm, &["finance.view", "law.cases.view"]).await?;
    assert!([403, 404].contains(&put(&reader, "nenhum").await.status().as_u16()));
    for wrong in ["", "mes:2027-13", "mes:2026-12", "parcela:999999"] {
        put(&s.admin, wrong).await.assert_invalid(&["fee_target"]);
    }
    put(&s.admin, "mes:2027-01").await.assert_redirect();
    assert_eq!(
        noted(&s).await?,
        [(s.month("2027-02"), vec![]), (s.month("2027-03"), vec![])]
    );
    put(&s.admin, "mes:2027-01").await.assert_redirect();
    put(&s.admin, "nenhum").await.assert_redirect();
    assert!(noted(&s).await?.iter().all(|(_, notes)| notes.is_empty()));
    assert_eq!(s.due().await?.len(), 3);
    Ok(())
}

#[laravel::test]
async fn an_event_of_a_case_with_a_monthly_fee_must_say_what_it_is(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let page = format!("/erp/juridico/cases/{}/honorarios", s.case.id);
    let mut form = json!({"kind":"contratual","amount_brl":"1.500,00","recognition_on":"2027-02-05"});
    let post = async |form: &Value| {
        app.post(format!("{page}/eventos"))
            .acting_as(&s.admin)
            .json(form.clone())
            .await
    };
    post(&form).await.assert_invalid(&["fee_target"]);
    form["fee_target"] = json!("mes:2027-01");
    post(&form).await.assert_redirect();
    form["kind"] = json!("exito");
    form["fee_target"] = Value::Null;
    post(&form).await.assert_redirect();

    let shown = app.get(&page).acting_as(&s.admin).await.assert_ok().assert_inertia();
    assert_eq!(shown.prop("billing_plan.open_sources.0.target").unwrap(), "mes:2027-01");
    assert_eq!(shown.prop("events.0.event.fee_target").unwrap(), "Mês 01/2027");
    assert!(shown.prop("events.1.event.fee_target").unwrap().is_null());
    Ok(())
}

#[laravel::test]
async fn an_event_that_charges_an_instalment_takes_it_out(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.fixed(&[("2027-03-20", 600_000), ("2027-08-20", 400_000)]).await?;
    let first = s.open().await?[0];
    let paid = event(&s, ("2027-03-05", 600_000), Some(&format!("parcela:{first}"))).await?;
    receivable(&s, paid).await?;
    assert_eq!((s.due().await?, s.missing().await?), (vec![], vec![]));
    let removed = query!("UPDATE case_fee_instalments SET removed_at=now() WHERE id={first}")
        .update()
        .await;
    assert!(removed.is_err(), "an event charges it");
    app.travel_to("2027-08-01T15:00:00Z".parse::<Timestamp>()?);
    assert_eq!(s.due().await?.len(), 1);
    Ok(())
}
