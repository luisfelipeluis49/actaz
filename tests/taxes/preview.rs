use super::{Fixture, approved_entry, category, fixture, set_regime};
use app::services::invoicing;
use app::services::taxes::{self};
use laravel::db::query;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn the_invoice_preview_equals_what_emission_stores(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    // Today's date decides the preview; emit with today's date so the CSRF accumulation month matches.
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let competence = format!("{}-01", &today[..7]);
    let draft = draft_for(&f, 1_000_000, &competence).await?;
    assert_preview_equals_stored(&f, draft, &today).await?;
    // Once issued, a draft preview no longer exists.
    assert!(invoicing::preview_withholding(f.firm.id, draft).await?.is_none());

    // The invoicing page carries the preview of a new draft.
    let second = draft_for(&f, 200_000, &competence).await?;
    assert_invoicing_page_previews(&app, &f, second).await;
    Ok(())
}

async fn draft_for(f: &Fixture, cents: i64, competence: &str) -> laravel::Result<i64> {
    let entry = approved_entry(f.firm.id, f.admin.id, f.case.id, cents).await?;
    invoicing::create_draft(
        f.firm.id,
        f.client.id,
        &[entry],
        competence,
        false,
        None,
        None,
        f.admin.id,
    )
    .await
}

async fn assert_preview_equals_stored(f: &Fixture, draft: i64, today: &str) -> laravel::Result<()> {
    let preview = invoicing::preview_withholding(f.firm.id, draft)
        .await?
        .expect("draft preview");
    let category_id = category(f.firm.id, "honorarios_contratuais").await?;
    invoicing::emit(f.firm.id, draft, category_id, "2099-12-31", today, f.admin.id).await?;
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
    Ok(())
}

async fn assert_invoicing_page_previews(app: &Application, f: &Fixture, second: i64) {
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
}

#[laravel::test]
async fn seeded_profiles_cover_every_firm_and_defaults_match_the_documented_ones(
    _: Application,
) -> laravel::Result<()> {
    let f = fixture().await?;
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
