//! Taxes module (#72, ADR 0072): worked examples per regime, the cash and accrual revenue base with withholdings,
//! credits, the append-only "conferido" snapshots, permissions, tenancy, the CSV and the invoice preview.
//! No network. All periods are past months, so a month can be conferido whenever the suite runs.

use app::models::{Contact, Firm, FirmUser, LegalCase, Profile, User};
use app::seeders;
use app::services::retention::with_erasure;
use app::services::taxes::calc::{self, PresumidoRates};
use app::services::taxes::{self, ProfileUpdate};
use app::services::{finance, invoicing, timesheets};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;
use serde_json::json;

// ---------------------------------------------------------------------------------------------------------------------
// Pure arithmetic: worked examples per regime (no database)
// ---------------------------------------------------------------------------------------------------------------------

fn date(year: i16, month: i8, day: i8) -> Date {
    Date::new(year, month, day).expect("valid date")
}

#[test]
fn simples_without_history_uses_the_first_bracket_nominal_rate() {
    // Anexo IV, 1ª faixa: 4,5 %. R$ 10.000,00 of revenue → R$ 450,00.
    let result = calc::simples_das("IV", 0, 1_000_000).expect("annex");
    assert_eq!(
        (result.bracket, result.nominal_ppm, result.das_cents),
        (1, 45_000, 45_000)
    );
    // Anexo III, 1ª faixa: 6 %.
    assert_eq!(calc::simples_das("III", 0, 1_000_000).expect("annex").das_cents, 60_000);
    // Anexo V, 1ª faixa: 15,5 %.
    assert_eq!(calc::simples_das("V", 0, 1_000_000).expect("annex").das_cents, 155_000);
}

#[test]
fn simples_effective_rate_applies_the_deduction_in_one_expression() {
    // Anexo IV, RBT12 R$ 300.000,00 → 2ª faixa: (300.000 × 9 % − 8.100) / 300.000 = 6,3 % exactly.
    let result = calc::simples_das("IV", 30_000_000, 2_500_000).expect("annex");
    assert_eq!(result.bracket, 2);
    assert_eq!(result.effective_ppm, 63_000);
    assert_eq!(result.das_cents, 157_500, "R$ 25.000,00 × 6,3 % = R$ 1.575,00");
    assert!(!result.above_limit);
    // Anexo III, RBT12 R$ 200.000,00 → 2ª faixa: (200.000 × 11,2 % − 9.360) / 200.000 = 6,52 %.
    let iii = calc::simples_das("III", 20_000_000, 1_000_000).expect("annex");
    assert_eq!((iii.bracket, iii.effective_ppm, iii.das_cents), (2, 65_200, 65_200));
}

#[test]
fn simples_crossing_a_band_is_continuous_and_the_limit_is_flagged() {
    let at_limit = calc::simples_das("IV", 36_000_000, 1_000_000).expect("annex");
    let past_limit = calc::simples_das("IV", 36_000_001, 1_000_000).expect("annex");
    assert_eq!((at_limit.bracket, past_limit.bracket), (2, 3));
    // R$ 360.000,00: 2ª faixa → (360.000 × 9 % − 8.100) / 360.000 = 6,75 %; the 3ª faixa gives the same to the cent.
    assert_eq!(at_limit.effective_ppm, 67_500);
    assert_eq!(at_limit.das_cents, past_limit.das_cents);
    let above = calc::simples_das("IV", 480_000_001, 1_000_000).expect("annex");
    assert!(above.above_limit);
    assert_eq!(above.bracket, 6);
    assert!(calc::simples_das("X", 0, 1).is_none());
}

fn presumido_rates() -> PresumidoRates {
    PresumidoRates {
        presumption_bps: 3200,
        irpj_bps: 1500,
        irpj_additional_bps: 1000,
        irpj_additional_threshold_cents: 2_000_000,
        csll_bps: 900,
        pis_bps: 65,
        cofins_bps: 300,
    }
}

#[test]
fn presumido_without_the_additional() {
    // R$ 50.000,00 of revenue: base 32 % = R$ 16.000,00, below the R$ 20.000,00 threshold.
    let result = calc::presumido(5_000_000, &presumido_rates());
    assert_eq!(result.base_cents, 1_600_000);
    assert_eq!(result.irpj_cents, 240_000);
    assert_eq!(result.irpj_additional_cents, 0);
    assert_eq!(result.csll_cents, 144_000);
    assert_eq!(result.pis_cents, 32_500);
    assert_eq!(result.cofins_cents, 150_000);
}

#[test]
fn presumido_with_the_additional() {
    // R$ 100.000,00: base R$ 32.000,00; additional 10 % of the R$ 12.000,00 above R$ 20.000,00.
    let result = calc::presumido(10_000_000, &presumido_rates());
    assert_eq!(result.base_cents, 3_200_000);
    assert_eq!(result.irpj_cents, 480_000);
    assert_eq!(result.irpj_additional_cents, 120_000);
    assert_eq!(result.csll_cents, 288_000);
    assert_eq!(result.pis_cents, 65_000);
    assert_eq!(result.cofins_cents, 300_000);
}

#[test]
fn rounding_is_half_up_once_per_tribute() {
    // R$ 10,00 × 0,65 % = 6,5 cents → 7. R$ 10,01 × 0,65 % = 6,5065 → 7. R$ 9,99 × 0,65 % = 6,4935 → 6.
    assert_eq!(calc::bps_of(1_000, 65), 7);
    assert_eq!(calc::bps_of(1_001, 65), 7);
    assert_eq!(calc::bps_of(999, 65), 6);
    assert_eq!(calc::bps_of(0, 65), 0);
    assert_eq!(calc::bps_of(-5, 65), 0);
}

#[test]
fn iss_is_a_rate_or_a_fixed_amount_per_professional() {
    assert_eq!(calc::iss(1_000_000, "aliquota", 500, 0, 1), 50_000);
    assert_eq!(calc::iss(1_000_000, "aliquota", 250, 0, 1), 25_000);
    // Sociedade uniprofissional: a fixed amount per professional, independent of revenue.
    assert_eq!(calc::iss(1_000_000, "fixo_profissional", 500, 18_000, 3), 54_000);
    assert_eq!(calc::iss(0, "fixo_profissional", 500, 18_000, 3), 54_000);
}

#[test]
fn csrf_split_always_adds_up_and_cofins_takes_the_remainder() {
    // 4,65 % = CSLL 1 % + PIS 0,65 % + COFINS 3 %.
    assert_eq!(calc::split_csrf(46_500), (10_000, 6_500, 30_000));
    assert_eq!(calc::split_csrf(2_325), (500, 325, 1_500));
    for total in [0, 1, 2, 7, 999, 1_000, 1_395, 123_457] {
        let (csll, pis, cofins) = calc::split_csrf(total);
        assert_eq!(csll + pis + cofins, total);
        assert!(csll >= 0 && pis >= 0 && cofins >= 0);
    }
    assert_eq!(calc::split_csrf(1_000), (215, 140, 645));
}

#[test]
fn due_dates_clamp_to_the_month_and_move_earlier_off_weekends() {
    // November 2026, DAS day 20 → 20/12/2026, a Sunday → Friday 18/12.
    assert_eq!(calc::due_date(date(2026, 11, 1), 20), Some(date(2026, 12, 18)));
    // Day 25 of December 2026 is a Friday: kept (holidays are a known gap).
    assert_eq!(calc::due_date(date(2026, 11, 1), 25), Some(date(2026, 12, 25)));
    // January 2027, day 31 → February has 28 days → Sunday 28/02/2027 → Friday 26/02.
    assert_eq!(calc::due_date(date(2027, 1, 1), 31), Some(date(2027, 2, 26)));
    // December rolls into the next year: 10/01/2027 is a Sunday → Friday 08/01.
    assert_eq!(calc::due_date(date(2026, 12, 1), 10), Some(date(2027, 1, 8)));
    // A weekday stays: 20/01/2027 is a Wednesday.
    assert_eq!(calc::due_date(date(2026, 12, 1), 20), Some(date(2027, 1, 20)));
}

#[test]
fn percentages_parse_to_basis_points() {
    assert_eq!(taxes::parse_percent_bps("5"), Some(500));
    assert_eq!(taxes::parse_percent_bps("2,5"), Some(250));
    assert_eq!(taxes::parse_percent_bps("0.65"), Some(65));
    assert_eq!(taxes::parse_percent_bps(" 4,65% "), Some(465));
    assert_eq!(taxes::parse_percent_bps("100"), Some(10_000));
    assert_eq!(taxes::parse_percent_bps("100,01"), None);
    assert_eq!(taxes::parse_percent_bps("1,234"), None);
    assert_eq!(taxes::parse_percent_bps("-1"), None);
    assert_eq!(taxes::parse_percent_bps(""), None);
}

// ---------------------------------------------------------------------------------------------------------------------
// Database: revenue base, credits, snapshots, permissions, tenancy
// ---------------------------------------------------------------------------------------------------------------------

struct Fixture {
    firm: Firm,
    admin: User,
    colaborador: User,
    client: Contact,
    case: LegalCase,
}

async fn fixture(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;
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
    query!("UPDATE contacts SET is_company = true WHERE firm_id = {firm.id} AND id = {client.id}")
        .update()
        .await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(client.id), responsible_user_id: Some(admin.id) }).await?;
    Ok(Fixture {
        firm,
        admin,
        colaborador,
        client,
        case,
    })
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
    invoicing::emit(f.firm.id, draft, category_id, "2026-12-31", issued_on, f.admin.id).await?;
    let title = query!("SELECT receivable_title_id FROM invoices WHERE firm_id = {f.firm.id} AND id = {draft}")
        .scalar::<i64>()
        .await?
        .expect("fee title");
    Ok((draft, title))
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

#[laravel::test]
async fn presumido_on_cash_basis_adds_back_the_withholding_and_credits_it(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    // R$ 10.000,00 invoice: IRRF 1,5 % = 150,00 and CSRF 4,65 % = 465,00 are withheld, so R$ 9.385,00 is received.
    let (_, title) = issue_invoice(&f, 1_000_000, "2026-10-01").await?;
    let bank = account(&f).await?;
    settle(&f, bank, title, 938_500, "2026-10-15").await?;

    let computation = taxes::compute(f.firm.id, date(2026, 10, 1)).await?;
    assert_eq!(computation.regime, "lucro_presumido");
    assert_eq!(computation.basis, "caixa");
    assert_eq!(
        computation.gross_revenue_cents, 1_000_000,
        "cash received plus the withheld amounts"
    );
    assert_eq!(
        (
            computation.credits.irrf_cents,
            computation.credits.csrf_cents,
            computation.credits.iss_cents
        ),
        (15_000, 46_500, 0)
    );

    // Base 32 % = 3.200,00. IRPJ 480,00 − IRRF 150,00; CSLL 288,00 − 100,00; PIS 65,00 − 65,00; COFINS 300,00 − 300,00;
    // ISS 5 % = 500,00 (nothing withheld).
    let irpj = line(&computation, "irpj");
    assert_eq!(
        (irpj.estimated_cents, irpj.credit_cents, irpj.net_due_cents),
        (48_000, 15_000, 33_000)
    );
    assert_eq!(line(&computation, "irpj_adicional").estimated_cents, 0);
    let csll = line(&computation, "csll");
    assert_eq!(
        (csll.estimated_cents, csll.credit_cents, csll.net_due_cents),
        (28_800, 10_000, 18_800)
    );
    let pis = line(&computation, "pis");
    assert_eq!(
        (pis.estimated_cents, pis.credit_cents, pis.net_due_cents),
        (6_500, 6_500, 0)
    );
    let cofins = line(&computation, "cofins");
    assert_eq!(
        (cofins.estimated_cents, cofins.credit_cents, cofins.net_due_cents),
        (30_000, 30_000, 0)
    );
    let iss = line(&computation, "iss");
    assert_eq!(
        (iss.estimated_cents, iss.credit_cents, iss.net_due_cents),
        (50_000, 0, 50_000)
    );
    assert_eq!(computation.estimated_cents, 163_300);
    assert_eq!(computation.credits_applied_cents, 61_500);
    assert_eq!(computation.net_due_cents, 101_800);
    assert_eq!(computation.excess_credit_cents, 0);

    // DARF lines are due on the 25th of the following month (Friday 25/11/2026); the ISS on the 10th (Tuesday).
    assert_eq!(irpj.due_on.as_deref(), Some("2026-11-25"));
    assert_eq!(iss.due_on.as_deref(), Some("2026-11-10"));
    Ok(())
}

#[laravel::test]
async fn partial_settlements_carry_a_proportional_share_that_adds_up(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    let (_, title) = issue_invoice(&f, 1_000_000, "2026-10-01").await?;
    let bank = account(&f).await?;
    // Half in October, half in November.
    settle(&f, bank, title, 469_250, "2026-10-15").await?;
    settle(&f, bank, title, 469_250, "2026-11-10").await?;

    let october = taxes::compute(f.firm.id, date(2026, 10, 1)).await?;
    let november = taxes::compute(f.firm.id, date(2026, 11, 1)).await?;
    assert_eq!(october.gross_revenue_cents, 500_000);
    assert_eq!(november.gross_revenue_cents, 500_000);
    assert_eq!(october.credits.irrf_cents + november.credits.irrf_cents, 15_000);
    assert_eq!(october.credits.csrf_cents + november.credits.csrf_cents, 46_500);
    assert_eq!(october.credits.irrf_cents, 7_500);
    Ok(())
}

#[laravel::test]
async fn accrual_uses_issued_invoices_by_competence_and_their_stored_withholding(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2026-10-01").await?;
    // A reimbursement title is not revenue.
    let reimbursement = category(f.firm.id, "reembolso_despesas").await?;
    finance::create_titles(
        f.firm.id,
        finance::NewTitle {
            kind: "receber",
            category_id: reimbursement,
            default_account_id: None,
            contact_id: Some(f.client.id),
            legal_case_id: None,
            description: "Reembolso de custas",
            document_number: None,
            issued_on: "2026-10-05",
            due_on: "2026-10-30",
            competence_month: "2026-10-01",
            amount_cents: 77_700,
            installments: 1,
            created_by: query!("SELECT id FROM firm_user WHERE firm_id = {f.firm.id} AND user_id = {f.admin.id}")
                .scalar::<i64>()
                .await?
                .expect("membership"),
            audit_user_id: f.admin.id,
        },
    )
    .await?;

    let computation = taxes::compute(f.firm.id, date(2026, 10, 1)).await?;
    assert_eq!(computation.basis, "competencia");
    assert_eq!(
        computation.gross_revenue_cents, 1_000_000,
        "no cash needed; reimbursements excluded"
    );
    assert_eq!(computation.credits.irrf_cents, 15_000);
    assert_eq!(computation.credits.csrf_cents, 46_500);
    assert_eq!(computation.net_due_cents, 101_800);
    // The same invoice is not in the neighbouring months.
    assert_eq!(
        taxes::compute(f.firm.id, date(2026, 9, 1)).await?.gross_revenue_cents,
        0
    );
    assert_eq!(
        taxes::compute(f.firm.id, date(2026, 11, 1)).await?.gross_revenue_cents,
        0
    );
    Ok(())
}

#[laravel::test]
async fn excess_credit_is_shown_but_never_makes_a_tribute_negative(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2026-10-01").await?;
    // Zero out the rates that the credits are applied to: the credit has nothing to absorb.
    let current = taxes::profile(f.firm.id).await?;
    let mut update = profile_update(&current);
    update.irpj_bps = 0;
    update.irpj_additional_bps = 0;
    taxes::save_profile(f.firm.id, f.admin.id, current.revision, &update).await?;

    let computation = taxes::compute(f.firm.id, date(2026, 10, 1)).await?;
    let irpj = line(&computation, "irpj");
    assert_eq!((irpj.estimated_cents, irpj.credit_cents, irpj.net_due_cents), (0, 0, 0));
    assert_eq!(irpj.excess_credit_cents, 15_000);
    assert_eq!(computation.excess_credit_cents, 15_000);
    Ok(())
}

fn profile_update(profile: &taxes::TaxProfile) -> ProfileUpdate {
    ProfileUpdate {
        simples_annex: profile.simples_annex.clone(),
        rbt12_override_cents: profile.rbt12_override_cents,
        rbt12_override_month: profile.rbt12_override_month.clone(),
        iss_mode: profile.iss_mode.clone(),
        iss_rate_bps: profile.iss_rate_bps,
        iss_fixed_per_professional_cents: profile.iss_fixed_per_professional_cents,
        iss_professionals_count: profile.iss_professionals_count,
        presumption_bps: profile.presumption_bps,
        irpj_bps: profile.irpj_bps,
        irpj_additional_bps: profile.irpj_additional_bps,
        irpj_additional_threshold_cents: profile.irpj_additional_threshold_cents,
        csll_bps: profile.csll_bps,
        pis_bps: profile.pis_bps,
        cofins_bps: profile.cofins_bps,
        das_due_day: profile.das_due_day,
        darf_due_day: profile.darf_due_day,
        iss_due_day: profile.iss_due_day,
        withholding_defaults: serde_json::from_str(&profile.withholding_defaults).expect("defaults json"),
    }
}

#[laravel::test]
async fn simples_uses_the_computed_proportional_or_overridden_rbt12(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "simples_nacional", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2026-10-01").await?;

    // No history: RBT12 = the month's revenue × 12 = R$ 120.000,00 → 1ª faixa, Anexo IV 4,5 % → R$ 450,00.
    let proportional = taxes::compute(f.firm.id, date(2026, 10, 1)).await?;
    assert_eq!(
        proportional.rbt12.as_ref().map(|r| r.source.as_str()),
        Some("proporcional")
    );
    assert_eq!(proportional.rbt12.as_ref().map(|r| r.cents), Some(12_000_000));
    assert_eq!(line(&proportional, "das").estimated_cents, 45_000);
    assert_eq!(proportional.credits.irrf_cents, 0, "no credits inside the Simples");
    assert!(proportional.warnings.contains(&"cpp_fora_do_das".to_owned()));

    // An override applies only to the month it names: R$ 300.000,00 → 6,3 % → R$ 630,00 in October.
    let current = taxes::profile(f.firm.id).await?;
    let mut update = profile_update(&current);
    update.rbt12_override_cents = Some(30_000_000);
    update.rbt12_override_month = Some("2026-10-01".to_owned());
    taxes::save_profile(f.firm.id, f.admin.id, current.revision, &update).await?;
    let overridden = taxes::compute(f.firm.id, date(2026, 10, 1)).await?;
    assert_eq!(overridden.rbt12.as_ref().map(|r| r.source.as_str()), Some("informado"));
    assert_eq!(line(&overridden, "das").estimated_cents, 63_000);
    assert_eq!(overridden.simples.as_ref().map(|s| s.effective_ppm), Some(63_000));
    let november = taxes::compute(f.firm.id, date(2026, 11, 1)).await?;
    assert_ne!(november.rbt12.as_ref().map(|r| r.source.as_str()), Some("informado"));

    // With history, RBT12 is computed from the previous 12 months: October's R$ 10.000,00.
    let december = taxes::compute(f.firm.id, date(2026, 12, 1)).await?;
    assert_eq!(december.rbt12.as_ref().map(|r| r.cents), Some(1_000_000));
    assert_eq!(december.rbt12.as_ref().map(|r| r.source.as_str()), Some("calculado"));
    assert!(december.warnings.contains(&"rbt12_historico_curto".to_owned()));
    Ok(())
}

#[laravel::test]
async fn lucro_real_is_manual_and_autonomous_lawyers_are_out_of_scope(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_real", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2026-10-01").await?;
    let manual = taxes::compute(f.firm.id, date(2026, 10, 1)).await?;
    assert_eq!(manual.regime, "lucro_real_manual");
    assert!(manual.lines.is_empty());
    assert_eq!(manual.gross_revenue_cents, 1_000_000);
    assert!(manual.warnings.contains(&"apuracao_manual".to_owned()));

    query!("UPDATE firms SET legal_form = 'autonomo_pf', tax_regime = 'carne_leao' WHERE id = {f.firm.id}")
        .update()
        .await?;
    assert!(taxes::compute(f.firm.id, date(2026, 10, 1)).await.is_err());
    let page = app
        .get("/erp/adm/impostos?month=2026-10")
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(page.prop("fiscal.regime"), Some(&serde_json::Value::Null));
    app.post("/erp/adm/impostos/conferencias")
        .acting_as(&f.admin)
        .form([
            ("month", "2026-10".to_owned()),
            ("profile_revision", "1".to_owned()),
            ("computed_sha256", "0".repeat(64)),
        ])
        .await
        .assert_status(422);
    Ok(())
}

#[laravel::test]
async fn conferir_stores_an_immutable_append_only_snapshot(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2026-10-01").await?;
    let month = date(2026, 10, 1);
    let live = taxes::compute(f.firm.id, month).await?;
    let revision = taxes::profile(f.firm.id).await?.revision;

    // A stale profile revision and a digest the member never saw are both 409s.
    assert!(
        taxes::confirm(f.firm.id, f.admin.id, month, revision + 1, &live.digest())
            .await
            .is_err()
    );
    assert!(
        taxes::confirm(f.firm.id, f.admin.id, month, revision, &"0".repeat(64))
            .await
            .is_err()
    );
    // The month in progress cannot be conferido.
    let current = taxes::current_month()?;
    assert!(
        taxes::confirm(f.firm.id, f.admin.id, current, revision, &live.digest())
            .await
            .is_err()
    );

    let id = taxes::confirm(f.firm.id, f.admin.id, month, revision, &live.digest()).await?;
    let rows = taxes::confirmations(f.firm.id, month).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].sequence, rows[0].net_due_cents), (1, 101_800));
    let (_, stored) = taxes::confirmation(f.firm.id, id).await?.expect("snapshot");
    assert_eq!(stored["net_due_cents"], "101800");
    assert_eq!(stored["rule_version"], calc::RULE_VERSION);

    // The same values cannot be conferido twice.
    assert!(
        taxes::confirm(f.firm.id, f.admin.id, month, revision, &live.digest())
            .await
            .is_err()
    );

    // The database refuses to change or remove a snapshot, even with raw SQL.
    assert!(
        query!("UPDATE tax_period_confirmations SET net_due_cents = 0 WHERE id = {id}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("UPDATE tax_period_confirmations SET computed = '{{}}'::jsonb WHERE id = {id}")
            .update()
            .await
            .is_err()
    );
    assert!(
        query!("DELETE FROM tax_period_confirmations WHERE id = {id}")
            .delete()
            .await
            .is_err()
    );
    assert!(query!("TRUNCATE tax_period_confirmations").statement().await.is_err());

    // New data makes the live values differ; a second conferência adds sequence 2 and keeps the first.
    issue_invoice(&f, 500_000, "2026-10-20").await?;
    let changed = taxes::compute(f.firm.id, month).await?;
    assert_ne!(changed.digest(), live.digest());
    taxes::confirm(f.firm.id, f.admin.id, month, revision, &changed.digest()).await?;
    let rows = taxes::confirmations(f.firm.id, month).await?;
    assert_eq!(rows.iter().map(|row| row.sequence).collect::<Vec<_>>(), vec![2, 1]);
    assert_eq!(
        rows[1].computed_sha256,
        live.digest(),
        "the first snapshot is untouched"
    );
    Ok(())
}

#[laravel::test]
async fn profile_saves_need_the_current_revision_and_valid_values(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let current = taxes::profile(f.firm.id).await?;
    assert_eq!(current.revision, 1);
    let mut update = profile_update(&current);
    update.iss_rate_bps = 250;
    assert_eq!(taxes::save_profile(f.firm.id, f.admin.id, 1, &update).await?, 2);
    // A second tab still holding revision 1 is refused and changes nothing.
    update.iss_rate_bps = 300;
    assert!(taxes::save_profile(f.firm.id, f.admin.id, 1, &update).await.is_err());
    assert_eq!(taxes::profile(f.firm.id).await?.iss_rate_bps, 250);
    // Out-of-range values are refused before anything is written.
    update.iss_rate_bps = 900;
    assert!(taxes::save_profile(f.firm.id, f.admin.id, 2, &update).await.is_err());
    update.iss_rate_bps = 250;
    update.das_due_day = 32;
    assert!(taxes::save_profile(f.firm.id, f.admin.id, 2, &update).await.is_err());
    update.das_due_day = 20;
    update.rbt12_override_cents = Some(100);
    assert!(
        taxes::save_profile(f.firm.id, f.admin.id, 2, &update).await.is_err(),
        "an override needs its month"
    );
    // Every firm has exactly one profile row.
    let count = query!("SELECT COUNT(*) FROM firm_tax_profiles WHERE firm_id = {f.firm.id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(count, Some(1));
    Ok(())
}

async fn grant(profile_user: &User, firm_id: i64, key: &str) -> laravel::Result<()> {
    let profile_id =
        query!("SELECT profile_id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {profile_user.id}")
            .scalar::<i64>()
            .await?
            .expect("membership");
    let permission_id = query!("SELECT id FROM permissions WHERE key = {key}")
        .scalar::<i64>()
        .await?
        .expect("permission");
    query!("INSERT INTO profile_permission (profile_id, permission_id) VALUES ({profile_id}, {permission_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;
    Ok(())
}

#[laravel::test]
async fn permissions_gate_the_page_the_profile_the_snapshot_and_the_csv(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2026-10-01").await?;

    // A member without the permissions sees nothing and changes nothing.
    app.get("/erp/adm/impostos")
        .acting_as(&f.colaborador)
        .await
        .assert_status(403);
    app.get("/erp/adm/impostos/config")
        .acting_as(&f.colaborador)
        .await
        .assert_status(403);
    app.get("/erp/adm/impostos/exportacao?month=2026-10")
        .acting_as(&f.colaborador)
        .await
        .assert_status(403);
    app.post("/erp/adm/impostos/conferencias")
        .acting_as(&f.colaborador)
        .form([
            ("month", "2026-10".to_owned()),
            ("profile_revision", "1".to_owned()),
            ("computed_sha256", "0".repeat(64)),
        ])
        .await
        .assert_status(403);

    // Viewing is not managing, and the CSV also needs the export permission.
    grant(&f.colaborador, f.firm.id, "impostos.ver").await?;
    app.get("/erp/adm/impostos?month=2026-10")
        .acting_as(&f.colaborador)
        .await
        .assert_ok();
    app.get("/erp/adm/impostos/config")
        .acting_as(&f.colaborador)
        .await
        .assert_status(403);
    app.get("/erp/adm/impostos/exportacao?month=2026-10")
        .acting_as(&f.colaborador)
        .await
        .assert_status(403);

    // The administrator sees the estimate, the disclaimer and the private cache headers.
    let page = app
        .get("/erp/adm/impostos?month=2026-10")
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_inertia();
    assert_eq!(page.prop("computation.net_due_cents").unwrap(), "101800");
    assert_eq!(
        page.prop("disclaimer").unwrap(),
        "Estimativa — confirme com seu contador."
    );
    let digest = page.prop("computed_sha256").unwrap().as_str().unwrap().to_owned();
    let revision = page.prop("profile_revision").unwrap().as_i64().unwrap();

    // Conferir over HTTP: a stale revision is 409, the right values redirect to the snapshot.
    app.post("/erp/adm/impostos/conferencias")
        .acting_as(&f.admin)
        .form([
            ("month", "2026-10".to_owned()),
            ("profile_revision", (revision + 3).to_string()),
            ("computed_sha256", digest.clone()),
        ])
        .await
        .assert_status(409);
    app.post("/erp/adm/impostos/conferencias")
        .acting_as(&f.admin)
        .form([
            ("month", "2026-10".to_owned()),
            ("profile_revision", revision.to_string()),
            ("computed_sha256", digest),
        ])
        .await
        .assert_redirect();
    Ok(())
}

#[laravel::test]
async fn profile_form_saves_and_a_stale_tab_is_a_409(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let form = |revision: i64, iss: &str| -> Vec<(&'static str, String)> {
        vec![
            ("revision", revision.to_string()),
            ("simples_annex", "IV".to_owned()),
            ("rbt12_override_brl", String::new()),
            ("rbt12_override_month", String::new()),
            ("iss_mode", "aliquota".to_owned()),
            ("iss_rate_percent", iss.to_owned()),
            ("iss_fixed_per_professional_brl", "0,00".to_owned()),
            ("iss_professionals_count", "1".to_owned()),
            ("presumption_percent", "32".to_owned()),
            ("irpj_percent", "15".to_owned()),
            ("irpj_additional_percent", "10".to_owned()),
            ("irpj_additional_threshold_brl", "20.000,00".to_owned()),
            ("csll_percent", "9".to_owned()),
            ("pis_percent", "0,65".to_owned()),
            ("cofins_percent", "3".to_owned()),
            ("das_due_day", "20".to_owned()),
            ("darf_due_day", "25".to_owned()),
            ("iss_due_day", "10".to_owned()),
            ("pessoa_juridica_irrf_percent", "1,5".to_owned()),
            ("pessoa_juridica_csrf_percent", "4,65".to_owned()),
            ("pessoa_juridica_iss_retido", "false".to_owned()),
            ("pessoa_fisica_irrf_percent", "0".to_owned()),
            ("pessoa_fisica_csrf_percent", "0".to_owned()),
            ("pessoa_fisica_iss_retido", "false".to_owned()),
            ("orgao_publico_irrf_percent", "1,5".to_owned()),
            ("orgao_publico_csrf_percent", "4,65".to_owned()),
            ("orgao_publico_iss_retido", "false".to_owned()),
        ]
    };
    app.post("/erp/adm/impostos/config")
        .acting_as(&f.admin)
        .form(form(1, "2,5"))
        .await
        .assert_redirect();
    assert_eq!(taxes::profile(f.firm.id).await?.iss_rate_bps, 250);
    app.post("/erp/adm/impostos/config")
        .acting_as(&f.admin)
        .form(form(1, "3"))
        .await
        .assert_status(409);
    assert_eq!(taxes::profile(f.firm.id).await?.iss_rate_bps, 250);
    app.post("/erp/adm/impostos/config")
        .acting_as(&f.colaborador)
        .form(form(2, "3"))
        .await
        .assert_status(403);
    Ok(())
}

async fn second_firm_admin() -> laravel::Result<(Firm, User)> {
    let firm = create!(Firm::factory() { name: "Outro Escritório", slug: "outro-escritorio" }).await?;
    let admin = create!(User::factory() { email: "admin-b@outro.com.br" }).await?;
    let profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("profile");
    create!(FirmUser {
        firm_id: firm.id,
        user_id: admin.id,
        profile_id: profile.id,
        active: true
    })
    .await?;
    Ok((firm, admin))
}

#[laravel::test]
async fn another_firm_never_sees_or_reaches_a_snapshot(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2026-10-01").await?;
    let month = date(2026, 10, 1);
    let live = taxes::compute(f.firm.id, month).await?;
    let revision = taxes::profile(f.firm.id).await?.revision;
    let id = taxes::confirm(f.firm.id, f.admin.id, month, revision, &live.digest()).await?;

    let (other, other_admin) = second_firm_admin().await?;
    assert!(taxes::confirmation(other.id, id).await?.is_none());
    assert!(taxes::confirmations(other.id, month).await?.is_empty());
    app.get(format!("/erp/adm/impostos?conferencia={id}"))
        .acting_as(&other_admin)
        .await
        .assert_status(404);
    // The other firm's own estimate holds none of this firm's revenue.
    let other_page = app
        .get("/erp/adm/impostos?month=2026-10")
        .acting_as(&other_admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(other_page.prop("computation.gross_revenue_cents").unwrap(), "0");
    assert_eq!(other_page.prop("profile_revision").unwrap().as_i64(), Some(1));
    Ok(())
}

#[laravel::test]
async fn csv_is_guarded_neutralised_and_audited(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2026-10-01").await?;
    let response = app
        .get("/erp/adm/impostos/exportacao?month=2026-10")
        .acting_as(&f.admin)
        .await;
    response
        .assert_ok()
        .assert_header_contains("content-disposition", "attachment")
        .assert_header("cache-control", "private, no-store")
        .assert_header("x-content-type-options", "nosniff");
    let body = response.text();
    assert!(body.starts_with("periodo,regime,"));
    assert!(body.contains("\"IRPJ\",320000,150000,48000,15000,33000,\"2026-11-25\""));
    assert!(body.contains("não conferido"));
    assert!(body.contains("estimativa — confirme com seu contador"));
    let logged = query!("SELECT COUNT(*) FROM export_logs WHERE firm_id = {f.firm.id} AND export_kind = 'taxes_month'")
        .scalar::<i64>()
        .await?;
    assert_eq!(logged, Some(1));

    // A cell that starts like a formula is neutralised by the same writer every finance export uses.
    assert_eq!(
        app::services::export_guard::csv_cell("=HYPERLINK(\"x\")"),
        "\"'=HYPERLINK(\"\"x\"\")\""
    );

    // Other months and a malformed month never leak or crash.
    app.get("/erp/adm/impostos/exportacao?month=2026-13")
        .acting_as(&f.admin)
        .await
        .assert_redirect();
    Ok(())
}

#[laravel::test]
async fn member_removal_keeps_the_snapshots_and_drops_the_user_id(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2026-10-01").await?;
    let month = date(2026, 10, 1);
    let live = taxes::compute(f.firm.id, month).await?;
    let revision = taxes::profile(f.firm.id).await?.revision;
    let id = taxes::confirm(f.firm.id, f.admin.id, month, revision, &live.digest()).await?;
    let mut update = profile_update(&taxes::profile(f.firm.id).await?);
    update.iss_rate_bps = 200;
    taxes::save_profile(f.firm.id, f.admin.id, revision, &update).await?;

    with_erasure(async || {
        taxes::pseudonymize_member_in(f.firm.id, f.admin.id, "membro-removido").await?;
        Ok(())
    })
    .await?;

    let row = query!("SELECT confirmed_by_user_id, confirmed_by_pseudonym, net_due_cents FROM tax_period_confirmations WHERE id = {id}")
        .select_one_as::<(Option<i64>, Option<String>, i64)>()
        .await?
        .expect("snapshot survives");
    assert_eq!(row, (None, Some("membro-removido".to_owned()), 101_800));
    let editor = query!("SELECT updated_by_user_id FROM firm_tax_profiles WHERE firm_id = {f.firm.id}")
        .scalar::<Option<i64>>()
        .await?
        .flatten();
    assert_eq!(editor, None);
    assert_eq!(
        taxes::confirmations(f.firm.id, month).await?[0].confirmed_by.as_deref(),
        Some("membro-removido")
    );
    // Nothing but the actor may change, even now.
    assert!(
        query!("UPDATE tax_period_confirmations SET net_due_cents = 1 WHERE id = {id}")
            .update()
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn the_invoice_preview_equals_what_emission_stores(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    // Today's date decides the preview; emit with today's date so the CSRF accumulation month matches.
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let entry = approved_entry(f.firm.id, f.admin.id, f.case.id, 1_000_000).await?;
    let competence = format!("{}-01", &today[..7]);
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

    let preview = invoicing::preview_withholding(f.firm.id, draft)
        .await?
        .expect("draft preview");
    let category_id = category(f.firm.id, "honorarios_contratuais").await?;
    invoicing::emit(f.firm.id, draft, category_id, "2099-12-31", &today, f.admin.id).await?;
    let stored = query!(
        "SELECT gross_cents,irrf_cents,csrf_cents,iss_cents FROM invoices WHERE firm_id = {f.firm.id} AND id = {draft}"
    )
    .select_one_as::<(i64, i64, i64, i64)>()
    .await?
    .expect("invoice");
    assert_eq!(
        (
            preview.gross_cents.as_str(),
            preview.irrf_cents.as_str(),
            preview.csrf_cents.as_str(),
            preview.iss_cents.as_str()
        ),
        (
            stored.0.to_string().as_str(),
            stored.1.to_string().as_str(),
            stored.2.to_string().as_str(),
            stored.3.to_string().as_str()
        )
    );
    assert_eq!((stored.1, stored.2), (15_000, 46_500));
    // Once issued, a draft preview no longer exists.
    assert!(invoicing::preview_withholding(f.firm.id, draft).await?.is_none());

    // The invoicing page carries the preview of a new draft.
    let entry = approved_entry(f.firm.id, f.admin.id, f.case.id, 200_000).await?;
    let second = invoicing::create_draft(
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
    let page = app
        .get("/erp/financeiro/faturamento")
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(
        page.prop(&format!("withholding_previews.{second}.gross_cents"))
            .unwrap(),
        "200000"
    );
    Ok(())
}

#[laravel::test]
async fn seeded_profiles_cover_every_firm_and_defaults_match_the_documented_ones(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let profile = taxes::profile(f.firm.id).await?;
    assert_eq!(
        (
            profile.simples_annex.as_str(),
            profile.presumption_bps,
            profile.irpj_bps,
            profile.irpj_additional_bps
        ),
        ("IV", 3200, 1500, 1000)
    );
    assert_eq!(
        (
            profile.csll_bps,
            profile.pis_bps,
            profile.cofins_bps,
            profile.iss_rate_bps
        ),
        (900, 65, 300, 500)
    );
    assert_eq!((profile.das_due_day, profile.darf_due_day), (20, 25));
    let defaults: serde_json::Value = serde_json::from_str(&profile.withholding_defaults).expect("json");
    assert_eq!(
        defaults["pessoa_juridica"],
        json!({"irrf_bps": 150, "csrf_bps": 465, "iss_retido": false})
    );
    let missing = query!(
        "SELECT COUNT(*) FROM firms f WHERE NOT EXISTS (SELECT 1 FROM firm_tax_profiles p WHERE p.firm_id = f.id)"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(missing, Some(0));
    Ok(())
}
