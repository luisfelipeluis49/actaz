use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{User, report};

#[model]
pub struct Profile {
    pub id: i64,
    pub name: String,
    pub label_pt: String,
    pub description: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[factory(Profile)]
pub struct ProfileFactory;

impl ProfileFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Profile> {
        let idx = fake.unique().number::<u32>(1..=999_999);
        create!(Profile {
            name: format!("Profile{idx}"),
            label_pt: format!("Perfil {idx}"),
            description: "Perfil de acesso padrão".to_string(),
        })
    }
}

#[model]
pub struct Permission {
    pub id: i64,
    pub key: String,
    pub area: String,
    pub description: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "profile_permission")]
pub struct ProfilePermission {
    pub id: i64,
    pub profile_id: i64,
    pub permission_id: i64,
}

pub const MEMBER_STATUS_INVITED: &str = "convidado";
pub const MEMBER_STATUS_ACTIVE: &str = "ativo";
pub const MEMBER_STATUS_SUSPENDED: &str = "suspenso";
pub const MEMBER_STATUS_REMOVED: &str = "removido";
pub const MANAGE_TEAM_PERMISSION: &str = "equipe.gerir";

#[model(table = "firm_user")]
pub struct FirmUser {
    pub id: i64,
    pub firm_id: i64,
    pub user_id: i64,
    pub profile_id: i64,
    #[default]
    pub active: bool,
    #[default]
    /// Lifecycle status: `convidado`, `ativo`, `suspenso`, `removido`.
    pub status: String,
    #[default]
    /// Legal relationship to the firm, used for sucumbência ownership and splits.
    pub vinculo: String,
    /// Removed from the firm (#105): a soft delete, never reactivated. `active` is then `false`.
    pub removed_at: Option<Timestamp>,
    pub invited_by_user_id: Option<i64>,
    pub invited_at: Option<Timestamp>,
    pub invite_expires_at: Option<Timestamp>,
    #[serde(skip)]
    pub invite_token_hash: Option<String>,
    pub accepted_at: Option<Timestamp>,
    pub suspended_at: Option<Timestamp>,
    pub suspended_by_user_id: Option<i64>,
    pub suspension_reason: Option<String>,
    pub last_accessed_at: Option<Timestamp>,
    #[default]
    pub revision: i64,
    pub supervision_kind: Option<String>,
    pub supervisor_membership_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct FirmUserPolicy;

#[policy]
impl FirmUserPolicy {
    pub async fn manage_distribution(user: &User, firm_id: i64) -> bool {
        Self::is_administrator(user, firm_id).await
    }

    pub async fn view_crm_conflict_records(user: &User, firm_id: i64) -> bool {
        Self::is_administrator(user, firm_id).await
    }

    /// Management reports (#73): the page and its CSV exports need `relatorios.ver`.
    pub async fn view_reports(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, report::PERMISSION)
            .await
            .unwrap_or(false)
    }

    /// The Financeiro tab (#73) also needs the finance read permission.
    pub async fn view_finance_reports(user: &User, firm_id: i64) -> bool {
        Self::view_reports(user, firm_id).await
            && FirmUser::user_has_permission(user.id, firm_id, report::FINANCE_PERMISSION)
                .await
                .unwrap_or(false)
    }

    /// Jurimetrics (#71): the page and the Taxa de êxito report tab need `jurimetria.ver`.
    pub async fn view_jurimetrics(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, report::JURIMETRICS_PERMISSION)
            .await
            .unwrap_or(false)
    }

    /// The Taxa de êxito tab (#71) needs the report permission and the jurimetrics permission.
    pub async fn view_success_rate_report(user: &User, firm_id: i64) -> bool {
        Self::view_reports(user, firm_id).await && Self::view_jurimetrics(user, firm_id).await
    }

    /// Conversion reports by lawyer are admin-only (CRM rule 15, ADR 0033).
    pub async fn view_crm_reports(user: &User, firm_id: i64) -> bool {
        Self::is_administrator(user, firm_id).await
    }

    async fn is_administrator(user: &User, firm_id: i64) -> bool {
        let Ok(Some(member)) = FirmUser::active_in_firm(user.id, firm_id).await else {
            return false;
        };
        matches!(Profile::find(member.profile_id).await, Ok(Some(profile)) if profile.name == "Administrator")
    }

    pub async fn manage(user: &User, target_firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, target_firm_id, "adm.users.manage")
            .await
            .unwrap_or(false)
            || FirmUser::user_has_permission(user.id, target_firm_id, MANAGE_TEAM_PERMISSION)
                .await
                .unwrap_or(false)
    }
}

impl FirmUser {
    pub async fn active_for_user(user_id: i64) -> laravel::Result<Option<FirmUser>> {
        Box::pin(
            laravel::db::query!(
                "SELECT * FROM firm_user
                 WHERE user_id = {user_id} AND active = true AND status = 'ativo' AND removed_at IS NULL
                 ORDER BY id ASC LIMIT 1"
            )
            .select_one_as::<FirmUser>(),
        )
        .await
    }

    pub async fn active_in_firm(user_id: i64, firm_id: i64) -> laravel::Result<Option<FirmUser>> {
        Box::pin(
            laravel::db::query!(
                "SELECT * FROM firm_user
                 WHERE user_id = {user_id} AND firm_id = {firm_id} AND active = true AND status = 'ativo' AND removed_at IS NULL
                 LIMIT 1"
            )
            .select_one_as::<FirmUser>(),
        )
        .await
    }

    /// Permission keys of the user's active profile, for showing only the navigation they can use. The handlers
    /// and policies still check every permission themselves.
    pub async fn permission_keys(&self) -> laravel::Result<Vec<String>> {
        let permission_ids = ProfilePermission::query()
            .filter(ProfilePermission::profile_id.eq(self.profile_id))
            .select_column(ProfilePermission::permission_id);
        Ok(Permission::query()
            .filter(Permission::id.is_in(permission_ids))
            .order_by(Permission::key.asc())
            .get()
            .await?
            .into_iter()
            .map(|permission| permission.key)
            .collect())
    }

    /// The active members of the firm whose profile has the permission, by name: id and name.
    pub async fn active_with_permission(firm_id: i64, permission_key: &str) -> laravel::Result<Vec<(i64, String)>> {
        laravel::db::query!(
            "SELECT u.id, u.name FROM firm_user fu
             JOIN users u ON u.id = fu.user_id
             WHERE fu.firm_id = {firm_id} AND fu.active = true AND fu.status = 'ativo' AND fu.removed_at IS NULL
               AND EXISTS (SELECT 1 FROM profile_permission pp
                   JOIN permissions p ON p.id = pp.permission_id
                   WHERE pp.profile_id = fu.profile_id AND p.key = {permission_key})
             ORDER BY u.name, u.id"
        )
        .select_as::<(i64, String)>()
        .await
    }

    pub async fn user_has_permission(user_id: i64, firm_id: i64, permission_key: &str) -> laravel::Result<bool> {
        let has = Box::pin(
            laravel::db::query!(
                "SELECT 1 FROM firm_user fu
                 JOIN profile_permission pp ON pp.profile_id = fu.profile_id
                 JOIN permissions p ON p.id = pp.permission_id
                 WHERE fu.user_id = {user_id}
                   AND fu.firm_id = {firm_id}
                   AND fu.active = true
                   AND fu.status = 'ativo'
                   AND fu.removed_at IS NULL
                   AND p.key = {permission_key}
                 LIMIT 1"
            )
            .scalar::<i32>(),
        )
        .await?;
        Ok(has.is_some())
    }
}
