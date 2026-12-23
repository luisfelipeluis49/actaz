//! The firm's one ISS rate: who changes it, what is refused, and how the two old rates became one (#473, ADR 0086).

use app::services::nfse;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::fixtures::{national_fixture, national_settings, set_iss};
use super::lifecycle_and_http::seeded_firm_and_admin;
use super::recheck_high::create_non_admin_member;

#[path = "../../database/migrations/2026_12_23_004950_add_tax_rules_from_2027.rs"]
mod tax_rules_from_2027;

const SETTINGS: &str = "/erp/financeiro/faturamento/configuracoes";

type Stored = (Option<i32>, bool, bool, Option<String>);

async fn stored(firm_id: i64) -> laravel::Result<Stored> {
    Ok(db::query!(
        "SELECT iss_rate_bps, iss_withheld, iss_fixo, array_to_string(iss_rate_options, ',') FROM firms WHERE id = {firm_id}"
    )
    .select_one_as::<Stored>()
    .await?
    .expect("firm"))
}

fn body(rate: &str, withheld: bool) -> Value {
    json!({ "iss_rate_percent": rate, "iss_withheld": withheld, "iss_fixo": false })
}

#[laravel::test]
async fn an_administrator_saves_the_rate_and_an_open_preview_becomes_old(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    let before = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id)
        .await?
        .settings_revision;
    app.patch(SETTINGS)
        .acting_as(&fx.admin)
        .json(body("2.79", true))
        .await
        .assert_redirect();
    assert_eq!(stored(fx.firm.id).await?, (Some(279), true, false, None));
    let after = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id)
        .await?
        .settings_revision;
    assert!(after > before);
    let log = db::query!(
        "SELECT metadata FROM activity_log WHERE firm_id = {fx.firm.id} AND action = 'finance.invoice.iss_settings_updated'"
    )
    .scalar::<Value>()
    .await?
    .expect("log");
    assert_eq!(log["before"]["iss_rate_bps"], json!(500));
    assert_eq!(log["after"]["iss_rate_bps"], json!(279));

    for wrong in ["5.01", "0", "9.99", "abc", ""] {
        app.patch(SETTINGS)
            .acting_as(&fx.admin)
            .json(body(wrong, true))
            .await
            .assert_invalid(&["iss_rate_percent"]);
    }
    assert_eq!(stored(fx.firm.id).await?.0, Some(279));
    Ok(())
}

async fn finance_manager(firm_id: i64) -> laravel::Result<app::models::User> {
    let colleague = create_non_admin_member(firm_id).await?;
    db::query!(
        "INSERT INTO profile_permission (profile_id, permission_id)
         SELECT m.profile_id, p.id FROM firm_user m, permissions p
         WHERE m.firm_id = {firm_id} AND m.user_id = {colleague.id} AND p.key = 'finance.manage' ON CONFLICT DO NOTHING"
    )
    .insert()
    .await?;
    Ok(colleague)
}

/// The note calculates with the rate, and turning `iss_withheld` off has the effect of a 0% rate:
/// only an administrator changes either of them.
#[laravel::test]
async fn a_finance_manager_changes_the_rest_and_never_the_rate_or_withholding(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    let colleague = finance_manager(fx.firm.id).await?;
    app.patch(SETTINGS)
        .acting_as(&colleague)
        .json(body("2.00", false))
        .await
        .assert_invalid(&["iss_rate_percent"]);
    // Non-admin toggling `iss_withheld` on (false -> true) is forbidden (403).
    app.patch(SETTINGS)
        .acting_as(&colleague)
        .json(body("5.00", true))
        .await
        .assert_status(403);
    // Admin turns `iss_withheld` on; non-admin trying to turn it back off (true -> false) also gets 403.
    app.patch(SETTINGS)
        .acting_as(&fx.admin)
        .json(body("5.00", true))
        .await
        .assert_redirect();
    app.patch(SETTINGS)
        .acting_as(&colleague)
        .json(body("5.00", false))
        .await
        .assert_status(403);
    // Non-admin keeping rate and `iss_withheld` unchanged can still toggle `iss_fixo`.
    app.patch(SETTINGS)
        .acting_as(&colleague)
        .json(json!({ "iss_rate_percent": "5.00", "iss_withheld": true, "iss_fixo": true }))
        .await
        .assert_redirect();
    assert_eq!(stored(fx.firm.id).await?, (Some(500), true, true, None));
    Ok(())
}

/// The shape before the migration. `invoiced` and `noted` are the two rates a firm could type.
async fn restore_old_shape(firms: &[(i64, i32, Option<i32>)]) -> laravel::Result<()> {
    db::transaction(async |tx| {
        for sql in [
            "ALTER TABLE firms DROP COLUMN iss_rate_bps, DROP COLUMN iss_withheld, DROP COLUMN iss_rate_options,
                ADD COLUMN iss_retention_bps INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE firm_nfse_settings ADD COLUMN iss_rate_bps INTEGER",
            "ALTER TABLE contacts DROP COLUMN is_simples_nacional",
            "ALTER TABLE invoices DROP CONSTRAINT invoices_contributions_calculated, DROP COLUMN csll_cents,
                DROP COLUMN contributions_calculated, ADD COLUMN csrf_cumulative_cents BIGINT NOT NULL DEFAULT 0",
        ] {
            tx.query(sql).statement().await?;
        }
        for (firm_id, invoiced, noted) in firms {
            tx.query("UPDATE firms SET iss_retention_bps = $1 WHERE id = $2")
                .bind(*invoiced)
                .bind(*firm_id)
                .update()
                .await?;
            tx.query("UPDATE firm_nfse_settings SET iss_rate_bps = $1 WHERE firm_id = $2")
                .bind(*noted)
                .bind(*firm_id)
                .update()
                .await?;
        }
        tax_rules_from_2027::migrate(tx).await
    })
    .await
}

#[laravel::test]
async fn two_old_rates_become_one_or_both_stay_in_sight(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    // Rate of the invoice (0 meant "not withheld"), rate of the note, and what is left of them.
    let cases: [(i32, Option<i32>, Stored); 7] = [
        (500, Some(500), (Some(500), true, false, None)),
        (0, Some(290), (Some(290), false, false, None)),
        (0, Some(0), (None, false, false, None)),
        (200, None, (Some(200), true, false, None)),
        (500, Some(200), (None, true, false, Some("500,200".to_owned()))),
        (600, None, (None, true, false, Some("600".to_owned()))),
        (900, Some(500), (None, true, false, Some("900,500".to_owned()))),
    ];
    let mut firms = Vec::new();
    for (invoiced, noted, expected) in cases {
        let (firm, admin) = seeded_firm_and_admin().await?;
        nfse::save_settings(&firm, &admin, national_settings()).await?;
        firms.push(((firm.id, invoiced, noted), expected));
    }
    let old: Vec<_> = firms.iter().map(|(firm, _)| *firm).collect();
    restore_old_shape(&old).await?;
    for ((firm_id, ..), expected) in &firms {
        assert_eq!(&stored(*firm_id).await?, expected);
    }
    an_issued_invoice_kept_its_amounts(fx.invoice_id).await
}

async fn an_issued_invoice_kept_its_amounts(invoice_id: i64) -> laravel::Result<()> {
    let amounts = db::query!(
        "SELECT gross_cents, net_cents, csll_cents, contributions_calculated FROM invoices WHERE id = {invoice_id}"
    )
    .select_one_as::<(i64, i64, i64, bool)>()
    .await?;
    assert_eq!(amounts, Some((100_000, 100_000, 0, true)));
    for change in [
        "UPDATE invoices SET csll_cents = 1 WHERE id = $1",
        "UPDATE invoices SET contributions_calculated = FALSE WHERE id = $1",
    ] {
        let changed = db::transaction(async |tx| tx.query(change).bind(invoice_id).update().await).await;
        assert!(changed.is_err(), "{change}");
    }
    Ok(())
}

/// The choice is asked for until an administrator gives it.
#[laravel::test]
async fn the_page_shows_both_old_rates_until_one_is_chosen(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    set_iss(fx.firm.id, None, true).await?;
    db::query!("UPDATE firms SET iss_rate_options = ARRAY[500, 200] WHERE id = {fx.firm.id}")
        .update()
        .await?;
    let options = async || {
        let page = app
            .get("/erp/financeiro/faturamento")
            .acting_as(&fx.admin)
            .await
            .assert_ok()
            .assert_inertia();
        page.prop("iss_rate_options").expect("options").clone()
    };
    assert_eq!(options().await, json!([500, 200]));
    app.patch(SETTINGS)
        .acting_as(&fx.admin)
        .json(body("2.00", true))
        .await
        .assert_redirect();
    assert_eq!(options().await, json!([]));
    assert_eq!(stored(fx.firm.id).await?, (Some(200), true, false, None));
    Ok(())
}
