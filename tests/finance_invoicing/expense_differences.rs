//! A refund of the other party that is undone after the client was charged for the rest (#519, ADR 0099).
use super::agreed_fees::{LIST, Scene, scene};
use super::*;
use crate::common::finance::{category, invoice_draft_with_expenses};
use crate::common::members::member_with_permissions;
use crate::common::second_connection::{commit, hold, own_pid, second, until_it_waits};
use app::services::case_expenses::ShownDifference;

struct Costs {
    s: Scene,
    bank: i64,
    expense: i64,
}

impl Costs {
    async fn new(app: &Application) -> laravel::Result<Self> {
        let s = scene(app).await?;
        let bank = bank_account(s.firm.id, s.admin.id).await?;
        let expense = reimbursable_expense(s.firm.id, s.admin.id, s.case.id, 8_000).await?;
        add_expense_receipt(s.firm.id, expense).await?;
        Ok(Self { s, bank, expense })
    }

    /// The other party pays; the entry of the money.
    async fn refund(&self, cents: i64) -> laravel::Result<i64> {
        let (firm, member, admin) = (self.s.firm.id, self.s.member, self.s.admin.id);
        case_expenses::opponent_reimbursement(firm, self.expense, self.bank, cents, "2027-02-12", member, admin).await
    }

    async fn undo(&self, entry: i64) -> laravel::Result<()> {
        let (firm, member, admin) = (self.s.firm.id, self.s.member, self.s.admin.id);
        finance::reverse_entry(firm, entry, "Pago por engano", member, admin, "2027-03-01").await?;
        Ok(())
    }

    async fn draft(&self) -> laravel::Result<i64> {
        invoice_draft_with_expenses(self.s.firm.id, self.s.admin.id, self.s.client.id, &[self.expense]).await
    }

    async fn emit(&self, draft: i64) -> laravel::Result<String> {
        let fees = category(self.s.firm.id, "honorarios_contratuais").await?;
        invoicing::emit(self.s.firm.id, draft, fees, "2027-03-31", "2027-03-10", self.s.admin.id).await
    }

    /// R$ 50,00 on an issued invoice, after a refund of R$ 30,00 that is undone.
    async fn undone_after_the_issue(&self) -> laravel::Result<i64> {
        let entry = self.refund(3_000).await?;
        let invoice = self.draft().await?;
        self.emit(invoice).await?;
        self.undo(entry).await?;
        Ok(invoice)
    }

    fn shown(&self, amount_cents: i64) -> ShownDifference {
        ShownDifference {
            firm_id: self.s.firm.id,
            expense_id: self.expense,
            amount_cents,
            membership_id: self.s.member,
            actor_id: self.s.admin.id,
        }
    }

    async fn bill(&self, amount_cents: i64) -> laravel::Result<i64> {
        case_expenses::bill_difference(&self.shown(amount_cents), "2027-04-10").await
    }

    /// (what is missing, cents) of the expense in "Falta algo para faturar".
    async fn listed(&self) -> laravel::Result<Vec<(String, String)>> {
        let rows = invoicing::blocked(self.s.firm.id).await?.into_iter();
        let own = rows.filter(|row| row.kind == "despesa" && row.id == self.expense);
        Ok(own.map(|row| (row.missing, row.amount_cents)).collect())
    }

    /// What the queue offers of it.
    async fn queued(&self) -> laravel::Result<Vec<String>> {
        let rows = invoicing::expense_queue(self.s.firm.id).await?.into_iter();
        let own = rows.filter(|row| row.expense_id == self.expense);
        Ok(own.map(|row| row.amount_cents).collect())
    }

    /// All that clients are asked for this expense, with every receivable that is not cancelled.
    async fn charged(&self) -> laravel::Result<i64> {
        let firm = self.s.firm.id;
        let cents = query!(
            "SELECT COALESCE(sum(t.amount_cents),0)::bigint FROM finance_titles t
             JOIN finance_categories c ON c.firm_id=t.firm_id AND c.id=t.category_id
             WHERE t.firm_id={firm} AND c.code='reembolso_despesas' AND t.status<>'cancelado'
               AND (t.id IN (SELECT title_id FROM case_expense_title_links WHERE expense_id={self.expense} AND active)
                 OR t.id IN (SELECT title_id FROM case_expense_differences WHERE expense_id={self.expense}))"
        );
        Ok(cents.scalar::<i64>().await?.expect("sum"))
    }

    async fn status(&self) -> laravel::Result<String> {
        let status = query!("SELECT status FROM case_expenses WHERE id={self.expense}");
        Ok(status.scalar::<String>().await?.expect("status"))
    }
}

fn owed(cents: i64) -> Vec<(String, String)> {
    vec![("reembolso_desfeito".to_owned(), cents.to_string())]
}

#[laravel::test]
async fn a_draft_with_the_old_amount_is_refused_until_it_is_refreshed(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    let entry = c.refund(3_000).await?;
    let draft = c.draft().await?;
    c.undo(entry).await?;
    let error = format!("{:?}", c.emit(draft).await.expect_err("refused"));
    assert!(
        error.contains("O valor a reembolsar da despesa mudou; atualize o rascunho"),
        "{error}"
    );
    let item = query!("SELECT id FROM invoice_items WHERE invoice_id={draft}")
        .scalar::<i64>()
        .await?;
    invoicing::refresh_case_expense_item(c.s.firm.id, draft, item.expect("item"), c.s.admin.id).await?;
    c.emit(draft).await?;
    assert_eq!((c.charged().await?, c.listed().await?), (8_000, vec![]));
    Ok(())
}

#[laravel::test]
async fn the_difference_of_an_issued_invoice_is_listed_until_it_is_billed(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    c.undone_after_the_issue().await?;
    assert_eq!(c.listed().await?, owed(3_000));
    let waiting = case_expenses::unbilled_reimbursable_by_case(c.s.firm.id).await?;
    assert!(waiting.contains(&(c.s.case.id, 3_000)), "{waiting:?}");

    let path = format!("/erp/financeiro/despesas/{}/diferenca", c.expense);
    let post = async |form: Value| app.post(&path).acting_as(&c.s.admin).json(form).await;
    post(json!({"amount_cents":"3000","due_on":""}))
        .await
        .assert_invalid(&["due_on"]);
    // The page was older than the undone refund, or somebody typed another amount.
    let more = json!({"amount_cents":"8000","due_on":"2027-04-10"});
    post(more).await.assert_invalid(&["amount_cents"]);
    let form = json!({"amount_cents":"3000","due_on":"2027-04-10"});
    post(form.clone()).await.assert_redirect_to(LIST);
    post(form).await.assert_invalid(&["amount_cents"]);
    assert_eq!((c.charged().await?, c.listed().await?), (8_000, vec![]));
    let (client, case) = (c.s.client.id, c.s.case.id);
    let link = query!(
        "SELECT l.contact_id,l.legal_case_id FROM case_expense_differences d
         JOIN finance_title_links l ON l.firm_id=d.firm_id AND l.title_id=d.title_id WHERE d.expense_id={c.expense}"
    );
    assert_eq!(link.select_one_as::<(i64, i64)>().await?, Some((client, case)));
    Ok(())
}

#[laravel::test]
async fn one_difference_has_one_answer(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    c.undone_after_the_issue().await?;
    let given_up = c.shown(3_000);
    let give_up = case_expenses::give_up_difference(&given_up);
    let (first, second, third) = tokio::join!(c.bill(3_000), c.bill(3_000), give_up);
    let done = [first.is_ok(), second.is_ok(), third.is_ok()];
    assert_eq!(done.iter().filter(|done| **done).count(), 1, "{done:?}");
    let rows = query!("SELECT count(*) FROM case_expense_differences WHERE expense_id={c.expense}");
    assert_eq!(rows.scalar::<i64>().await?, Some(1));
    assert!(c.charged().await? <= 8_000);
    assert_eq!(c.listed().await?, vec![]);
    Ok(())
}

/// A colleague gives the difference up on another connection, and commits only when `answer` waits for the lock.
async fn after_a_colleague<T>(c: &Costs, answer: impl Future<Output = laravel::Result<T>>) -> laravel::Result<String> {
    let pid = own_pid().await?;
    commit(db::default_connection()?).await?;
    hold("firms", c.s.firm.id).await?;
    second()?
        .query("INSERT INTO case_expense_differences(firm_id,expense_id,amount_cents,created_by) VALUES($1,$2,3000,$3)")
        .bind(c.s.firm.id)
        .bind(c.expense)
        .bind(c.s.member)
        .insert()
        .await?;
    let colleague = async {
        until_it_waits(pid).await?;
        commit(second()?).await
    };
    let (answered, committed) = tokio::join!(answer, colleague);
    committed?;
    let rows = query!("SELECT count(*) FROM case_expense_differences WHERE expense_id={c.expense}");
    assert_eq!(rows.scalar::<i64>().await?, Some(1));
    Ok(format!("{:?}", answered.err().expect("the colleague was first")))
}

#[laravel::test]
async fn two_people_do_not_bill_one_difference_at_once(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    c.undone_after_the_issue().await?;
    let refused = after_a_colleague(&c, c.bill(3_000)).await?;
    assert!(refused.contains("já foi resolvida"), "{refused}");
    assert_eq!(c.charged().await?, 5_000);
    Ok(())
}

#[laravel::test]
async fn two_people_do_not_give_one_difference_up_at_once(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    c.undone_after_the_issue().await?;
    let shown = c.shown(3_000);
    let refused = after_a_colleague(&c, case_expenses::give_up_difference(&shown)).await?;
    assert!(refused.contains("já foi resolvida"), "{refused}");
    Ok(())
}

/// The invoice of R$ 50,00 is cancelled after the R$ 30,00 were charged apart: only the R$ 50,00 come back.
#[laravel::test]
async fn cancelling_the_invoice_does_not_bring_the_difference_back(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    let invoice = c.undone_after_the_issue().await?;
    let title = c.bill(3_000).await?;
    invoicing::cancel(c.s.firm.id, invoice, "Fatura errada", c.s.admin.id).await?;
    assert_eq!(c.queued().await?, ["5000"]);
    let again = c.draft().await?;
    c.emit(again).await?;
    assert_eq!((c.charged().await?, c.listed().await?), (8_000, vec![]));

    // Without its receivable the difference waits again.
    finance::cancel_title(c.s.firm.id, title, "Cobrança errada", c.s.admin.id).await?;
    assert_eq!(c.listed().await?, owed(3_000));
    Ok(())
}

/// The invoice is gone, but the client still owes the difference: the expense cannot end or shrink under it.
#[laravel::test]
async fn an_expense_stays_while_its_difference_is_charged(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    let invoice = c.undone_after_the_issue().await?;
    let title = c.bill(3_000).await?;
    invoicing::cancel(c.s.firm.id, invoice, "Fatura errada", c.s.admin.id).await?;
    let path = format!("/erp/financeiro/despesas/{}", c.expense);
    let category = category(c.s.firm.id, "custas_adiantadas").await?;
    let smaller = json!({"legal_case_id":c.s.case.id,"incurred_on":"2027-02-10","amount_brl":"20,00","category_id":category,
        "description":"Custas","reimbursable":true,"funding_state":"adiantada_escritorio_pendente","paid_on":"2027-02-10"});
    let edit = async || app.put(&path).acting_as(&c.s.admin).json(smaller.clone()).await;
    edit().await.assert_invalid(&["expense"]);
    let cancel = async || {
        let form = json!({"reason":"Lançada por engano"});
        app.post(format!("{path}/cancelamentos"))
            .acting_as(&c.s.admin)
            .json(form)
            .await
    };
    cancel().await.assert_invalid(&["expense"]);

    finance::cancel_title(c.s.firm.id, title, "Cobrança errada", c.s.admin.id).await?;
    edit().await.assert_redirect();
    assert_eq!(c.queued().await?, ["2000"]);
    cancel().await.assert_redirect();
    assert_eq!(c.status().await?, "cancelada");
    Ok(())
}

#[laravel::test]
async fn what_is_given_up_does_not_come_back(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    let invoice = c.undone_after_the_issue().await?;
    let path = format!("/erp/financeiro/despesas/{}/diferenca/desistencia", c.expense);
    let form = json!({"amount_cents":"3000"});
    app.post(&path)
        .acting_as(&c.s.admin)
        .json(form)
        .await
        .assert_redirect_to(LIST);
    assert_eq!(c.listed().await?, vec![]);
    assert!(c.bill(3_000).await.is_err());
    invoicing::cancel(c.s.firm.id, invoice, "Fatura errada", c.s.admin.id).await?;
    assert_eq!(c.queued().await?, ["5000"]);
    let changed = query!("DELETE FROM case_expense_differences WHERE expense_id={c.expense}")
        .delete()
        .await;
    assert!(changed.is_err(), "append only");
    Ok(())
}

/// Two refunds are undone one after the other: each one leaves its own difference.
#[laravel::test]
async fn a_second_undone_refund_is_listed_too(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    let (first, second) = (c.refund(3_000).await?, c.refund(1_000).await?);
    let invoice = c.draft().await?;
    c.emit(invoice).await?;
    c.undo(first).await?;
    c.bill(3_000).await?;
    c.undo(second).await?;
    assert_eq!(c.listed().await?, owed(1_000));
    c.bill(1_000).await?;
    assert_eq!((c.charged().await?, c.listed().await?), (8_000, vec![]));
    Ok(())
}

/// The invoice is paid, and the difference is still owed.
#[laravel::test]
async fn a_paid_invoice_does_not_hide_the_difference(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    let entry = c.refund(3_000).await?;
    let invoice = c.draft().await?;
    c.emit(invoice).await?;
    let title = query!("SELECT expense_receivable_title_id FROM invoices WHERE id={invoice}")
        .scalar::<i64>()
        .await?;
    let paid = finance::NewSettlement {
        account_id: c.bank,
        principal_cents: 5_000,
        acrescimo_cents: 0,
        desconto_cents: 0,
        paid_on: "2027-03-10",
        created_by: c.s.member,
        audit_user_id: c.s.admin.id,
    };
    finance::settle_title(c.s.firm.id, title.expect("title"), paid).await?;
    assert_eq!(c.status().await?, "reembolsada");
    c.undo(entry).await?;
    assert_eq!(c.listed().await?, owed(3_000));
    Ok(())
}

/// Paid back in full by the other party and undone: the expense goes to the queue again, whole.
#[laravel::test]
async fn a_full_refund_that_is_undone_brings_the_expense_back(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    let entry = c.refund(8_000).await?;
    assert_eq!((c.status().await?.as_str(), c.queued().await?), ("reembolsada", vec![]));
    c.undo(entry).await?;
    assert_eq!(
        (c.status().await?.as_str(), c.queued().await?),
        ("registrada", vec!["8000".to_owned()])
    );
    let draft = c.draft().await?;
    c.emit(draft).await?;
    assert_eq!(c.charged().await?, 8_000);
    Ok(())
}

/// The other party can pay what the client was not asked for, and no more: the receivable of the difference stands.
#[laravel::test]
async fn the_other_party_does_not_pay_a_billed_difference_to_the_firm_again(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    let invoice = c.undone_after_the_issue().await?;
    let title = c.bill(3_000).await?;
    invoicing::cancel(c.s.firm.id, invoice, "Fatura errada", c.s.admin.id).await?;
    c.refund(8_000).await?;
    let split = query!(
        "SELECT firm_cents,client_cents FROM case_expense_opponent_reimbursements WHERE expense_id={c.expense} ORDER BY id DESC LIMIT 1"
    );
    assert_eq!(split.select_one_as::<(i64, i64)>().await?, Some((5_000, 3_000)));
    assert_eq!((c.status().await?.as_str(), c.queued().await?), ("reembolsada", vec![]));
    // The receivable goes away, and with it what the client would have paid.
    finance::cancel_title(c.s.firm.id, title, "Cobrança errada", c.s.admin.id).await?;
    assert_eq!(c.queued().await?, ["3000"]);
    Ok(())
}

#[laravel::test]
async fn a_difference_is_only_for_who_may_see_the_case(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let c = Costs::new(&app).await?;
    c.undone_after_the_issue().await?;
    LegalCase::find_or_fail(c.s.case.id).await?.seal(c.s.admin.id).await?;
    let outsider = member_with_permissions(&c.s.firm, &["finance.view", "finance.manage", "law.cases.view"]).await?;
    let viewer = member_with_permissions(&c.s.firm, &["finance.view", "law.cases.view"]).await?;
    let base = format!("/erp/financeiro/despesas/{}/diferenca", c.expense);
    for path in [base.clone(), format!("{base}/desistencia")] {
        let form = json!({"amount_cents":"3000","due_on":"2027-04-10"});
        app.post(&path)
            .acting_as(&outsider)
            .json(form.clone())
            .await
            .assert_status(404);
        app.post(&path)
            .acting_as(&outsider)
            .json(json!({}))
            .await
            .assert_status(404);
        app.post(&path).acting_as(&viewer).json(form).await.assert_status(403);
    }
    let page = app.get(LIST).acting_as(&outsider).await.assert_ok().assert_inertia();
    assert_eq!(
        page.prop("restricted_blocked").unwrap(),
        &json!({"count":1,"amount_cents":"3000"})
    );
    assert_eq!(c.listed().await?, owed(3_000));
    Ok(())
}
