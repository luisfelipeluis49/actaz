//! Entries and titles that ActaZ books from another record of a closed month: a case expense, a fee event.

use super::{ASK_ADMINISTRATOR, Office, assert_closed, office};
use crate::common::finance::category;
use app::models::{Contact, LegalCase};
use app::services::{case_expenses, case_fees};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;

const DAY: &str = "2027-06-15";
const NOW: &str = "2027-10-05";

/// A case and its client.
pub(super) async fn case_of_a_client(office: &Office) -> laravel::Result<(i64, i64)> {
    let firm_id = office.firm.id;
    let client =
        create!(Contact::factory() { firm_id, contact_type: "client", status: "active", name: "Cliente do caso" })
            .await?;
    let case = create!(LegalCase::factory() { firm_id, contact_id: Some(client.id), title: "Caso de junho" }).await?;
    Ok((case.id, client.id))
}

/// Court costs of June, paid from the account of the firm on `paid_on`.
pub(super) async fn costs(
    office: &Office,
    case: i64,
    cents: i64,
    paid_on: &'static str,
) -> laravel::Result<case_expenses::NewExpense<'static>> {
    Ok(case_expenses::NewExpense {
        legal_case_id: case,
        incurred_on: DAY,
        amount_cents: cents,
        category_id: category(office.firm.id, "custas_adiantadas").await?,
        description: "Custas",
        supplier: None,
        reimbursable: true,
        funding_state: "adiantada_escritorio_pendente",
        paid_on: Some(paid_on),
        payment_account_id: Some(office.bank),
        created_by: office.member,
        audit_user_id: office.admin.id,
    })
}

/// Day, month and corrected month of the entries, oldest first.
async fn entries(office: &Office) -> laravel::Result<Vec<(String, String, Option<String>)>> {
    query!("SELECT occurred_on::text,competence_month::text,corrects_month::text FROM finance_entries WHERE firm_id={office.firm.id} ORDER BY id")
        .select_as::<(String, String, Option<String>)>()
        .await
}

fn booked(day: &str, month: &str, corrects: Option<&str>) -> (String, String, Option<String>) {
    (day.to_owned(), month.to_owned(), corrects.map(str::to_owned))
}

#[laravel::test]
async fn a_case_expense_of_a_closed_month_is_corrected_in_the_open_one(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, member, admin) = (office.firm.id, office.member, office.admin.id);
    let (case, _) = case_of_a_client(&office).await?;
    let expense = case_expenses::create(firm, costs(&office, case, 9_000, DAY).await?).await?;
    office.close_june().await?;
    let june = office.books("2027-06").await?;
    let before = entries(&office).await?;

    let edited = case_expenses::update(firm, expense, costs(&office, case, 8_000, DAY).await?).await;
    assert_closed("edited expense", "paid_on", edited);
    let late = case_expenses::create(firm, costs(&office, case, 100, DAY).await?).await;
    assert_closed("new expense", "paid_on", late);
    assert_eq!(entries(&office).await?, before);

    case_expenses::cancel(firm, expense, "Lançada em dobro", member, admin).await?;
    let paid_later = case_expenses::create(firm, costs(&office, case, 700, NOW).await?).await?;
    assert!(paid_later > expense);
    assert_eq!(
        entries(&office).await?[before.len()..],
        [
            booked("2027-10-10", "2027-10-01", Some("2027-06-01")),
            booked(NOW, "2027-10-01", Some("2027-06-01")),
        ],
        "the cancellation today, and the costs of June that were paid in October"
    );
    assert_eq!(office.books("2027-06").await?, june);
    Ok(())
}

fn contract_fees(case_id: i64, membership_id: i64, actor_id: i64) -> case_fees::NewFeeEvent<'static> {
    case_fees::NewFeeEvent {
        case_id,
        agreement_id: None,
        kind: "contratual",
        amount_cents: 50_000,
        recognition_on: DAY,
        fee_target: None,
        client_contact_id: None,
        opposing_contact_id: None,
        responsible_membership_id: None,
        evidence_reference: Some("Contrato 12"),
        membership_id,
        actor_id,
    }
}

#[laravel::test]
async fn the_fees_of_an_event_of_a_closed_month_belong_to_the_open_one(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, member, admin) = (office.firm.id, office.member, office.admin.id);
    let event = contract_fees(case_of_a_client(&office).await?.0, member, admin);
    let event = case_fees::create_event(firm, event).await?;
    office.close_june().await?;
    let june = office.books("2027-06").await?;
    let title = case_fees::transition_event(firm, event, "a_receber", DAY, "Contrato 12", None, member, admin).await?;
    let title = title.expect("the title of the fees");
    let row = query!(
        "SELECT competence_month::text,corrects_month::text FROM finance_titles WHERE firm_id={firm} AND id={title}"
    )
    .select_one_as::<(String, Option<String>)>()
    .await?;
    assert_eq!(row, Some(("2027-10-01".to_owned(), Some("2027-06-01".to_owned()))));
    assert_eq!(office.books("2027-06").await?, june);
    assert_eq!(office.books("2027-10").await?.0, "50000");
    Ok(())
}

/// The fees of a closed month are not taken back from the event either.
#[laravel::test]
async fn an_event_with_fees_of_a_closed_month_is_not_cancelled(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, member, admin) = (office.firm.id, office.member, office.admin.id);
    let event = case_fees::create_event(firm, contract_fees(case_of_a_client(&office).await?.0, member, admin)).await?;
    let move_to = async |stage: &str, reason: Option<&str>| {
        case_fees::transition_event(firm, event, stage, DAY, "Contrato 12", reason, member, admin).await
    };
    move_to("a_receber", None).await?;
    office.close_june().await?;
    let june = office.books("2027-06").await?;
    let cancelled = move_to("cancelado", Some("Contrato desfeito")).await;
    assert_eq!(assert_closed("cancelled event", "reason", cancelled), ASK_ADMINISTRATOR);
    assert_eq!(office.books("2027-06").await?, june);
    Ok(())
}
