use std::collections::BTreeMap;

use laravel::auth::Authenticated;
use laravel::db::query;
use laravel::inertia::{Page, props};
use laravel::prelude::*;
use laravel::{db, inertia};

use super::report::report_warning;
use super::support::{clean_required, parse_rate_brl, require_admin};
use super::{BillingConfigProps, CaseOption, MemberRate, RateBand, RateOverrideProp};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::sealed_case_view::SURFACE_TIMESHEET;
use crate::models::{LegalCase, SealedCaseView, User};
use crate::services::crm_funnel::field_error;
use crate::services::nfse;

pub async fn rates(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_admin(&user, ctx.firm.id).await?;
    let bands = query!("SELECT id, code, name FROM rate_bands WHERE firm_id = {ctx.firm.id} ORDER BY id")
        .select_as::<RateBand>()
        .await?;
    let members = query!(
        "SELECT fu.id, u.name, fu.default_hourly_rate_cents::text AS default_hourly_rate_cents, rb.id AS rate_band_id
         FROM firm_user fu JOIN users u ON u.id = fu.user_id JOIN rate_bands rb ON rb.firm_id = fu.firm_id AND rb.id = fu.rate_band_id
         WHERE fu.firm_id = {ctx.firm.id} AND fu.active ORDER BY u.name, fu.id"
    ).select_as::<MemberRate>().await?;
    let cases = query!(
        "SELECT id, title FROM legal_cases WHERE firm_id = {ctx.firm.id} AND status IN ('active','suspended') ORDER BY title, id"
    )
    .select_as::<CaseOption>()
    .await?;
    let mut visible_cases = Vec::new();
    for case in cases {
        if LegalCase::can_view_id(user.id, ctx.firm.id, Some(case.id)).await? {
            visible_cases.push(case);
        }
    }
    let notice = nfse::fee_tax_notice(ctx.firm.id).await?;
    Ok(inertia::render(
        "Erp/Timesheets/Rates",
        props! { firm => ctx.firm, bands => bands, members => members, cases => visible_cases, fee_tax_notice => notice },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
struct RateBandPayload {
    rate_band_id: Option<i64>,
    code: Option<String>,
    name: Option<String>,
}

pub async fn save_rate_band(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_admin(&user, ctx.firm.id).await?;
    let payload: RateBandPayload = request.parse()?;
    let firm_id = ctx.firm.id;
    if let Some(id) = payload.rate_band_id {
        update_rate_band(firm_id, id, &payload).await?;
    } else {
        insert_rate_band(firm_id, &payload).await?;
    }
    Ok(Redirect::to("/erp/horas/tarifas"))
}

async fn update_rate_band(firm_id: i64, id: i64, payload: &RateBandPayload) -> laravel::Result<()> {
    let exists = query!("SELECT EXISTS(SELECT 1 FROM rate_bands WHERE firm_id = {firm_id} AND id = {id})")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !exists {
        return Err(laravel::abort(404));
    }
    let name = clean_required(payload.name.as_deref(), "name", 100)?;
    query!("UPDATE rate_bands SET name = {name} WHERE firm_id = {firm_id} AND id = {id}")
        .update()
        .await?;
    Ok(())
}

async fn insert_rate_band(firm_id: i64, payload: &RateBandPayload) -> laravel::Result<()> {
    let name = clean_required(payload.name.as_deref(), "name", 100)?;
    let code = payload.code.as_deref().unwrap_or_default().trim();
    if code.is_empty()
        || code.len() > 48
        || !code
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return Err(field_error(
            "code",
            "Use um código único com letras minúsculas, números e sublinhado.",
        ));
    }
    let collision = query!("SELECT EXISTS(SELECT 1 FROM rate_bands WHERE firm_id = {firm_id} AND code = {code})")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if collision {
        return Err(field_error("code", "Já existe uma faixa com esse código."));
    }
    query!("INSERT INTO rate_bands (firm_id, code, name) VALUES ({firm_id}, {code}, {name})")
        .insert()
        .await?;
    Ok(())
}

/// Unknown fields are refused: a page opened before the rates were typed in reais sends them in cents under other names,
/// and ignoring those would erase the stored rate.
#[laravel::input]
#[serde(deny_unknown_fields)]
#[validate(authenticated)]
struct MemberRatePayload {
    membership_id: Option<i64>,
    rate_band_id: Option<i64>,
    /// In reais, as typed: `1.500,00`.
    hourly_rate_brl: Option<String>,
}

pub async fn update_member_rate(
    Authenticated(user): Authenticated<User>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_admin(&user, ctx.firm.id).await?;
    let payload: MemberRatePayload = request.parse()?;
    let member = payload
        .membership_id
        .ok_or_else(|| field_error("membership_id", "Selecione o membro."))?;
    let member_exists =
        query!("SELECT EXISTS(SELECT 1 FROM firm_user WHERE firm_id = {ctx.firm.id} AND id = {member})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
    if !member_exists {
        return Err(laravel::abort(404));
    }
    let band = payload
        .rate_band_id
        .ok_or_else(|| field_error("rate_band_id", "Selecione a faixa."))?;
    let band_exists = query!("SELECT EXISTS(SELECT 1 FROM rate_bands WHERE firm_id = {ctx.firm.id} AND id = {band})")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !band_exists {
        return Err(laravel::abort(404));
    }
    let rate = parse_rate_brl(payload.hourly_rate_brl.as_deref(), "hourly_rate_brl")?;
    query!("UPDATE firm_user SET rate_band_id = {band}, default_hourly_rate_cents = {rate}, updated_at = now() WHERE firm_id = {ctx.firm.id} AND id = {member}")
        .update().await?;
    Ok(Redirect::to("/erp/horas/tarifas"))
}

pub async fn billing_config(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_admin(&user, ctx.firm.id).await?;
    let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    SealedCaseView::record(user.id, &case, SURFACE_TIMESHEET).await?;
    let config = query!("SELECT billing_mode, blended_rate_cents::text AS blended_rate_cents, mask_rates FROM case_billing_configs WHERE firm_id = {ctx.firm.id} AND legal_case_id = {case_id}")
        .select_as::<BillingConfigProps>().await?.into_iter().next();
    let bands = query!("SELECT id, code, name FROM rate_bands WHERE firm_id = {ctx.firm.id} ORDER BY id")
        .select_as::<RateBand>()
        .await?;
    let overrides = query!("SELECT rate_band_id, rate_cents::text AS rate_cents FROM case_rate_overrides WHERE firm_id = {ctx.firm.id} AND legal_case_id = {case_id}")
        .select_as::<RateOverrideProp>().await?;
    let warning = report_warning(ctx.firm.id, case_id).await?;
    let fee_tax_notice = nfse::fee_tax_notice(ctx.firm.id).await?;
    Ok(inertia::render("Erp/Timesheets/BillingConfig", props! { firm => ctx.firm, legal_case => case, config => config, bands => bands, overrides => overrides, warning => warning, fee_tax_notice => fee_tax_notice })
        .without_ssr().encrypt_history(true).with_header("cache-control", "private, no-store"))
}

/// Unknown fields are refused for the same reason as in `MemberRatePayload`.
#[laravel::input]
#[serde(deny_unknown_fields)]
#[validate(authenticated)]
struct BillingPayload {
    billing_mode: Option<String>,
    /// Rates in reais, as typed: `1.500,00`. An empty one arrives as `null`.
    blended_rate_brl: Option<String>,
    mask_rates: Option<bool>,
    overrides_brl: Option<BTreeMap<String, Option<String>>>,
}

pub async fn save_billing_config(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    require_admin(&user, ctx.firm.id).await?;
    let case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    SealedCaseView::record(user.id, &case, SURFACE_TIMESHEET).await?;
    let payload: BillingPayload = request.parse()?;
    let firm_id = ctx.firm.id;
    let overrides = override_rates(firm_id, payload.overrides_brl.unwrap_or_default()).await?;
    let mode = payload.billing_mode.unwrap_or_default();
    if !["por_hora", "fixo", "mensal", "blended"].contains(&mode.as_str()) {
        return Err(field_error("billing_mode", "Modo de cobrança inválido."));
    }
    let blended = blended_rate(&mode, payload.blended_rate_brl.as_deref())?;
    let mask = payload.mask_rates.unwrap_or(false);
    store_billing_config(firm_id, case_id, mode, blended, mask, overrides).await?;
    Ok(Redirect::to(format!("/erp/horas/processos/{case_id}/configuracao")))
}

/// The contracted rate of each band, in cents. Each band must exist in this firm; an empty rate is left out.
async fn override_rates(
    firm_id: i64,
    overrides: BTreeMap<String, Option<String>>,
) -> laravel::Result<BTreeMap<i64, i64>> {
    let mut checked = BTreeMap::new();
    for (band, typed) in overrides {
        let band_id = band
            .parse::<i64>()
            .map_err(|_| field_error("overrides_brl", "Faixa inválida."))?;
        let exists = query!("SELECT EXISTS(SELECT 1 FROM rate_bands WHERE firm_id = {firm_id} AND id = {band_id})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        if !exists {
            return Err(laravel::abort(404));
        }
        if let Some(cents) = parse_rate_brl(typed.as_deref(), &format!("overrides_brl.{band_id}"))? {
            checked.insert(band_id, cents);
        }
    }
    Ok(checked)
}

/// The one rate for everybody is required and kept only in `blended` mode; a wrong amount is refused in every mode.
fn blended_rate(mode: &str, typed: Option<&str>) -> laravel::Result<Option<i64>> {
    let cents = parse_rate_brl(typed, "blended_rate_brl")?;
    if mode != "blended" {
        return Ok(None);
    }
    cents
        .map(Some)
        .ok_or_else(|| field_error("blended_rate_brl", "Informe a tarifa única."))
}

async fn store_billing_config(
    firm_id: i64,
    case_id: i64,
    mode: String,
    blended: Option<i64>,
    mask: bool,
    overrides: BTreeMap<i64, i64>,
) -> laravel::Result<()> {
    db::transaction(async |_| {
        query!(
            "INSERT INTO case_billing_configs (firm_id, legal_case_id, billing_mode, blended_rate_cents, mask_rates)
            VALUES ({firm_id}, {case_id}, {mode}, {blended}, {mask}) ON CONFLICT (firm_id, legal_case_id)
            DO UPDATE SET billing_mode = EXCLUDED.billing_mode, blended_rate_cents = EXCLUDED.blended_rate_cents,
                mask_rates = EXCLUDED.mask_rates"
        )
        .insert()
        .await?;
        query!("DELETE FROM case_rate_overrides WHERE firm_id = {firm_id} AND legal_case_id = {case_id}")
            .delete()
            .await?;
        for (band_id, rate) in overrides {
            query!(
                "INSERT INTO case_rate_overrides (firm_id, legal_case_id, rate_band_id, rate_cents)
                SELECT {firm_id}, {case_id}, id, {rate} FROM rate_bands WHERE firm_id = {firm_id} AND id = {band_id}"
            )
            .insert()
            .await?;
        }
        Ok(())
    })
    .await?;
    Ok(())
}
