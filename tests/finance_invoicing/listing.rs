//! The list of invoices and the dates of an invoice (#519): what was paid, what is late, its pages and its filters.
use super::*;
use crate::common::finance::{category, member_id};

const LIST: &str = "/erp/financeiro/faturamento";

/// Invoices issued on 2027-03-01 for one client, and the day the list is read.
struct Books {
    firm: i64,
    admin: User,
    client: i64,
    case: i64,
    bank: i64,
}

async fn books(app: &Application) -> laravel::Result<Books> {
    let (firm, admin, client, case) = setup().await?;
    app.travel_to("2027-03-10T15:00:00Z".parse::<Timestamp>().expect("instant"));
    let bank = bank_account(firm.id, admin.id).await?;
    Ok(Books {
        firm: firm.id,
        client: client.id,
        case: case.id,
        admin,
        bank,
    })
}

impl Books {
    async fn draft(&self) -> laravel::Result<i64> {
        let entry = approved_entry(self.firm, self.admin.id, self.case, 10_000).await?;
        let none = (None, None);
        let month = "2027-03-01";
        invoicing::create_draft(
            self.firm,
            self.client,
            &[entry],
            month,
            false,
            none.0,
            none.1,
            self.admin.id,
        )
        .await
    }

    async fn emit(&self, draft: i64, due_on: &str, issued_on: &str) -> laravel::Result<String> {
        let fees = category(self.firm, "honorarios_contratuais").await?;
        invoicing::emit(self.firm, draft, fees, due_on, issued_on, self.admin.id).await
    }

    async fn invoice(&self, due_on: &str) -> laravel::Result<String> {
        let draft = self.draft().await?;
        self.emit(draft, due_on, "2027-03-01").await
    }

    /// Its settlement.
    async fn pay(&self, number: &str, cents: i64) -> laravel::Result<i64> {
        let title = title_id_for_number(self.firm, number).await?;
        let payment = finance::NewSettlement {
            account_id: self.bank,
            principal_cents: cents,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-05",
            created_by: member_id(self.firm, self.admin.id).await?,
            audit_user_id: self.admin.id,
        };
        let entry = finance::settle_title(self.firm, title, payment).await?;
        let settlement =
            query!("SELECT id FROM finance_title_settlements WHERE firm_id={self.firm} AND entry_id={entry}");
        Ok(settlement.scalar::<i64>().await?.expect("settlement"))
    }

    async fn page(&self, app: &Application, query: &str) -> laravel::inertia::AssertablePage {
        let address = format!("{LIST}?{query}");
        app.get(address)
            .acting_as(&self.admin)
            .await
            .assert_ok()
            .assert_inertia()
    }

    /// (number, payment state, still to receive) of the listed invoices.
    async fn listed(&self, app: &Application, query: &str) -> Vec<(String, String, String)> {
        let page = self.page(app, query).await;
        let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("-").to_owned();
        page.prop("invoices")
            .and_then(|rows| rows.as_array().cloned())
            .expect("invoices")
            .iter()
            .map(|row| {
                (
                    text(row, "invoice_number"),
                    text(row, "payment_state"),
                    text(row, "outstanding_cents"),
                )
            })
            .collect()
    }
}

fn row(number: &str, state: &str, outstanding: &str) -> (String, String, String) {
    (number.to_owned(), state.to_owned(), outstanding.to_owned())
}

#[laravel::test]
async fn an_invoice_is_never_due_before_it_is_issued(app: Application) -> laravel::Result<()> {
    let books = books(&app).await?;
    let draft = books.draft().await?;
    let fees = category(books.firm, "honorarios_contratuais").await?;
    let address = format!("{LIST}/{draft}/emissao");
    for (due_on, issued_on, field) in [
        ("2027-03-09", "2027-03-10", "due_on"),
        ("2027-02-31", "2027-02-01", "due_on"),
        ("2027-03-31", "2027-02-30", "issued_on"),
    ] {
        app.post(&address)
            .acting_as(&books.admin)
            .json(json!({"category_id":fees,"due_on":due_on,"issued_on":issued_on}))
            .await
            .assert_invalid(&[field]);
    }
    let status = query!("SELECT status FROM invoices WHERE id={draft}")
        .scalar::<String>()
        .await?;
    assert_eq!(status.as_deref(), Some("rascunho"));
    // Due on the day of issue is a normal invoice.
    books.emit(draft, "2027-03-10", "2027-03-10").await?;
    Ok(())
}

#[laravel::test]
async fn the_list_says_what_is_paid_and_what_is_late(app: Application) -> laravel::Result<()> {
    let books = books(&app).await?;
    let open = books.invoice("2027-03-10").await?;
    let late = books.invoice("2027-03-09").await?;
    let partly = books.invoice("2027-03-31").await?;
    books.pay(&partly, 4_000).await?;
    let paid = books.invoice("2027-03-02").await?;
    let payment = books.pay(&paid, 10_000).await?;
    books.draft().await?;

    let everything = [
        row("-", "-", "0"),
        row(&paid, "paga", "0"),
        row(&partly, "parcial", "6000"),
        row(&late, "vencida", "10000"),
        row(&open, "aberta", "10000"),
    ];
    assert_eq!(books.listed(&app, "").await, everything);
    for (state, expected) in [
        ("paga", &everything[1]),
        ("parcial", &everything[2]),
        ("vencida", &everything[3]),
        ("aberta", &everything[4]),
        ("rascunho", &everything[0]),
    ] {
        let listed = books.listed(&app, &format!("status={state}")).await;
        assert_eq!(listed, std::slice::from_ref(expected), "{state}");
    }
    assert_eq!(books.listed(&app, "status=emitida").await, everything[1..]);

    // A payment that is taken back leaves the invoice late again.
    let member = member_id(books.firm, books.admin.id).await?;
    finance::undo_title_settlement(books.firm, payment, member, books.admin.id, "2027-03-10").await?;
    let back = books.listed(&app, "status=vencida").await;
    assert_eq!(back, [row(&paid, "vencida", "10000"), row(&late, "vencida", "10000")]);

    Ok(())
}

#[laravel::test]
async fn the_export_follows_the_filters_and_says_what_is_missing(app: Application) -> laravel::Result<()> {
    let books = books(&app).await?;
    books.invoice("2027-03-31").await?;
    let partly = books.invoice("2027-03-31").await?;
    books.pay(&partly, 4_000).await?;
    let csv = app
        .get(format!("{LIST}.csv?status=parcial"))
        .acting_as(&books.admin)
        .await;
    let text = csv.assert_ok().text();
    assert_eq!(text.lines().count(), 2, "the header and one invoice");
    assert!(text.trim_end().ends_with(",parcial,6000"), "{text}");
    Ok(())
}

/// An invoice with a reimbursement has two receivables; the paid one does not hide the late one.
#[laravel::test]
async fn an_invoice_is_paid_when_its_fee_and_its_reimbursement_are(app: Application) -> laravel::Result<()> {
    let books = books(&app).await?;
    let entry = approved_entry(books.firm, books.admin.id, books.case, 10_000).await?;
    let expense = reimbursable_expense(books.firm, books.admin.id, books.case, 3_000).await?;
    add_expense_receipt(books.firm, expense).await?;
    let (firm, client, admin) = (books.firm, books.client, books.admin.id);
    let draft = invoicing::create_draft_with_expenses(
        firm,
        client,
        &[entry],
        &[expense],
        "2027-03-01",
        false,
        None,
        None,
        admin,
    )
    .await?;
    let number = books.emit(draft, "2027-03-05", "2027-03-01").await?;
    books.pay(&number, 10_000).await?;
    assert_eq!(books.listed(&app, "").await, [row(&number, "vencida", "3000")]);
    Ok(())
}

#[laravel::test]
async fn a_client_is_found_by_name_and_only_in_the_own_firm(app: Application) -> laravel::Result<()> {
    let books = books(&app).await?;
    let number = books.invoice("2027-03-31").await?;
    query!("UPDATE contacts SET name='João Conceição ME' WHERE id={books.client}")
        .update()
        .await?;
    let found = [row(&number, "aberta", "10000")];
    for typed in ["joao+conc", "CONCEI", number.as_str()] {
        assert_eq!(books.listed(&app, &format!("q={typed}")).await, found, "{typed}");
    }
    assert!(books.listed(&app, "q=maria").await.is_empty());
    assert!(books.listed(&app, "q=joao&month=2027-02").await.is_empty());

    let other = Firm::factory().create().await?;
    let outsider = crate::common::members::member_with_permissions(&other, &["finance.view"]).await?;
    let page = app
        .get(format!("{LIST}?q=joao"))
        .acting_as(&outsider)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(page.prop("pages.total").unwrap(), 0);
    Ok(())
}

#[laravel::test]
async fn a_long_list_has_pages_and_drafts_come_first(app: Application) -> laravel::Result<()> {
    let books = books(&app).await?;
    let draft = books.draft().await?;
    for _ in 0..invoicing::INVOICES_PER_PAGE {
        books.invoice("2027-03-31").await?;
    }
    let first = books.page(&app, "").await;
    assert_eq!(first.prop("pages.total").unwrap(), 26);
    assert_eq!(first.prop("invoices").unwrap().as_array().unwrap().len(), 25);
    assert_eq!(first.prop("invoices.0.id").unwrap(), draft);
    assert!(first.prop(&format!("drafts.{draft}")).unwrap().is_array());
    let second = books.listed(&app, "page=2").await;
    assert_eq!(second, [row("2027/000001", "aberta", "10000")]);
    // A page that no longer exists is the last one, not an empty one.
    assert_eq!(books.listed(&app, "page=9").await, second);
    assert_eq!(books.page(&app, "page=x").await.prop("pages.page").unwrap(), 1);
    let csv = app.get(format!("{LIST}.csv?page=2")).acting_as(&books.admin).await;
    assert_eq!(csv.assert_ok().text().lines().count(), 27, "the export has every page");
    Ok(())
}
