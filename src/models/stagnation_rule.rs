use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::User;
use crate::models::task::has_permission;

/// Manage the firm's stagnation thresholds (#31).
pub const STAGNATION_MANAGE_PERMISSION: &str = "law.stagnation.manage";
/// Allowed threshold range, in calendar days.
pub const MIN_DAYS: i32 = 7;
pub const MAX_DAYS: i32 = 730;

/// How many days without movement make an active case "parado" (#31). `practice_area = None` is the firm
/// default; a row with a practice-area slug overrides it for that area. No rule at all means no alerts.
/// See `docs/domain/stagnation-alerts.md`.
#[model]
pub struct StagnationRule {
    pub id: i64,
    pub firm_id: i64,
    /// A slug from `support::practice_areas::PRACTICE_AREAS`, or `None` for the firm default.
    pub practice_area: Option<String>,
    /// Calendar days, between [`MIN_DAYS`] and [`MAX_DAYS`].
    pub days: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// The thresholds of one firm, resolved per case.
#[derive(Clone, Debug, Default)]
pub struct Thresholds {
    pub default: Option<i32>,
    pub overrides: Vec<(String, i32)>,
}

impl Thresholds {
    pub async fn for_firm(firm_id: i64) -> laravel::Result<Self> {
        let rules = StagnationRule::query()
            .filter(StagnationRule::firm_id.eq(firm_id))
            .get()
            .await?;
        Ok(Self::from_rules(&rules))
    }

    pub fn from_rules(rules: &[StagnationRule]) -> Self {
        let mut thresholds = Self::default();
        for rule in rules {
            match &rule.practice_area {
                None => thresholds.default = Some(rule.days),
                Some(area) => thresholds.overrides.push((area.clone(), rule.days)),
            }
        }
        thresholds
    }

    /// The practice-area override when there is one, otherwise the firm default, otherwise `None` (no alert).
    pub fn for_area(&self, practice_area: Option<&str>) -> Option<i32> {
        practice_area
            .and_then(|area| self.overrides.iter().find(|(slug, _)| slug == area))
            .map(|(_, days)| *days)
            .or(self.default)
    }

    pub fn is_empty(&self) -> bool {
        self.default.is_none() && self.overrides.is_empty()
    }
}

pub struct StagnationRulePolicy;

#[policy]
impl StagnationRulePolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        has_permission(user.id, firm_id, STAGNATION_MANAGE_PERMISSION).await
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        has_permission(user.id, firm_id, STAGNATION_MANAGE_PERMISSION).await
    }

    pub async fn update(user: &User, rule: &StagnationRule) -> bool {
        has_permission(user.id, rule.firm_id, STAGNATION_MANAGE_PERMISSION).await
    }

    pub async fn delete(user: &User, rule: &StagnationRule) -> bool {
        has_permission(user.id, rule.firm_id, STAGNATION_MANAGE_PERMISSION).await
    }
}

#[factory(StagnationRule)]
pub struct StagnationRuleFactory;

impl StagnationRuleFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<StagnationRule> {
        create!(StagnationRule { firm_id: 1, days: 60 })
    }
}
