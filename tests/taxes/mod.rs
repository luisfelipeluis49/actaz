//! Taxes module (#72, ADR 0072): worked examples per regime, the cash and accrual revenue base with withholdings,
//! credits, the append-only "conferido" snapshots, permissions, tenancy, the CSV and the invoice preview.
//! No network. The clock stands in October 2027, so the months of the tests have ended and follow the rules of 2027.

use app::models::{Contact, Firm, LegalCase, User};
use app::services::nfse::TaxStartOverride;
use app::services::taxes::{self, ProfileUpdate};
use app::services::{finance, invoicing, timesheets};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;

mod access;
mod arithmetic;
mod confirmation;
mod not_calculated;
mod presumido;
mod preview;
mod profile;
mod revenue;
mod settings_page;
mod simples;

// ---------------------------------------------------------------------------------------------------------------------
// Pure arithmetic: worked examples per regime (no database)
// ---------------------------------------------------------------------------------------------------------------------

fn date(year: i16, month: i8, day: i8) -> Date {
    Date::new(year, month, day).expect("valid date")
}

struct Fixture {
    firm: Firm,
    admin: User,
    colaborador: User,
    client: Contact,
    case: LegalCase,
}

async fn fixture(app: &Application) -> laravel::Result<Fixture> {
    app.travel_to("2027-10-10T15:00:00Z".parse::<Timestamp>()?);
    // No test here depends on the date in force, except the one that moves it.
    app.resolve::<TaxStartOverride>().await.set("2027-03-01");
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let colaborador = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let client = create!(Contact::factory() { firm_id: firm.id, contact_type: "client", status: "active", name: "Cliente Tributos" }).await?;
    query!("UPDATE contacts SET is_company = true, is_simples_nacional = false WHERE firm_id = {firm.id} AND id = {client.id}")
        .update()
        .await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(client.id), responsible_user_id: Some(admin.id) }).await?;
    answer_tax_settings(firm.id).await?;
    Ok(Fixture {
        firm,
        admin,
        colaborador,
        client,
        case,
    })
}

/// ISS of 5% that clients do not withhold, the confirmed 30% reduction, and CBS and IBS inside the DAS.
async fn answer_tax_settings(firm_id: i64) -> laravel::Result<()> {
    query!("UPDATE firms SET iss_rate_bps = 500, iss_withheld = FALSE WHERE id = {firm_id}")
        .update()
        .await?;
    query!(
        "UPDATE firm_nfse_settings SET ibscbs_c_ind_op = '100301', ibscbs_cst = '200', ibscbs_c_class_trib = '200052',
            ibscbs_reduction_confirmed_at = NOW(), reg_ap_ibscbs_sn = '1' WHERE firm_id = {firm_id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn set_regime(firm_id: i64, regime: &str, recognition: &str) -> laravel::Result<()> {
    query!("UPDATE firms SET tax_regime = {regime} WHERE id = {firm_id}")
        .update()
        .await?;
    query!("UPDATE firms SET revenue_recognition = {recognition} WHERE id = {firm_id}")
        .update()
        .await?;
    Ok(())
}

async fn approved_entry(firm_id: i64, admin_id: i64, case_id: i64, rate_cents: i64) -> laravel::Result<i64> {
    let member_id = query!("SELECT id FROM firm_user WHERE firm_id={firm_id} AND user_id={admin_id}")
        .scalar::<i64>()
        .await?
        .expect("seeded firm membership");
    let description = timesheets::encrypt_description("Nota interna")?;
    Ok(query!("INSERT INTO time_entries (firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
        VALUES ({firm_id},{member_id},{case_id},'2026-10-01',60,{description},true,'aprovado',{rate_cents},'associado_pleno') RETURNING id")
        .scalar::<i64>().await?.expect("time entry inserted"))
}

async fn category(firm_id: i64, code: &str) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM finance_categories WHERE firm_id = {firm_id} AND code = {code}")
            .scalar::<i64>()
            .await?
            .expect("seeded category"),
    )
}

/// Issues an invoice of `gross_cents` for the fixture client on `issued_on`, returning (invoice id, fee title id).
async fn issue_invoice(f: &Fixture, gross_cents: i64, issued_on: &str) -> laravel::Result<(i64, i64)> {
    let entry = approved_entry(f.firm.id, f.admin.id, f.case.id, gross_cents).await?;
    let competence = format!("{}-01", &issued_on[..7]);
    let draft = invoicing::create_draft(
        f.firm.id,
        f.client.id,
        &[entry],
        &competence,
        false,
        None,
        None,
        f.admin.id,
    )
    .await?;
    let category_id = category(f.firm.id, "honorarios_contratuais").await?;
    invoicing::emit(f.firm.id, draft, category_id, "2027-12-31", issued_on, f.admin.id).await?;
    let title = query!("SELECT receivable_title_id FROM invoices WHERE firm_id = {f.firm.id} AND id = {draft}")
        .scalar::<i64>()
        .await?
        .expect("fee title");
    Ok((draft, title))
}

/// An invoice from before #473, with 4.65% of PIS, COFINS and CSLL withheld in one amount.
async fn issue_old_invoice(f: &Fixture, gross_cents: i64, issued_on: &str) -> laravel::Result<(i64, i64)> {
    let (invoice, title) = issue_invoice(f, gross_cents, issued_on).await?;
    crate::common::finance::as_old_invoice(f.firm.id, invoice).await?;
    Ok((invoice, title))
}

async fn account(f: &Fixture) -> laravel::Result<i64> {
    finance::create_account(
        f.firm.id,
        finance::NewAccount {
            kind: "banco",
            name: "Conta de testes",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2026-01-01",
            audit_user_id: f.admin.id,
        },
    )
    .await
}

async fn settle(f: &Fixture, account_id: i64, title_id: i64, cents: i64, paid_on: &str) -> laravel::Result<()> {
    let membership = query!("SELECT id FROM firm_user WHERE firm_id = {f.firm.id} AND user_id = {f.admin.id}")
        .scalar::<i64>()
        .await?
        .expect("membership");
    finance::settle_title(
        f.firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: cents,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on,
            created_by: membership,
            audit_user_id: f.admin.id,
        },
    )
    .await?;
    Ok(())
}

fn line<'a>(computation: &'a taxes::TaxComputation, tribute: &str) -> &'a taxes::TaxLine {
    computation
        .lines
        .iter()
        .find(|line| line.tribute == tribute)
        .unwrap_or_else(|| panic!("line {tribute}"))
}

fn profile_update(profile: &taxes::TaxProfile) -> ProfileUpdate {
    ProfileUpdate {
        simples_annex: profile.simples_annex.clone(),
        rbt12_override_cents: profile.rbt12_override_cents,
        rbt12_override_month: profile.rbt12_override_month.clone(),
        iss_fixed_per_professional_cents: profile.iss_fixed_per_professional_cents,
        iss_professionals_count: profile.iss_professionals_count,
        presumption_bps: profile.presumption_bps,
        irpj_bps: profile.irpj_bps,
        irpj_additional_bps: profile.irpj_additional_bps,
        irpj_additional_threshold_cents: profile.irpj_additional_threshold_cents,
        csll_bps: profile.csll_bps,
        das_due_day: profile.das_due_day,
        darf_due_day: profile.darf_due_day,
        iss_due_day: profile.iss_due_day,
    }
}
