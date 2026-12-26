//! Closing a month (#519, ADR 0100): the figures that it freezes, every write that a closed month refuses, late
//! corrections in the open month, and who closes and reopens. The clock stands in October 2027.

use crate::common::finance::{category, member_id, user};
use app::models::{Contact, Firm, LegalCase, User};
use app::services::{finance, month_closing, taxes, timesheets};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use laravel::validation::InvalidInput;

mod agreed_fees;
mod client_money;
mod corrections;
mod figures;
mod history;
mod locks;
mod maintenance;
mod page;
mod reconciled;
mod records;
mod refusals;
mod unreadable;

const PAGE: &str = "/erp/financeiro/fechamento";

fn june() -> Date {
    Date::new(2027, 6, 1).expect("a date")
}

struct Office {
    firm: Firm,
    admin: User,
    member: i64,
    bank: i64,
}

/// A firm on the accrual basis whose taxes ActaZ calculates.
async fn office(app: &Application) -> laravel::Result<Office> {
    app.travel_to("2027-10-10T15:00:00Z".parse::<Timestamp>()?);
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = user("admin").await?;
    let id = firm.id;
    query!("UPDATE firms SET tax_regime='lucro_presumido',revenue_recognition='competencia',iss_rate_bps=500,iss_withheld=FALSE WHERE id={id}")
        .update()
        .await?;
    query!(
        "UPDATE firm_nfse_settings SET ibscbs_c_ind_op='100301',ibscbs_cst='200',ibscbs_c_class_trib='200052',
            ibscbs_reduction_confirmed_at=NOW() WHERE firm_id={id}"
    )
    .update()
    .await?;
    let member = member_id(id, admin.id).await?;
    let bank = open_account(id, admin.id, 0, "2027-01-01").await?;
    Ok(Office {
        firm,
        admin,
        member,
        bank,
    })
}

async fn open_account(firm_id: i64, user_id: i64, opening: i64, opened_on: &str) -> laravel::Result<i64> {
    finance::create_account(
        firm_id,
        finance::NewAccount {
            kind: "banco",
            name: &format!("Conta de {opened_on} com {opening}"),
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: opening,
            opened_on,
            audit_user_id: user_id,
        },
    )
    .await
}

impl Office {
    /// A payment of rent on `day` that belongs to `month`.
    async fn rent(&self, cents: i64, day: &str, month: &str) -> laravel::Result<i64> {
        self.rent_with(cents, day, month, None).await
    }

    async fn rent_with(&self, cents: i64, day: &str, month: &str, corrects: Option<&str>) -> laravel::Result<i64> {
        let entry = finance::NewEntry {
            account_id: self.bank,
            category_id: category(self.firm.id, "aluguel").await?,
            amount_cents: cents,
            direction: "saida",
            occurred_on: day,
            competence_month: month,
            description: "Aluguel",
            contact_id: None,
            legal_case_id: None,
            created_by: self.member,
            audit_user_id: self.admin.id,
        };
        let answers = finance::ManualEntry {
            corrects_month: corrects,
            ..finance::ManualEntry::default()
        };
        finance::create_manual_entry(self.firm.id, entry, answers).await
    }

    /// Fees that a client paid on the tenth of `month` (`YYYY-MM`).
    async fn fees_from(&self, client: i64, cents: i64, month: &str) -> laravel::Result<i64> {
        let entry = finance::NewEntry {
            account_id: self.bank,
            category_id: category(self.firm.id, "honorarios_contratuais").await?,
            amount_cents: cents,
            direction: "entrada",
            occurred_on: &format!("{month}-10"),
            competence_month: &format!("{month}-01"),
            description: "Honorários",
            contact_id: Some(client),
            legal_case_id: None,
            created_by: self.member,
            audit_user_id: self.admin.id,
        };
        finance::create_manual_entry(self.firm.id, entry, finance::ManualEntry::default()).await
    }

    /// Fees to receive, or a bill of rent, that belong to `month`.
    async fn title(&self, kind: &str, cents: i64, month: &str) -> laravel::Result<i64> {
        let code = if kind == "pagar" {
            "aluguel"
        } else {
            "honorarios_contratuais"
        };
        let title = finance::NewTitle {
            kind,
            category_id: category(self.firm.id, code).await?,
            default_account_id: None,
            contact_id: None,
            legal_case_id: None,
            description: "Título",
            document_number: None,
            issued_on: month,
            due_on: "2027-12-31",
            competence_month: month,
            amount_cents: cents,
            installments: 1,
            created_by: self.member,
            audit_user_id: self.admin.id,
        };
        Ok(finance::create_titles(self.firm.id, title).await?[0])
    }

    /// Pays a title with a late fee, and returns the settlement.
    async fn pay(&self, title: i64, cents: i64, late_fee: i64, day: &str) -> laravel::Result<i64> {
        let payment = finance::NewSettlement {
            account_id: self.bank,
            principal_cents: cents,
            acrescimo_cents: late_fee,
            desconto_cents: 0,
            paid_on: day,
            created_by: self.member,
            audit_user_id: self.admin.id,
        };
        let entry = finance::settle_title(self.firm.id, title, payment).await?;
        let id = query!("SELECT id FROM finance_title_settlements WHERE firm_id={self.firm.id} AND entry_id={entry}")
            .scalar::<i64>()
            .await?;
        Ok(id.expect("the settlement"))
    }

    /// Closes June with the figures of the page.
    async fn close_june(&self) -> laravel::Result<()> {
        let review = month_closing::review(self.firm.id, june()).await?;
        month_closing::close(self.firm.id, self.admin.id, june(), &review.digest).await?;
        Ok(())
    }

    /// Income and expense of a month in the books.
    async fn books(&self, month: &str) -> laravel::Result<(String, String)> {
        let result = app::services::finance_books::month_result(self.firm.id, month).await?;
        Ok((result.income_cents, result.expense_cents))
    }
}

/// What cannot be written again in an open month has one way out.
const ASK_ADMINISTRATOR: &str = "Junho de 2027 está fechado. Peça a um administrador para reabrir o mês.";

/// The refusal names the closed month, at the field of the form.
fn assert_closed<T: std::fmt::Debug>(name: &str, field: &str, result: laravel::Result<T>) -> String {
    let error = result.expect_err(name);
    let invalid = error
        .downcast_ref::<InvalidInput>()
        .unwrap_or_else(|| panic!("{name}: {error}"));
    let said = invalid.errors().get(field).map(|messages| messages.join(" "));
    let said = said.unwrap_or_else(|| panic!("{name}: {:?}", invalid.errors()));
    assert!(said.starts_with("Junho de 2027 está fechado."), "{name}: {said}");
    said
}

fn status_of<T: std::fmt::Debug>(result: laravel::Result<T>) -> u16 {
    result.expect_err("a refusal").status().as_u16()
}

async fn june_draft(office: &Office) -> laravel::Result<i64> {
    draft(office, "2027-06-01").await
}

/// A client with a case and a draft invoice of `month` over R$ 10.000,00.
async fn draft(office: &Office, month: &str) -> laravel::Result<i64> {
    let (firm_id, admin) = (office.firm.id, &office.admin);
    let client =
        create!(Contact::factory() { firm_id, contact_type: "client", status: "active", name: "Cliente de junho" })
            .await?;
    query!("UPDATE contacts SET is_company=true,is_simples_nacional=false WHERE firm_id={firm_id} AND id={client.id}")
        .update()
        .await?;
    let case =
        create!(LegalCase::factory() { firm_id, contact_id: Some(client.id), responsible_user_id: Some(admin.id) })
            .await?;
    let text = timesheets::encrypt_description("Nota interna")?;
    let time = query!("INSERT INTO time_entries (firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
        VALUES ({firm_id},{office.member},{case.id},'2027-06-01',60,{text},true,'aprovado',1000000,'associado_pleno') RETURNING id")
        .scalar::<i64>().await?.expect("a time entry");
    app::services::invoicing::create_draft(firm_id, client.id, &[time], month, false, None, None, admin.id).await
}

async fn emit(office: &Office, draft: i64, day: &str) -> laravel::Result<()> {
    let fees = category(office.firm.id, "honorarios_contratuais").await?;
    app::services::invoicing::emit(office.firm.id, draft, fees, "2027-12-31", day, office.admin.id).await?;
    Ok(())
}

async fn estimate_digest(office: &Office) -> laravel::Result<(String, bool)> {
    let shown = taxes::estimate(office.firm.id, june()).await?;
    Ok((shown.computation.expect("an estimate").digest(), shown.stored))
}
