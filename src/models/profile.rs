use laravel::auth::policy;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::User;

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

#[model(table = "firm_user")]
pub struct FirmUser {
    pub id: i64,
    pub firm_id: i64,
    pub user_id: i64,
    pub profile_id: i64,
    #[default]
    pub active: bool,
    #[default]
    /// Legal relationship to the firm, used for sucumbência ownership and splits.
    pub vinculo: String,
    /// Removed from the firm (#105): a soft delete, never reactivated. `active` is then `false`.
    pub removed_at: Option<Timestamp>,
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
    }
}

impl FirmUser {
    pub async fn active_for_user(user_id: i64) -> laravel::Result<Option<FirmUser>> {
        FirmUser::query()
            .filter(FirmUser::user_id.eq(user_id) & FirmUser::active.eq(true))
            .order_by(FirmUser::id.asc())
            .first()
            .await
    }

    pub async fn active_in_firm(user_id: i64, firm_id: i64) -> laravel::Result<Option<FirmUser>> {
        FirmUser::query()
            .filter(FirmUser::user_id.eq(user_id) & FirmUser::firm_id.eq(firm_id) & FirmUser::active.eq(true))
            .first()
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

    pub async fn user_has_permission(user_id: i64, firm_id: i64, permission_key: &str) -> laravel::Result<bool> {
        let Some(membership) = Self::active_in_firm(user_id, firm_id).await? else {
            return Ok(false);
        };

        let Some(permission) = Permission::query()
            .filter(Permission::key.eq(permission_key))
            .first()
            .await?
        else {
            return Ok(false);
        };

        let link = ProfilePermission::query()
            .filter(
                ProfilePermission::profile_id.eq(membership.profile_id)
                    & ProfilePermission::permission_id.eq(permission.id),
            )
            .first()
            .await?;

        Ok(link.is_some())
    }
}
