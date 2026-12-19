//! "Impostos" (#72, ADR 0072): the monthly estimate of the firm's own taxes, the tax profile and the append-only
//! "conferido" snapshots. Estimates only: nothing is filed, paid or sent. Spec: `docs/adr/0072-taxes.md`.

use laravel::auth::Authenticated;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde_json::{Value, json};

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{EXPORT_DATA_PERMISSION, FirmUser, TaxPolicy, User};
use crate::services::export_guard;
use crate::services::taxes::{self, CLIENT_TYPES, ProfileUpdate, invalid, parse_percent_bps};
use crate::support::money::parse_brl_cents;

const INDEX_PATH: &str = "/erp/adm/impostos";
const CONFIG_PATH: &str = "/erp/adm/impostos/config";
const DISCLAIMER: &str = "Estimativa — confirme com seu contador.";

pub fn routes(route: &mut Router) {
    route.get(INDEX_PATH, index);
    route.post("/erp/adm/impostos/conferencias", confirm);
    route.get("/erp/adm/impostos/exportacao", export);
    route.get(CONFIG_PATH, config_show);
    route.post(CONFIG_PATH, config_save);
}

#[laravel::query]
pub struct MonthQuery {
    month: Option<String>,
    /// Shows one stored snapshot instead of the live estimate.
    conferencia: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmInput {
    month: String,
    profile_revision: String,
    computed_sha256: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfigInput {
    revision: String,
    simples_annex: String,
    rbt12_override_brl: Option<String>,
    rbt12_override_month: Option<String>,
    iss_mode: String,
    iss_rate_percent: String,
    iss_fixed_per_professional_brl: String,
    iss_professionals_count: String,
    presumption_percent: String,
    irpj_percent: String,
    irpj_additional_percent: String,
    irpj_additional_threshold_brl: String,
    csll_percent: String,
    pis_percent: String,
    cofins_percent: String,
    das_due_day: String,
    darf_due_day: String,
    iss_due_day: String,
    pessoa_juridica_irrf_percent: String,
    pessoa_juridica_csrf_percent: String,
    pessoa_juridica_iss_retido: bool,
    pessoa_fisica_irrf_percent: String,
    pessoa_fisica_csrf_percent: String,
    pessoa_fisica_iss_retido: bool,
    orgao_publico_irrf_percent: String,
    orgao_publico_csrf_percent: String,
    orgao_publico_iss_retido: bool,
}

/// Default period: the last month that has ended, the one a firm is normally closing.
fn default_month() -> laravel::Result<Date> {
    months_back(taxes::current_month()?)
}

fn months_back(current: Date) -> laravel::Result<Date> {
    current.checked_sub(1.month()).map_err(|_| laravel::abort(500))
}

fn resolve_month(raw: Option<&str>) -> laravel::Result<Date> {
    match raw {
        Some(value) => taxes::parse_month(value).ok_or_else(|| invalid("month", "Informe o mês no formato AAAA-MM.")),
        None => default_month(),
    }
}

fn parse_revision(value: &str) -> laravel::Result<i64> {
    value
        .trim()
        .parse::<i64>()
        .map_err(|_| laravel::abort_with(409, "Recarregue a página e tente novamente."))
}

/// Live computation, stored confirmations and profile for the month; none apply without a fiscal regime.
async fn load_month_figures(
    firm_id: i64,
    month: Date,
    has_regime: bool,
) -> laravel::Result<(
    Option<taxes::TaxComputation>,
    Vec<taxes::ConfirmationRow>,
    Option<taxes::TaxProfile>,
)> {
    if !has_regime {
        return Ok((None, Vec::new(), None));
    }
    Ok((
        Some(taxes::compute(firm_id, month).await?),
        taxes::confirmations(firm_id, month).await?,
        Some(taxes::profile(firm_id).await?),
    ))
}

/// A snapshot opens its own month; a foreign or missing one is a plain 404.
async fn resolve_selection(firm_id: i64, query: &MonthQuery) -> laravel::Result<(Date, Option<Value>)> {
    match query.conferencia {
        Some(id) => {
            let (row, computed) = taxes::confirmation(firm_id, id)
                .await?
                .ok_or_else(|| laravel::abort(404))?;
            let month = taxes::parse_month(&row.period).ok_or_else(|| laravel::abort(404))?;
            Ok((month, Some(json!({"row": row, "computed": computed}))))
        }
        None => Ok((resolve_month(query.month.as_deref())?, None)),
    }
}

pub async fn index(Authenticated(user): Authenticated<User>, Query(query): Query<MonthQuery>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(TaxPolicy::view, ctx.firm.id).await?;
    let can_manage = TaxPolicy::manage(&user, ctx.firm.id).await;
    let can_export = FirmUser::user_has_permission(user.id, ctx.firm.id, EXPORT_DATA_PERMISSION)
        .await
        .unwrap_or(false);
    let fiscal = taxes::firm_fiscal(ctx.firm.id).await?;

    let (month, selected) = resolve_selection(ctx.firm.id, &query).await?;

    let (computation, confirmations, profile) = load_month_figures(ctx.firm.id, month, fiscal.regime.is_some()).await?;
    let digest = computation.as_ref().map(taxes::TaxComputation::digest);
    let can_confirm = can_manage && computation.is_some() && month < taxes::current_month()?;

    Ok(inertia::render(
        "Erp/Adm/Impostos/Index",
        props! {
            firm => ctx.firm,
            month => taxes::month_label(month),
            current_month => taxes::month_label(taxes::current_month()?),
            fiscal => fiscal,
            computation => computation,
            computed_sha256 => digest,
            profile_revision => profile.map(|p| p.revision),
            confirmations => confirmations,
            selected => selected,
            can_manage => can_manage,
            can_export => can_export,
            can_confirm => can_confirm,
            disclaimer => DISCLAIMER,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn confirm(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ConfirmInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(TaxPolicy::manage, ctx.firm.id).await?;
    let month =
        taxes::parse_month(&input.month).ok_or_else(|| invalid("month", "Informe o mês no formato AAAA-MM."))?;
    let revision = parse_revision(&input.profile_revision)?;
    let id = taxes::confirm(ctx.firm.id, user.id, month, revision, input.computed_sha256.trim()).await?;
    Ok(Redirect::to(format!("{INDEX_PATH}?conferencia={id}")).with("status", "Mês marcado como conferido."))
}

pub async fn export(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<MonthQuery>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(TaxPolicy::view, ctx.firm.id).await?;
    export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;
    let month = resolve_month(query.month.as_deref())?;
    let (contents, rows) = taxes::month_csv(ctx.firm.id, month).await?;
    export_guard::record_export(ctx.firm.id, user.id, "taxes_month", rows).await?;
    Ok(Download::new(
        format!("impostos-{}.csv", taxes::month_label(month)),
        contents.into_bytes(),
    )
    .content_type("text/csv; charset=utf-8")
    .with_headers([
        ("cache-control", "private, no-store"),
        ("x-content-type-options", "nosniff"),
    ])
    .into_response())
}

pub async fn config_show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(TaxPolicy::manage, ctx.firm.id).await?;
    let fiscal = taxes::firm_fiscal(ctx.firm.id).await?;
    let profile = taxes::profile(ctx.firm.id).await?;
    let defaults: Value = serde_json::from_str(&profile.withholding_defaults).unwrap_or(Value::Null);
    Ok(inertia::render(
        "Erp/Adm/Impostos/Config",
        props! {
            firm => ctx.firm,
            fiscal => fiscal,
            profile => profile,
            withholding_defaults => defaults,
            client_types => CLIENT_TYPES,
            disclaimer => DISCLAIMER,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

fn percent(field: &str, value: &str) -> laravel::Result<i32> {
    parse_percent_bps(value).ok_or_else(|| invalid(field, "Informe um percentual válido (ex.: 5 ou 2,5)."))
}

fn money(field: &str, value: &str) -> laravel::Result<i64> {
    parse_brl_cents(value).ok_or_else(|| invalid(field, "Informe um valor em reais válido (ex.: 1.500,00)."))
}

fn day(field: &str, value: &str) -> laravel::Result<i16> {
    value
        .trim()
        .parse::<i16>()
        .map_err(|_| invalid(field, "Informe um dia entre 1 e 31."))
}

/// RBT12 override (cents) and the month it applies to; both are optional and blank means none.
fn rbt12_overrides(input: &ConfigInput) -> laravel::Result<(Option<i64>, Option<String>)> {
    let override_cents = input
        .rbt12_override_brl
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| money("rbt12_override_brl", value))
        .transpose()?;
    let override_month = input
        .rbt12_override_month
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            taxes::parse_month(value)
                .map(|date| date.to_string())
                .ok_or_else(|| invalid("rbt12_override_month", "Informe o mês no formato AAAA-MM."))
        })
        .transpose()?;

    Ok((override_cents, override_month))
}

/// Default withholding rates per client type, stored on the profile as JSON.
fn withholding_defaults(input: &ConfigInput) -> laravel::Result<Value> {
    let mut defaults = serde_json::Map::new();
    for (client_type, irrf, csrf, iss_retido) in [
        (
            "pessoa_juridica",
            &input.pessoa_juridica_irrf_percent,
            &input.pessoa_juridica_csrf_percent,
            input.pessoa_juridica_iss_retido,
        ),
        (
            "pessoa_fisica",
            &input.pessoa_fisica_irrf_percent,
            &input.pessoa_fisica_csrf_percent,
            input.pessoa_fisica_iss_retido,
        ),
        (
            "orgao_publico",
            &input.orgao_publico_irrf_percent,
            &input.orgao_publico_csrf_percent,
            input.orgao_publico_iss_retido,
        ),
    ] {
        defaults.insert(
            client_type.to_owned(),
            json!({
                "irrf_bps": percent(&format!("{client_type}_irrf_percent"), irrf)?,
                "csrf_bps": percent(&format!("{client_type}_csrf_percent"), csrf)?,
                "iss_retido": iss_retido,
            }),
        );
    }

    Ok(Value::Object(defaults))
}

/// Builds the tributary profile update from the submitted form.
fn profile_update(input: &ConfigInput) -> laravel::Result<ProfileUpdate> {
    let (override_cents, override_month) = rbt12_overrides(input)?;
    let withholding_defaults = withholding_defaults(input)?;
    Ok(ProfileUpdate {
        simples_annex: input.simples_annex.trim().to_owned(),
        rbt12_override_cents: override_cents,
        rbt12_override_month: override_month,
        iss_mode: input.iss_mode.trim().to_owned(),
        iss_rate_bps: percent("iss_rate_percent", &input.iss_rate_percent)?,
        iss_fixed_per_professional_cents: money(
            "iss_fixed_per_professional_brl",
            &input.iss_fixed_per_professional_brl,
        )?,
        iss_professionals_count: input
            .iss_professionals_count
            .trim()
            .parse::<i32>()
            .map_err(|_| invalid("iss_professionals_count", "Informe o número de profissionais."))?,
        presumption_bps: percent("presumption_percent", &input.presumption_percent)?,
        irpj_bps: percent("irpj_percent", &input.irpj_percent)?,
        irpj_additional_bps: percent("irpj_additional_percent", &input.irpj_additional_percent)?,
        irpj_additional_threshold_cents: money("irpj_additional_threshold_brl", &input.irpj_additional_threshold_brl)?,
        csll_bps: percent("csll_percent", &input.csll_percent)?,
        pis_bps: percent("pis_percent", &input.pis_percent)?,
        cofins_bps: percent("cofins_percent", &input.cofins_percent)?,
        das_due_day: day("das_due_day", &input.das_due_day)?,
        darf_due_day: day("darf_due_day", &input.darf_due_day)?,
        iss_due_day: day("iss_due_day", &input.iss_due_day)?,
        withholding_defaults,
    })
}

pub async fn config_save(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<ConfigInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(TaxPolicy::manage, ctx.firm.id).await?;
    if taxes::firm_fiscal(ctx.firm.id).await?.regime.is_none() {
        return Err(laravel::abort_with(
            422,
            "Os impostos do escritório não se aplicam a advogado autônomo (Carnê-Leão).",
        ));
    }
    let revision = parse_revision(&input.revision)?;

    let update = profile_update(&input)?;
    taxes::save_profile(ctx.firm.id, user.id, revision, &update).await?;
    Ok(Redirect::to(CONFIG_PATH).with("status", "Perfil tributário salvo."))
}
