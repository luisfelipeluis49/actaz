//! A fixed fee that ends, begins again or passes to another client, a case that was closed for some months, and hours
//! that a monthly fee replaces (#519, ADR 0099). The numbers are those of the review of #540.
use super::agreed_fees::{LIST, Scene, codes, planned, scene};
use super::*;
use app::services::fee_billing::{self, PlanInput};

pub(super) fn travel(app: &Application, day: &str) -> laravel::Result<()> {
    app.travel_to(format!("{day}T15:00:00Z").parse::<Timestamp>()?);
    Ok(())
}

/// Equal instalments of R$ 1.000,00 on the tenth of the first months of 2027.
pub(super) async fn thousands(s: &Scene, count: usize) -> laravel::Result<()> {
    let days: Vec<String> = (1..=count).map(|month| format!("2027-{month:02}-10")).collect();
    let parts: Vec<(&str, i64)> = days.iter().map(|day| (day.as_str(), 100_000)).collect();
    s.fixed(&parts).await
}

/// Issues the first `count` lines of the queue.
pub(super) async fn bill(s: &Scene, count: usize) -> laravel::Result<()> {
    let due = s.due().await?;
    let draft = s.draft(&codes(&due[..count])).await?;
    s.emit(draft).await?;
    Ok(())
}

/// A has 12 of R$ 1.000,00, three of them billed. The case passes to B, who agrees R$ 5.000,00.
#[laravel::test]
async fn instalments_stay_with_the_client_who_agreed_them(app: Application) -> laravel::Result<()> {
    let mut s = scene(&app).await?;
    thousands(&s, 12).await?;
    bill(&s, 3).await?;
    let next = create!(Contact::factory() { firm_id: s.firm.id, contact_type: "client", name: "Cliente B" }).await?;
    query!("UPDATE legal_cases SET contact_id={next.id} WHERE id={s.case.id}")
        .update()
        .await?;
    let first = std::mem::replace(&mut s.client, next);
    travel(&app, "2027-06-20")?;
    s.agree("contratual_fixo", 500_000, "2027-06-15").await?;
    let own = PlanInput {
        instalments: planned(&[("2027-06-30", 500_000)]),
        ..s.plan(1)
    };
    s.save(own).await?;

    let rows = invoicing::agreed_fees(s.firm.id).await?.due.into_iter();
    let rows: Vec<_> = rows
        .filter(|row| row.legal_case_id == s.case.id)
        .map(|row| (row.client_id, row.amount_cents))
        .collect();
    let old = (first.id, "100000".to_owned());
    assert_eq!(
        rows,
        [old.clone(), old.clone(), old, (s.client.id, "500000".to_owned())]
    );

    // Nobody bills B for an instalment of A.
    let fee = s.due().await?[0].0.clone();
    let form = json!({"client_id":s.client.id,"fees":[fee],"competence_month":"2027-06-01"});
    app.post(LIST).acting_as(&s.admin).json(form).await.assert_status(404);
    Ok(())
}

/// R$ 12.000,00 with R$ 10.000,00 typed as charged, then hours, then a new fixed fee of R$ 6.000,00.
#[laravel::test]
async fn what_was_typed_as_charged_ends_with_its_fee(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.agree("contratual_fixo", 1_200_000, "2027-01-01").await?;
    let typed = PlanInput {
        charged_before_cents: 1_000_000,
        instalments: planned(&[("2027-03-20", 200_000)]),
        ..s.plan(0)
    };
    s.save(typed).await?;
    bill(&s, 1).await?;
    s.agree("hora", 0, "2027-04-01").await?;
    travel(&app, "2027-06-10")?;
    s.agree("contratual_fixo", 600_000, "2027-06-01").await?;
    assert_eq!(s.missing().await?, [("sem_cobranca".to_owned(), "600000".to_owned())]);
    let page = app.get(format!("/erp/juridico/cases/{}/honorarios", s.case.id));
    let page = page.acting_as(&s.admin).await.assert_ok().assert_inertia();
    assert_eq!(page.prop("billing_plan.charged_before_cents").unwrap(), "0");
    let new = PlanInput {
        instalments: planned(&[("2027-06-20", 600_000)]),
        ..s.plan(1)
    };
    s.save(new).await?;
    assert_eq!(s.due().await?[0].1, "600000");
    Ok(())
}

/// 6 of R$ 1.000,00 from 10/01, three billed; hours from 15/06; a new fixed fee of R$ 6.000,00 from 01/09.
#[laravel::test]
async fn a_new_plan_leaves_the_owed_instalments_of_the_old_fee(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    thousands(&s, 6).await?;
    bill(&s, 3).await?;
    travel(&app, "2027-09-10")?;
    s.agree("hora", 0, "2027-06-15").await?;
    let owed = s.due().await?;
    assert_eq!(owed.len(), 3, "April to June");
    s.agree("contratual_fixo", 600_000, "2027-09-01").await?;
    assert_eq!(s.open().await?, Vec::<i64>::new(), "the form does not replace them");
    let plan = |revision, given_up| PlanInput {
        instalments: planned(&[("2027-09-20", 600_000)]),
        given_up,
        ..s.plan(revision)
    };
    s.save(plan(1, &[])).await?;
    let due = s.due().await?;
    assert_eq!(due[..3], owed);
    assert_eq!((due.len(), due[3].1.as_str()), (4, "600000"));
    assert_eq!(s.missing().await?, vec![]);

    // The firm gives April up, and can only do it with what is of an earlier fee.
    let id = |fee: &(String, String)| fee.0.trim_start_matches("parcela:").parse::<i64>().expect("id");
    let (april, new) = (id(&owed[0]), id(&due[3]));
    let (open, wrong, right) = ([new], [new], [april]);
    let again = |given_up| PlanInput {
        open_instalments: &open,
        ..plan(2, given_up)
    };
    assert!(s.save(again(&wrong)).await.is_err());
    s.save(again(&right)).await?;
    assert_eq!(s.due().await?[..2], owed[1..]);
    Ok(())
}

/// Closed on 10/03 and opened again on 05/10.
#[laravel::test]
async fn a_reopened_case_does_not_offer_the_months_in_between_as_ticked(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let id = s.case.id;
    query!("UPDATE legal_cases SET status='closed',closed_on='2027-03-10' WHERE id={id}")
        .update()
        .await?;
    travel(&app, "2027-10-20")?;
    assert_eq!(s.due().await?.len(), 3, "January to March");
    query!("UPDATE legal_cases SET status='active',closed_on=NULL WHERE id={id}")
        .update()
        .await?;
    // The database wrote its own day; the clock of the test is another one.
    let written = query!("UPDATE legal_case_reopenings SET reopened_on='2027-10-05' WHERE legal_case_id={id}")
        .update()
        .await?;
    assert_eq!(written, 1);
    let rows = invoicing::agreed_fees(s.firm.id).await?.due.into_iter();
    let rows: Vec<_> = rows.filter(|row| row.legal_case_id == id).collect();
    let noted: Vec<bool> = rows.iter().map(|row| !row.notes.is_empty()).collect();
    assert_eq!(noted, [false, false, false, true, true, true, true, true, true, false]);
    assert!(rows[3].notes[0].contains("de 04/2027 a 09/2027"), "{:?}", rows[3].notes);
    // Whoever worked in May can bill it.
    s.draft(&[&s.month("2027-05")]).await?;
    Ok(())
}

/// Hours first and a monthly fee later: both can be meant.
#[laravel::test]
async fn a_monthly_fee_after_hours_asks_about_the_hours(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.agree_as("hora", 0, "2027-01-01", None).await?;
    let page = format!("/erp/juridico/cases/{}/honorarios/acordos", s.case.id);
    let mut form = json!({"fee_kind":"contratual_mensal","amount_brl":"2.000,00","effective_on":"2027-03-01"});
    let post = async |form: &Value| app.post(&page).acting_as(&s.admin).json(form.clone()).await;
    post(&form).await.assert_invalid(&["previous_fee"]);
    form["previous_fee"] = json!("soma");
    post(&form).await.assert_redirect();
    let book = fee_billing::book(s.firm.id, s.case.id).await?;
    let march = "2027-03-10".parse().expect("day");
    assert!(!book.covers_hours(march), "the hours are still paid on top");
    // A new price for hours only replaces the old one.
    let hours = s.agree_as("hora", 0, "2027-04-01", None).await;
    assert!(hours.is_err(), "now there is a monthly fee before it");
    Ok(())
}

/// R$ 80,00 of costs, of which the other party had paid back R$ 30,00 when the draft was made. Then that payment is
/// undone, and the expense has more to charge than its item.
async fn undone_refund(s: &Scene, bank: i64) -> laravel::Result<i64> {
    let (firm, member, admin) = (s.firm.id, s.member, s.admin.id);
    let expense = reimbursable_expense(firm, admin, s.case.id, 8_000).await?;
    add_expense_receipt(firm, expense).await?;
    case_expenses::opponent_reimbursement(firm, expense, bank, 3_000, "2027-02-12", member, admin).await?;
    let draft = crate::common::finance::invoice_draft_with_expenses(firm, admin, s.client.id, &[expense]).await?;
    let entry = query!("SELECT firm_entry_id FROM case_expense_opponent_reimbursements WHERE expense_id={expense}")
        .scalar::<i64>()
        .await?
        .expect("entry");
    finance::reverse_entry(firm, entry, "Pago por engano", member, admin, "2027-03-01").await?;
    Ok(draft)
}

/// The invoice writes the number of a case again only when it changed, because the database checks the amount of the
/// expense at every write.
#[laravel::test]
async fn an_expense_that_changed_after_the_draft_does_not_end_in_a_database_error(
    app: Application,
) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let s = scene(&app).await?;
    let bank = finance::NewAccount {
        kind: "banco",
        name: "Conta das custas",
        bank_code: None,
        branch: None,
        account_number: None,
        opening_balance_cents: 0,
        opened_on: "2027-01-01",
        audit_user_id: s.admin.id,
    };
    let bank = finance::create_account(s.firm.id, bank).await?;
    let same = undone_refund(&s, bank).await?;
    s.emit(same).await?;

    let renamed = undone_refund(&s, bank).await?;
    query!("UPDATE legal_cases SET case_number='1000001-02.2027.8.26.0100' WHERE id={s.case.id}")
        .update()
        .await?;
    let error = format!("{:?}", s.emit(renamed).await.expect_err("refused"));
    assert!(error.contains("mudou depois deste rascunho"), "{error}");
    Ok(())
}
