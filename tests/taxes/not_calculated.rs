//! A month without an estimate says why, and never shows zero as if nothing were due.

use super::{date, fixture, issue_invoice, set_regime};
use app::services::nfse::{self, TaxStartOverride};
use app::services::taxes::{self};
use laravel::db::{self, query};
use laravel::testing::prelude::*;

#[allow(dead_code)]
#[path = "../../database/migrations/2026_12_23_004960_estimate_taxes_from_2027.rs"]
mod estimate_from_2027;

async fn reason(firm_id: i64, year: i16, month: i8) -> laravel::Result<Option<String>> {
    Ok(taxes::compute(firm_id, date(year, month, 1)).await?.not_calculated)
}

/// One date decides, for every regime. The plenary of the Supreme Court may still move it.
#[laravel::test]
async fn months_before_the_rules_are_not_calculated_and_follow_the_one_date(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let early = Some("antes_do_inicio".to_owned());
    for regime in ["lucro_presumido", "simples_nacional", "lucro_real"] {
        set_regime(f.firm.id, regime, "competencia").await?;
        assert_eq!(reason(f.firm.id, 2027, 2).await?, early, "{regime}");
        assert_eq!(reason(f.firm.id, 2027, 3).await?, None, "{regime}");
    }
    app.resolve::<TaxStartOverride>().await.set("2027-05-01");
    assert_eq!(reason(f.firm.id, 2027, 4).await?, early);
    assert_eq!(reason(f.firm.id, 2027, 5).await?, None);
    app.resolve::<TaxStartOverride>().await.set("2027-01-01");
    assert_eq!(reason(f.firm.id, 2027, 1).await?, None);
    assert_eq!(reason(f.firm.id, 2026, 12).await?, early);
    Ok(())
}

#[laravel::test]
async fn a_month_without_an_estimate_cannot_be_confirmed(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2027-02-01").await?;
    let live = taxes::compute(f.firm.id, date(2027, 2, 1)).await?;
    assert_eq!(live.gross_revenue_cents, 1_000_000, "the revenue is known");
    assert!(live.lines.is_empty());

    let page = app
        .get("/erp/adm/impostos?month=2027-02")
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(page.prop("computation.not_calculated").unwrap(), "antes_do_inicio");
    assert_eq!(page.prop("can_confirm"), Some(&serde_json::Value::Bool(false)));
    assert_eq!(page.prop("rules_start").unwrap(), nfse::tax_start().await?.date());
    // Even with a stale/arbitrary digest, an uncalculated month returns 422 rather than 409.
    for digest in [live.digest(), "0".repeat(64)] {
        app.post("/erp/adm/impostos/conferencias")
            .acting_as(&f.admin)
            .form([
                ("month", "2027-02".to_owned()),
                ("profile_revision", "1".to_owned()),
                ("computed_sha256", digest),
            ])
            .await
            .assert_status(422);
    }
    assert!(taxes::confirmations(f.firm.id, date(2027, 2, 1)).await?.is_empty());
    assert_not_calculated_csv(&app, &f).await;
    Ok(())
}

async fn assert_not_calculated_csv(app: &Application, f: &super::Fixture) {
    let csv = app
        .get("/erp/adm/impostos/exportacao?month=2027-02")
        .acting_as(&f.admin)
        .await;
    csv.assert_ok();
    let body = csv.text();
    let rows: Vec<_> = body.trim_end().lines().map(|row| row.split(',').count()).collect();
    assert_eq!(rows.len(), 2, "{body}");
    assert_eq!(rows[0], rows[1], "{body}");
    assert!(body.contains("não calculado"), "{body}");
}

/// Moving the start date past an already-confirmed month keeps the stored snapshot and its digest untouched.
#[laravel::test]
async fn historical_confirmed_month_stays_untouched_when_before_start_date(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2027-03-01").await?;
    let march = date(2027, 3, 1);
    let calculated = taxes::compute(f.firm.id, march).await?;
    let original_digest = calculated.digest();
    let revision = taxes::profile(f.firm.id).await?.revision;
    let id = taxes::confirm(f.firm.id, f.admin.id, march, revision, &original_digest).await?;

    // Move tax_start past March: live March is now not calculated, while the confirmed snapshot stays readable.
    app.resolve::<TaxStartOverride>().await.set("2027-05-01");
    let live = taxes::compute(f.firm.id, march).await?;
    assert_eq!(live.not_calculated.as_deref(), Some("antes_do_inicio"));
    let (row, stored) = taxes::confirmation(f.firm.id, id).await?.expect("historical snapshot");
    assert_eq!(row.computed_sha256, original_digest);
    assert_eq!(stored["net_due_cents"], calculated.net_due_cents.to_string());
    let (csv, rows) = taxes::month_csv(f.firm.id, march).await?;
    assert_eq!(rows, 1);
    assert!(csv.contains("conferido anteriormente #1"), "{csv}");
    assert!(csv.contains("não calculado"), "{csv}");
    Ok(())
}

#[laravel::test]
async fn a_missing_answer_or_year_is_named(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    assert_eq!(reason(f.firm.id, 2029, 1).await?.as_deref(), Some("ano_sem_aliquotas"));
    query!("UPDATE firm_nfse_settings SET ibscbs_reduction_confirmed_at = NULL WHERE firm_id = {f.firm.id}")
        .update()
        .await?;
    assert_eq!(
        reason(f.firm.id, 2027, 6).await?.as_deref(),
        Some("sem_resposta_reducao")
    );
    query!("UPDATE firms SET iss_rate_bps = NULL WHERE id = {f.firm.id}")
        .update()
        .await?;
    assert_eq!(reason(f.firm.id, 2027, 6).await?.as_deref(), Some("sem_aliquota_iss"));
    set_regime(f.firm.id, "simples_nacional", "competencia").await?;
    assert_eq!(reason(f.firm.id, 2028, 12).await?, None);
    assert_eq!(reason(f.firm.id, 2029, 1).await?.as_deref(), Some("ano_sem_aliquotas"));
    Ok(())
}

/// The tax profile had its own ISS rate. What somebody typed there is kept in sight when it differs.
#[laravel::test]
async fn a_rate_typed_in_the_old_profile_is_not_lost(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    // Rate of the firm, old rates in sight, rate and revision of the profile, and what is left.
    let cases = [
        ((Some(500), None), (200, 2), (None, Some("500,200"))),
        ((None, None), (200, 2), (None, Some("200"))),
        ((None, Some("{500,300}")), (200, 2), (None, Some("500,300,200"))),
        ((None, Some("{500,200}")), (200, 2), (None, Some("500,200"))),
        ((Some(200), None), (200, 2), (Some(200), None)),
        ((Some(200), None), (500, 2), (Some(200), None)),
        ((Some(500), None), (200, 1), (Some(500), None)),
    ];
    for ((rate, options), (typed, revision), (left, shown)) in cases {
        let kept = migrate_rate(f.firm.id, rate, options, typed, revision).await?;
        assert_eq!(
            kept,
            (left, shown.map(str::to_owned)),
            "{rate:?} {options:?} {typed} {revision}"
        );
    }
    Ok(())
}

async fn migrate_rate(
    firm_id: i64,
    rate: Option<i32>,
    options: Option<&'static str>,
    typed: i32,
    revision: i64,
) -> laravel::Result<(Option<i32>, Option<String>)> {
    query!("UPDATE firms SET iss_rate_bps = {rate}, iss_rate_options = {options}::text::int[] WHERE id = {firm_id}")
        .update()
        .await?;
    db::transaction(async |tx| {
        tx.query(
            "ALTER TABLE firm_tax_profiles ADD COLUMN iss_mode TEXT NOT NULL DEFAULT 'aliquota',
                ADD COLUMN iss_rate_bps INTEGER NOT NULL DEFAULT 500",
        )
        .statement()
        .await?;
        tx.query("UPDATE firm_tax_profiles SET iss_rate_bps = $1, revision = $2 WHERE firm_id = $3")
            .bind(typed)
            .bind(revision)
            .bind(firm_id)
            .update()
            .await?;
        estimate_from_2027::keep_typed_iss_rates(tx).await?;
        tx.query("ALTER TABLE firm_tax_profiles DROP COLUMN iss_mode, DROP COLUMN iss_rate_bps")
            .statement()
            .await?;
        Ok(())
    })
    .await?;
    Ok(
        query!("SELECT iss_rate_bps, array_to_string(iss_rate_options, ',') FROM firms WHERE id = {firm_id}")
            .select_one_as::<(Option<i32>, Option<String>)>()
            .await?
            .expect("firm"),
    )
}
