//! An instalment of a fixed fee respects a closed month as any other line of an invoice (ADR 0099).

use super::records::case_of_a_client;
use super::{ASK_ADMINISTRATOR, Office, assert_closed, emit, office};
use app::services::case_fees::{self, NewAgreement};
use app::services::fee_billing::{self, PlanInput, PlannedInstalment};
use app::services::invoicing::{self, FeeKey, NewDraft};
use laravel::db::query;
use laravel::testing::prelude::*;

/// Two instalments of R$ 1.000,00 on the first of June and of October, and the client who owes them.
async fn instalments(office: &Office) -> laravel::Result<(i64, Vec<i64>)> {
    let (firm, member, admin) = (office.firm.id, office.member, office.admin.id);
    let (case, client) = case_of_a_client(office).await?;
    let agreement = NewAgreement {
        case_id: case,
        client_contact_id: Some(client),
        fee_kind: "contratual_fixo",
        amount_cents: Some(200_000),
        success_bps: None,
        minimum_cents: None,
        hourly_config_id: None,
        contract_reference: None,
        contract_reference_date: None,
        contract_filed_on: None,
        retention_clause: None,
        effective_on: "2027-01-01",
        previous_fee: case_fees::PreviousFee {
            adds: None,
            replaced: &[],
        },
        membership_id: member,
        actor_id: admin,
    };
    case_fees::create_agreement(firm, agreement).await?;
    plan(office, case).await?;
    let book = fee_billing::book(firm, case).await?;
    Ok((client, book.instalments.iter().map(|part| part.id).collect()))
}

async fn plan(office: &Office, case_id: i64) -> laravel::Result<()> {
    let parts = ["2027-06-01", "2027-10-01"].map(|due_on| PlannedInstalment {
        due_on,
        amount_cents: 100_000,
    });
    let plan = PlanInput {
        case_id,
        revision: 0,
        first_month: None,
        last_month: None,
        pauses: Vec::new(),
        open_instalments: &[],
        instalments: parts.into(),
        given_up: &[],
        given_up_rests: &[],
        charged_before_cents: 0,
        membership_id: office.member,
        actor_id: office.admin.id,
    };
    fee_billing::save_plan(office.firm.id, plan).await
}

async fn draft(office: &Office, (client_id, part): (i64, i64), month: &str) -> laravel::Result<i64> {
    let fee = FeeKey::parse(&format!("parcela:{part}")).expect("an instalment");
    let draft = NewDraft {
        client_id,
        time_entry_ids: &[],
        case_expense_ids: &[],
        fees: &[fee],
        competence_month: month,
        public_body_payer: false,
        client_is_company: None,
        client_is_simples_nacional: None,
        free_text: None,
        created_by: office.admin.id,
    };
    invoicing::create_draft_from(office.firm.id, draft).await
}

async fn title_of(invoice: i64) -> laravel::Result<i64> {
    let title = query!("SELECT receivable_title_id FROM invoices WHERE id={invoice}");
    Ok(title.scalar::<i64>().await?.expect("a title"))
}

#[laravel::test]
async fn an_instalment_is_issued_paid_and_cancelled_only_in_an_open_month(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, admin) = (office.firm.id, office.admin.id);
    let (client, parts) = instalments(&office).await?;
    let issued = draft(&office, (client, parts[0]), "2027-06-01").await?;
    emit(&office, issued, "2027-06-10").await?;
    let waiting = draft(&office, (client, parts[1]), "2027-06-01").await?;
    office.close_june().await?;
    let june = office.books("2027-06").await?;

    let late = emit(&office, waiting, "2027-10-05").await;
    assert_closed("fee of June", "issued_on", late);
    let title = title_of(issued).await?;
    assert_closed(
        "payment in June",
        "paid_on",
        office.pay(title, 100_000, 0, "2027-06-20").await,
    );
    let cancelled = invoicing::cancel(firm, issued, "Erro na fatura", admin).await;
    let said = assert_closed("cancelled invoice", "reason", cancelled);
    assert_eq!(said, ASK_ADMINISTRATOR);

    // In the open month the same instalment goes through.
    invoicing::delete_draft(firm, waiting, admin).await?;
    let october = draft(&office, (client, parts[1]), "2027-10-01").await?;
    emit(&office, october, "2027-10-05").await?;
    office.pay(title_of(october).await?, 100_000, 0, "2027-10-06").await?;
    office.pay(title, 100_000, 0, "2027-10-06").await?;
    assert_eq!(office.books("2027-06").await?, june);
    Ok(())
}
