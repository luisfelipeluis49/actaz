//! Clients' money in a closed month: it is refused on the day it moved, with the place to write the real day. Its titles
//! are in no month of the books.

use super::records::{case_of_a_client, costs};
use super::{Office, assert_closed, office};
use crate::common::finance::category;
use app::services::{case_expenses, client_funds, finance};
use laravel::testing::prelude::*;

const DAY: &str = "2027-06-15";
const NOW: &str = "2027-10-05";

impl Office {
    async fn received(&self, client: i64, day: &str) -> laravel::Result<i64> {
        let receipt = client_funds::NewReceipt {
            contact_id: client,
            legal_case_id: None,
            origin: "acordo",
            gross_cents: 80_000,
            cleared_on: day,
            description: "Acordo",
            account_id: self.bank,
            created_by: self.member,
            audit_user_id: self.admin.id,
        };
        client_funds::create_receipt(self.firm.id, receipt).await
    }

    async fn passed_on(&self, receipt: i64, day: &str) -> laravel::Result<i64> {
        let statement = client_funds::NewStatement {
            receipt_ids: &[receipt],
            fee_cents: 0,
            fee_for: None,
            authorization_id: None,
            expense_ids: &[],
            tax_cents: 0,
            tax_description: None,
            holding_account_id: self.bank,
            firm_account_id: self.bank,
            destination_account_id: self.bank,
            transferred_on: day,
            proof_reference: "TED 1",
            created_by: self.member,
            audit_user_id: self.admin.id,
        };
        client_funds::create_statement(self.firm.id, statement).await
    }

    fn undone_on<'a>(&self, day: &'a str) -> client_funds::NewReversal<'a> {
        client_funds::NewReversal {
            reversed_on: day,
            reason: "Conta errada",
            created_by: self.member,
            audit_user_id: self.admin.id,
        }
    }
}

fn assert_says_where(said: &str, note: &str) {
    let way_out = format!("Use uma data de um mês aberto e escreva a data real {note}, ou peça a um administrador");
    assert!(said.contains(&way_out), "{said}");
}

#[laravel::test]
async fn clients_money_is_dated_in_an_open_month(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let firm = office.firm.id;
    let (_, client) = case_of_a_client(&office).await?;
    let (waiting, passed) = (office.received(client, DAY).await?, office.received(client, DAY).await?);
    let statement = office.passed_on(passed, DAY).await?;
    office.close_june().await?;

    let said = assert_closed("receipt", "cleared_on", office.received(client, DAY).await);
    assert_says_where(&said, "na descrição");
    let said = assert_closed("statement", "transferred_on", office.passed_on(waiting, DAY).await);
    assert_says_where(&said, "na referência do comprovante");
    let undone = client_funds::reverse_statement(firm, statement, office.undone_on(DAY)).await;
    assert_says_where(&assert_closed("undone statement", "reversed_on", undone), "no motivo");
    let undone = client_funds::reverse_receipt(firm, waiting, office.undone_on(DAY)).await;
    assert_says_where(&assert_closed("undone receipt", "reversed_on", undone), "no motivo");

    // The way out of the message works for each of them.
    office.received(client, NOW).await?;
    client_funds::reverse_statement(firm, statement, office.undone_on(NOW)).await?;
    client_funds::reverse_receipt(firm, waiting, office.undone_on(NOW)).await?;
    office.passed_on(passed, NOW).await?;
    Ok(())
}

#[laravel::test]
async fn costs_that_the_opponent_pays_back_are_dated_in_an_open_month(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, bank, member, admin) = (office.firm.id, office.bank, office.member, office.admin.id);
    let (case, _) = case_of_a_client(&office).await?;
    let expense = case_expenses::create(firm, costs(&office, case, 9_000, DAY).await?).await?;
    office.close_june().await?;
    let june = office.books("2027-06").await?;
    let paid_back =
        async |day: &str| case_expenses::opponent_reimbursement(firm, expense, bank, 9_000, day, member, admin).await;
    assert_closed("opponent", "received_on", paid_back(DAY).await);
    paid_back(NOW).await?;
    assert_eq!(office.books("2027-06").await?, june);
    Ok(())
}

impl Office {
    /// Fees of June that belong to a lawyer or to a client, and only pass through the firm.
    async fn owed(&self) -> laravel::Result<i64> {
        let title = finance::NewTitle {
            kind: "pagar",
            category_id: category(self.firm.id, "sucumbencia_devida_advogado").await?,
            default_account_id: None,
            contact_id: None,
            legal_case_id: None,
            description: "Sucumbência",
            document_number: None,
            issued_on: DAY,
            due_on: "2027-12-31",
            competence_month: "2027-06-01",
            amount_cents: 70_000,
            installments: 1,
            created_by: self.member,
            audit_user_id: self.admin.id,
        };
        Ok(finance::create_titles(self.firm.id, title).await?[0])
    }
}

#[laravel::test]
async fn titles_of_clients_money_stay_free(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let (firm, admin) = (office.firm.id, office.admin.id);
    let title = office.owed().await?;
    office.close_june().await?;
    let june = office.books("2027-06").await?;
    finance::cancel_title(firm, title, "Valor errado", admin).await?;
    office.owed().await?;
    assert_eq!(office.books("2027-06").await?, june);
    Ok(())
}
