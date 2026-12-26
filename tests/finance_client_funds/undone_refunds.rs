//! A refund of the other party that is undone after a statement paid the rest of the expense from the client's money
//! (#519, ADR 0099).
use super::expenses::{partially_reimbursed_expense, reverse, statement_for};
use super::*;
use app::services::case_expenses::ShownDifference;

struct Paid {
    firm: i64,
    admin: User,
    member: i64,
    client: i64,
    expense: i64,
    statement: i64,
}

impl Paid {
    /// R$ 60,00 of R$ 100,00 on a statement, after a refund of R$ 40,00 that is undone.
    async fn new() -> laravel::Result<Self> {
        let paid = Self::with_a_refund().await?;
        assert_eq!(paid.listed().await?, [], "nothing is owed while the refund stands");
        let refund =
            query!("SELECT firm_entry_id FROM case_expense_opponent_reimbursements WHERE expense_id={paid.expense}");
        let refund = refund.scalar::<i64>().await?.expect("refund");
        let (member, admin) = (paid.member, paid.admin.id);
        finance::reverse_entry(paid.firm, refund, "Pago por engano", member, admin, "2027-05-20").await?;
        Ok(paid)
    }

    async fn with_a_refund() -> laravel::Result<Self> {
        let (firm, admin, member) = setup().await?;
        let firm = firm.id;
        let client = client(firm, "Cliente do repasse").await?;
        let case = create!(LegalCase::factory() { firm_id: firm, contact_id: Some(client) }).await?;
        let expense = partially_reimbursed_expense(firm, &admin, member, case.id).await?;
        let holding = account(firm, &admin, "transitoria_terceiros", "Custódia").await?;
        let office = account(firm, &admin, "banco", "Sociedade").await?;
        let (case, day) = (Some(case.id), "2027-05-10");
        let money = receipt(firm, &admin, member, client, holding, case, day, 10_000).await?;
        let (accounts, day) = ((holding, office), "2027-05-18");
        let statement = statement_for(firm, &admin, member, accounts, &[money], &[expense], day, "TRF-1").await?;
        Ok(Self {
            firm,
            admin,
            member,
            client,
            expense,
            statement,
        })
    }

    fn shown(&self, amount_cents: i64) -> ShownDifference {
        ShownDifference {
            firm_id: self.firm,
            expense_id: self.expense,
            amount_cents,
            membership_id: self.member,
            actor_id: self.admin.id,
        }
    }

    /// (what is missing, client, cents) of the expense in "Falta algo para faturar".
    async fn listed(&self) -> laravel::Result<Vec<(String, Option<i64>, String)>> {
        let rows = invoicing::blocked(self.firm).await?.into_iter();
        let own = rows.filter(|row| row.kind == "despesa" && row.id == self.expense);
        Ok(own.map(|row| (row.missing, row.client_id, row.amount_cents)).collect())
    }

    /// What the queue offers of it for an invoice.
    async fn queued(&self) -> laravel::Result<Vec<String>> {
        let rows = invoicing::expense_queue(self.firm).await?.into_iter();
        let own = rows.filter(|row| row.expense_id == self.expense);
        Ok(own.map(|row| row.amount_cents).collect())
    }

    async fn reverse_statement(&self) -> laravel::Result<()> {
        let reason = "Corrigir repasse";
        reverse(
            self.firm,
            &self.admin,
            self.member,
            self.statement,
            "2027-05-21",
            reason,
        )
        .await
    }
}

#[laravel::test]
async fn the_difference_is_listed_and_charged_to_the_client_of_the_statement(_: Application) -> laravel::Result<()> {
    let paid = Paid::new().await?;
    let owed = ("reembolso_desfeito".to_owned(), Some(paid.client), "4000".to_owned());
    assert_eq!(paid.listed().await?, [owed]);

    let title = case_expenses::bill_difference(&paid.shown(4_000), "2027-06-10").await?;

    let charged = query!(
        "SELECT t.amount_cents,l.contact_id FROM finance_titles t
         JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id WHERE t.id={title}"
    );
    let charged = charged.select_one_as::<(i64, i64)>().await?;
    assert_eq!(charged, Some((4_000, paid.client)));
    assert_eq!(paid.listed().await?, []);
    // The statement goes, the receivable of the difference stays: only the rest waits.
    paid.reverse_statement().await?;
    assert_eq!(
        (paid.queued().await?, paid.listed().await?),
        (vec!["6000".to_owned()], vec![])
    );
    Ok(())
}

#[laravel::test]
async fn a_reversed_statement_leaves_the_whole_expense_and_no_difference(_: Application) -> laravel::Result<()> {
    let paid = Paid::new().await?;
    paid.reverse_statement().await?;
    assert_eq!(
        (paid.queued().await?, paid.listed().await?),
        (vec!["10000".to_owned()], vec![])
    );
    let late = case_expenses::bill_difference(&paid.shown(4_000), "2027-06-10").await;
    assert!(late.is_err(), "the page was older than the reversal");
    Ok(())
}

#[laravel::test]
async fn a_refund_recorded_again_pays_the_difference_and_not_the_client(_: Application) -> laravel::Result<()> {
    let paid = Paid::new().await?;
    let bank = account(paid.firm, &paid.admin, "banco", "Outra conta").await?;
    let (member, admin) = (paid.member, paid.admin.id);
    case_expenses::opponent_reimbursement(paid.firm, paid.expense, bank, 5_000, "2027-05-22", member, admin).await?;

    assert_eq!(paid.listed().await?, []);
    let parts = query!(
        "SELECT sum(firm_cents)::bigint,sum(client_cents)::bigint FROM case_expense_opponent_reimbursements op
         WHERE op.expense_id={paid.expense} AND NOT EXISTS(SELECT 1 FROM finance_entries rev
           WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)"
    );
    let parts = parts.select_one_as::<(i64, i64)>().await?;
    assert_eq!(
        parts,
        Some((4_000, 1_000)),
        "what is above the difference is the client's"
    );
    Ok(())
}
