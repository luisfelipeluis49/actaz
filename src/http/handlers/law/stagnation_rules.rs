//! Stagnation thresholds (#31): one firm default plus optional per-practice-area overrides, managed with
//! `law.stagnation.manage`. Spec: `docs/domain/stagnation-alerts.md`.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{StagnationRule, StagnationRulePolicy, User, record_activity};
use crate::support::practice_areas::{PRACTICE_AREAS, is_practice_area};

const SUBJECT_TYPE: &str = "StagnationRule";
const INDEX_PATH: &str = "/erp/juridico/processos-parados/regras";

#[laravel::input]
#[validate(authenticated)]
pub struct NewRuleInput {
    /// Empty for the firm default, otherwise a practice-area slug.
    #[validate(max_length(100).message("Selecione uma área válida."))]
    pub practice_area: Option<String>,
    #[validate(
        required.message("Informe o número de dias."),
        min_value(7).message("Informe no mínimo 7 dias."),
        max_value(730).message("Informe no máximo 730 dias.")
    )]
    pub days: i32,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RuleDaysInput {
    #[validate(
        required.message("Informe o número de dias."),
        min_value(7).message("Informe no mínimo 7 dias."),
        max_value(730).message("Informe no máximo 730 dias.")
    )]
    pub days: i32,
}

#[derive(Serialize)]
struct RuleRow {
    id: i64,
    practice_area: Option<String>,
    label: String,
    days: i32,
}

#[derive(Serialize)]
struct AreaOption {
    value: &'static str,
    label: &'static str,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(StagnationRulePolicy::view_any, ctx.firm.id).await?;

    let mut rules: Vec<RuleRow> = StagnationRule::query()
        .filter(StagnationRule::firm_id.eq(ctx.firm.id))
        .get()
        .await?
        .into_iter()
        .map(|rule| RuleRow {
            label: area_label(rule.practice_area.as_deref()),
            id: rule.id,
            practice_area: rule.practice_area,
            days: rule.days,
        })
        .collect();
    // The firm default first, then in the order of the titles, which is the order of the slugs.
    rules.sort_by(|one, next| one.practice_area.cmp(&next.practice_area));
    let practice_areas: Vec<AreaOption> = PRACTICE_AREAS
        .iter()
        .map(|(value, label)| AreaOption { value, label })
        .collect();

    Ok(inertia::render(
        "Erp/Law/Stagnation/Rules",
        props! {
            firm => ctx.firm,
            rules => rules,
            practice_areas => practice_areas,
        },
    )
    .without_ssr())
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<NewRuleInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(StagnationRulePolicy::create, ctx.firm.id).await?;

    let practice_area = input.practice_area.filter(|area| !area.is_empty());
    if let Some(area) = practice_area.as_deref()
        && !is_practice_area(area)
    {
        return Err(invalid("practice_area", "Selecione uma área válida."));
    }
    let existing = StagnationRule::query().filter(StagnationRule::firm_id.eq(ctx.firm.id));
    let existing = match practice_area.as_deref() {
        Some(area) => existing.filter(StagnationRule::practice_area.eq(area)),
        None => existing.filter(StagnationRule::practice_area.is_null()),
    };
    if existing.exists().await? {
        return Err(invalid(
            "practice_area",
            "Já existe uma regra para esta área. Altere a regra existente.",
        ));
    }

    let rule = create!(StagnationRule {
        firm_id: ctx.firm.id,
        practice_area: practice_area,
        days: input.days,
    })
    .await?;
    log(&user, &rule, "stagnation_rule.created").await?;

    Ok(Redirect::to(INDEX_PATH).with("status", "Regra cadastrada."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<RuleDaysInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut rule = find(ctx.firm.id, id).await?;
    user.authorize(StagnationRulePolicy::update, &rule).await?;

    update!(rule { days: input.days }).await?;
    log(&user, &rule, "stagnation_rule.updated").await?;

    Ok(Redirect::to(INDEX_PATH).with("status", "Regra atualizada."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let rule = find(ctx.firm.id, id).await?;
    user.authorize(StagnationRulePolicy::delete, &rule).await?;

    log(&user, &rule, "stagnation_rule.deleted").await?;
    rule.delete().await?;

    Ok(Redirect::to(INDEX_PATH).with("status", "Regra excluída."))
}

/// The firm's rule, or 404 (also for other firms' rules).
async fn find(firm_id: i64, id: i64) -> laravel::Result<StagnationRule> {
    StagnationRule::query()
        .filter(StagnationRule::id.eq(id) & StagnationRule::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn log(user: &User, rule: &StagnationRule, action: &str) -> laravel::Result<()> {
    record_activity(
        Some(rule.firm_id),
        Some(user.id),
        action,
        Some(SUBJECT_TYPE),
        Some(rule.id),
        json!({ "practice_area": rule.practice_area, "days": rule.days }),
    )
    .await?;
    Ok(())
}

fn area_label(practice_area: Option<&str>) -> String {
    match practice_area {
        None => "Padrão do escritório".to_string(),
        Some(slug) => PRACTICE_AREAS
            .iter()
            .find(|(s, _)| *s == slug)
            .map_or_else(|| slug.to_string(), |(_, title)| title.to_string()),
    }
}

fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
