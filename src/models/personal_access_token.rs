use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};

#[model(table = "personal_access_tokens")]
pub struct PersonalAccessToken {
    pub id: i64,
    pub firm_id: i64,
    pub user_id: i64,
    pub name: String,
    pub token_prefix: String,
    #[serde(skip)]
    pub token_hash: String,
    pub scopes: serde_json::Value,
    pub expires_at: Timestamp,
    pub last_used_at: Option<Timestamp>,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl PersonalAccessToken {
    pub fn scope_list(&self) -> Vec<String> {
        self.scopes
            .as_array()
            .map(|items| items.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }

    pub fn is_active(&self, now: Timestamp) -> bool {
        self.revoked_at.is_none() && self.expires_at > now
    }
}

pub struct PersonalAccessTokenPolicy;

#[policy]
impl PersonalAccessTokenPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::active_in_firm(user.id, firm_id)
            .await
            .ok()
            .flatten()
            .is_some()
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        Self::view_any(user, firm_id).await
    }

    pub async fn rotate(user: &User, token: &PersonalAccessToken) -> bool {
        token.user_id == user.id && Self::view_any(user, token.firm_id).await
    }

    pub async fn revoke(user: &User, token: &PersonalAccessToken) -> bool {
        if token.user_id == user.id && Self::view_any(user, token.firm_id).await {
            return true;
        }
        FirmUser::user_has_permission(user.id, token.firm_id, "adm.users.manage")
            .await
            .unwrap_or(false)
    }
}
