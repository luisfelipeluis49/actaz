//! The titles page filtered by case, which the billing page's amounts open.

use super::*;
use crate::common::members::member_with_permissions;

const TITLES: &str = "/erp/financeiro/titulos";

/// An award of sucumbência on case B, owed by the other side.
async fn sucumbencia(books: &Books) -> laravel::Result<()> {
    let opposing = client_named(books.firm.id, "Parte Contrária").await?;
    let event = case_fees::create_event(
        books.firm.id,
        case_fees::NewFeeEvent {
            case_id: books.case_b,
            agreement_id: None,
            kind: "sucumbencia",
            amount_cents: 250_000,
            recognition_on: "2027-02-01",
            fee_target: Some("nenhum"),
            client_contact_id: None,
            opposing_contact_id: Some(opposing),
            responsible_membership_id: Some(books.member),
            evidence_reference: Some("Acórdão de teste"),
            membership_id: books.member,
            actor_id: books.admin.id,
        },
    )
    .await?;
    case_fees::transition_event(
        books.firm.id,
        event,
        "a_receber",
        "2099-01-01",
        "Liquidação de teste",
        None,
        books.member,
        books.admin.id,
    )
    .await?;
    Ok(())
}

async fn of_case(app: &Application, user: &User, case_id: i64) -> laravel::Result<Value> {
    page(app, user, &format!("{TITLES}?kind=receber&legal_case_id={case_id}")).await
}

/// The open amounts of the listed titles, and the names that owe them.
fn listed(props: &Value) -> (Vec<i64>, Vec<String>) {
    let rows = props["titles"].as_array().expect("titles");
    let mut open: Vec<i64> = rows.iter().map(|row| cents(&row["outstanding_cents"])).collect();
    open.sort_unstable();
    let owed_by = rows
        .iter()
        .filter_map(|row| row["contact_name"].as_str().map(str::to_owned))
        .collect();
    (open, owed_by)
}

/// Sucumbência is owed by the other side, and invoices and reimbursements span cases: all are the case's.
#[laravel::test]
async fn a_case_filter_lists_every_title_that_is_wholly_or_partly_the_cases(app: Application) -> laravel::Result<()> {
    let books = books().await?;
    sucumbencia(&books).await?;

    let b = of_case(&app, &books.admin, books.case_b).await?;
    let (open, owed_by) = listed(&b);
    // The reimbursement over A and B (R$ 150,00 open) and the award.
    assert_eq!(open, [15_000, 250_000]);
    assert!(owed_by.iter().any(|name| name == "Parte Contrária"));
    assert_eq!(b["case_label"], "Ação Beta");
    assert_eq!(b["filters"]["legal_case_id"], books.case_b);
    let c = of_case(&app, &books.admin, books.case_c).await?;
    // The invoice over A and C, whole.
    assert_eq!(listed(&c).0, [875_000]);
    assert_eq!(c["totals"]["open_cents"], "875000");
    let a = of_case(&app, &books.admin, books.case_a).await?;
    assert_eq!(listed(&a).0, [15_000, 875_000]);
    Ok(())
}

/// A hidden case answers exactly like an id that does not exist.
#[laravel::test]
async fn a_case_the_person_may_not_open_filters_to_nothing(app: Application) -> laravel::Result<()> {
    let books = books().await?;
    let supervised = user("supervisionado").await?;
    grant(books.firm.id, supervised.id, "finance.view").await?;
    grant(books.firm.id, supervised.id, "exportar.dados").await?;
    query!("UPDATE legal_cases SET confidentiality_level='confidencial' WHERE id={books.case_c}")
        .update()
        .await?;

    let without_filters = |mut props: Value| {
        props.as_object_mut().expect("props").remove("filters");
        props
    };
    let unknown = without_filters(of_case(&app, &supervised, 999_999).await?);
    assert_eq!(unknown["titles"], Value::Array(Vec::new()));
    assert_eq!(unknown["case_label"], Value::Null);
    assert_eq!(unknown["totals"]["open_cents"], "0");
    for hidden in [books.case_c, books.sealed] {
        assert_eq!(without_filters(of_case(&app, &supervised, hidden).await?), unknown);
        let url = format!("{TITLES}.csv?kind=receber&legal_case_id={hidden}");
        let response = app.get(url).acting_as(&supervised).await;
        response.assert_ok();
        assert_eq!(response.text().trim().lines().count(), 1);
    }
    let other = Firm::factory().create().await?;
    let outsider = member_with_permissions(&other, &["finance.view", "law.cases.view"]).await?;
    let foreign = of_case(&app, &outsider, books.case_a).await?;
    assert_eq!(foreign["titles"], Value::Array(Vec::new()));
    assert_eq!(foreign["case_label"], Value::Null);
    Ok(())
}

/// What `viewer` gets filtering by case A when case C, which shares an invoice with A, is out of reach:
/// only the reimbursement, in the list, the totals, the payments sent and the CSV.
async fn assert_only_the_reimbursement(app: &Application, books: &Books, viewer: &User) -> laravel::Result<()> {
    let filtered = of_case(app, viewer, books.case_a).await?;
    assert_eq!(listed(&filtered).0, [15_000]);
    assert_eq!(filtered["totals"]["open_cents"], "15000");
    assert_eq!(filtered["settlements"].as_array().expect("settlements").len(), 1);
    assert_eq!(
        reminded(&filtered),
        [filtered["titles"][0]["id"].as_i64().expect("title")]
    );
    let url = format!("{TITLES}.csv?kind=receber&legal_case_id={}", books.case_a);
    let response = app.get(url).acting_as(viewer).await;
    response.assert_ok();
    assert_eq!(response.text().trim().lines().count(), 2);
    Ok(())
}

/// A reminder a few days before the due date on every receivable.
async fn remind_all(books: &Books) -> laravel::Result<()> {
    let firm = books.firm.id;
    let ids = query!("SELECT id FROM finance_titles WHERE firm_id={firm} AND kind='receber'")
        .select_as::<(i64,)>()
        .await?;
    for (id,) in ids {
        let channels = ["email".to_owned()];
        finance_collection::save_reminders(firm, id, &[-3], &channels, "America/Sao_Paulo", books.admin.id).await?;
    }
    Ok(())
}

/// The titles whose reminders were sent to the page.
fn reminded(props: &Value) -> Vec<i64> {
    let rows = props["reminders"].as_array().expect("reminders");
    rows.iter()
        .map(|row| row["title_id"].as_i64().expect("title"))
        .collect()
}

/// A shared title's total, less the visible case's part, would be the hidden case's amount.
#[laravel::test]
async fn a_title_shared_with_a_hidden_case_is_left_out_of_a_case_filter(app: Application) -> laravel::Result<()> {
    let books = books().await?;
    let supervised = user("supervisionado").await?;
    grant(books.firm.id, supervised.id, "finance.view").await?;
    grant(books.firm.id, supervised.id, "exportar.dados").await?;
    remind_all(&books).await?;
    let whole = of_case(&app, &supervised, books.case_a).await?;
    assert_eq!(listed(&whole).0, [15_000, 875_000]);
    assert_eq!(reminded(&whole).len(), 2);

    query!("UPDATE legal_cases SET confidentiality_level='confidencial' WHERE id={books.case_c}")
        .update()
        .await?;
    assert_only_the_reimbursement(&app, &books, &supervised).await?;
    assert_eq!(
        listed(&of_case(&app, &books.admin, books.case_a).await?).0,
        [15_000, 875_000]
    );

    query!("UPDATE legal_cases SET confidentiality_level='normal' WHERE id={books.case_c}")
        .update()
        .await?;
    LegalCase::find_or_fail(books.case_c)
        .await?
        .seal(books.admin.id)
        .await?;
    assert_only_the_reimbursement(&app, &books, &supervised).await?;
    assert_eq!(
        listed(&of_case(&app, &books.admin, books.case_a).await?).0,
        [15_000, 875_000]
    );
    Ok(())
}

/// Only the case's titles are read: another one that cannot be decrypted does not reach the filtered page.
#[laravel::test]
async fn a_case_filter_reads_no_other_title(app: Application) -> laravel::Result<()> {
    let books = books().await?;
    let (firm, member) = (books.firm.id, books.member);
    let fees = category(firm, "honorarios_contratuais").await?;
    query!(
        "INSERT INTO finance_titles(firm_id,kind,category_id,description,issued_on,due_on,competence_month,amount_cents,created_by)
         VALUES({firm},'receber',{fees},'ilegível','2026-01-01','2099-01-01','2026-01-01',100,{member})"
    )
    .insert()
    .await?;
    assert_eq!(
        listed(&of_case(&app, &books.admin, 999_999).await?).0,
        Vec::<i64>::new()
    );
    assert_eq!(listed(&of_case(&app, &books.admin, books.case_b).await?).0, [15_000]);
    Ok(())
}
