use std::collections::HashMap;

use laravel::auth::policy;
use laravel::db;
use laravel::model::{create, model};
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{FirmUser, LegalCase, LegalCasePolicy, User};
use crate::support::lenient_encrypted::LenientEncrypted;
use crate::support::pseudonym::readable_name;

pub const LEVEL_NORMAL: &str = "normal";
pub const LEVEL_CONFIDENCIAL: &str = "confidencial";
pub const LEVEL_SIGILOSO: &str = "sigiloso";

pub const CONFIDENTIAL_VIEW_ALL_PERMISSION: &str = "confidencial.ver_todos";
pub const EXPORT_DATA_PERMISSION: &str = "exportar.dados";

pub const PANEL_LIMIT: u64 = 50;

pub fn is_valid_level(level: &str) -> bool {
    matches!(level, LEVEL_NORMAL | LEVEL_CONFIDENCIAL | LEVEL_SIGILOSO)
}

pub fn level_rank(level: &str) -> u8 {
    match level {
        LEVEL_NORMAL => 0,
        LEVEL_CONFIDENCIAL => 1,
        LEVEL_SIGILOSO => 2,
        _ => 0,
    }
}

#[model]
pub struct ConfidentialAccessLog {
    pub id: i64,
    pub firm_id: i64,
    pub resource_type: String,
    pub resource_id: i64,
    pub legal_case_id: Option<i64>,
    pub user_id: Option<i64>,
    pub user_pseudonym: Option<String>,
    pub action: String,
    pub purpose: Option<String>,
    pub accessed_at: Timestamp,
}

#[derive(Serialize)]
pub struct ConfidentialAccessRow {
    pub id: i64,
    pub resource_type: String,
    pub resource_id: i64,
    pub legal_case_id: Option<i64>,
    pub user_name: Option<String>,
    pub action: String,
    pub purpose: Option<String>,
    pub accessed_at: Timestamp,
}

impl ConfidentialAccessLog {
    pub async fn record_case_open(
        firm_id: i64,
        legal_case_id: i64,
        user_id: i64,
        purpose: Option<&str>,
    ) -> laravel::Result<()> {
        create!(ConfidentialAccessLog {
            firm_id,
            resource_type: "legal_case".to_string(),
            resource_id: legal_case_id,
            legal_case_id: Some(legal_case_id),
            user_id: Some(user_id),
            action: "open".to_string(),
            purpose: purpose.map(str::to_string),
            accessed_at: laravel::now().timestamp(),
        })
        .await?;
        Ok(())
    }

    pub async fn record_vault_access(
        firm_id: i64,
        document_id: i64,
        legal_case_id: Option<i64>,
        user_id: i64,
        action: &str,
        purpose: Option<&str>,
    ) -> laravel::Result<()> {
        create!(ConfidentialAccessLog {
            firm_id,
            resource_type: "vault_document".to_string(),
            resource_id: document_id,
            legal_case_id,
            user_id: Some(user_id),
            action: action.to_string(),
            purpose: purpose.map(str::to_string),
            accessed_at: laravel::now().timestamp(),
        })
        .await?;
        Ok(())
    }

    pub async fn latest_for_case(firm_id: i64, legal_case_id: i64) -> laravel::Result<Vec<ConfidentialAccessRow>> {
        let rows = ConfidentialAccessLog::query()
            .filter(ConfidentialAccessLog::firm_id.eq(firm_id) & ConfidentialAccessLog::legal_case_id.eq(legal_case_id))
            .order_by(ConfidentialAccessLog::accessed_at.desc())
            .order_by(ConfidentialAccessLog::id.desc())
            .limit(PANEL_LIMIT)
            .get()
            .await?;
        Self::hydrate_rows(rows).await
    }

    pub async fn latest_for_firm(firm_id: i64) -> laravel::Result<Vec<ConfidentialAccessRow>> {
        let rows = ConfidentialAccessLog::query()
            .filter(ConfidentialAccessLog::firm_id.eq(firm_id))
            .order_by(ConfidentialAccessLog::accessed_at.desc())
            .order_by(ConfidentialAccessLog::id.desc())
            .limit(100)
            .get()
            .await?;
        Self::hydrate_rows(rows).await
    }

    async fn hydrate_rows(rows: Vec<ConfidentialAccessLog>) -> laravel::Result<Vec<ConfidentialAccessRow>> {
        let mut ids: Vec<i64> = rows.iter().filter_map(|r| r.user_id).collect();
        ids.sort_unstable();
        ids.dedup();
        let names: HashMap<i64, String> = if ids.is_empty() {
            HashMap::new()
        } else {
            User::query()
                .filter(User::id.is_in(ids))
                .get()
                .await?
                .into_iter()
                .map(|u| (u.id, u.name))
                .collect()
        };
        Ok(rows
            .into_iter()
            .map(|r| ConfidentialAccessRow {
                id: r.id,
                resource_type: r.resource_type,
                resource_id: r.resource_id,
                legal_case_id: r.legal_case_id,
                user_name: r
                    .user_id
                    .and_then(|id| names.get(&id).cloned())
                    .or_else(|| r.user_pseudonym.as_deref().map(readable_name)),
                action: r.action,
                purpose: r.purpose,
                accessed_at: r.accessed_at,
            })
            .collect())
    }
}

pub struct ConfidentialAccessLogPolicy;

#[policy]
impl ConfidentialAccessLogPolicy {
    pub async fn view_for_case(user: &User, legal_case: &LegalCase) -> bool {
        LegalCasePolicy::view(user, legal_case).await
    }

    pub async fn view_firm(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, CONFIDENTIAL_VIEW_ALL_PERMISSION)
            .await
            .unwrap_or(false)
            || FirmUser::user_has_permission(user.id, firm_id, "adm.users.manage")
                .await
                .unwrap_or(false)
    }
}

#[model]
pub struct BreakGlassRequest {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub requester_user_id: i64,
    #[serde(skip)]
    pub justification_encrypted: LenientEncrypted<String>,
    pub status: String,
    pub decided_by_user_id: Option<i64>,
    pub decided_at: Option<Timestamp>,
    #[default]
    #[serde(skip)]
    pub decision_note_encrypted: LenientEncrypted<String>,
    pub expires_at: Option<Timestamp>,
    pub revision: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl BreakGlassRequest {
    pub async fn has_active_grant(firm_id: i64, legal_case_id: i64, user_id: i64) -> laravel::Result<bool> {
        let exists = db::query!(
            "SELECT 1 FROM break_glass_requests
             WHERE firm_id = {firm_id}
               AND legal_case_id = {legal_case_id}
               AND requester_user_id = {user_id}
               AND status = 'approved'
               AND expires_at IS NOT NULL
               AND expires_at > NOW()
             LIMIT 1"
        )
        .scalar::<i32>()
        .await?
        .is_some();
        Ok(exists)
    }
}

pub struct BreakGlassRequestPolicy;

#[policy]
impl BreakGlassRequestPolicy {
    pub async fn request(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "law.cases.view")
            .await
            .unwrap_or(false)
    }

    pub async fn decide(user: &User, req: &BreakGlassRequest) -> bool {
        if req.requester_user_id == user.id {
            return false;
        }
        if FirmUser::user_has_permission(user.id, req.firm_id, "adm.users.manage")
            .await
            .unwrap_or(false)
            || FirmUser::user_has_permission(user.id, req.firm_id, "equipe.gerir")
                .await
                .unwrap_or(false)
            || FirmUser::user_has_permission(user.id, req.firm_id, CONFIDENTIAL_VIEW_ALL_PERMISSION)
                .await
                .unwrap_or(false)
        {
            return true;
        }
        db::query!(
            "SELECT 1 FROM legal_cases
             WHERE firm_id = {req.firm_id} AND id = {req.legal_case_id} AND responsible_user_id = {user.id}
             LIMIT 1"
        )
        .scalar::<i32>()
        .await
        .ok()
        .flatten()
        .is_some()
    }
}

#[model]
pub struct InAppNotification {
    pub id: i64,
    pub firm_id: i64,
    pub user_id: i64,
    #[serde(skip)]
    pub legal_case_id: Option<i64>,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub link_url: Option<String>,
    #[serde(skip)]
    pub dedupe_key: Option<String>,
    #[serde(skip)]
    pub digest_sent_at: Option<Timestamp>,
    pub read_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

pub struct InAppNotificationPolicy;

#[policy]
impl InAppNotificationPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::active_in_firm(user.id, firm_id)
            .await
            .ok()
            .flatten()
            .is_some()
    }

    pub async fn view(user: &User, notification: &InAppNotification) -> bool {
        notification.user_id == user.id && Self::view_any(user, notification.firm_id).await
    }

    pub async fn mark_read(user: &User, notification: &InAppNotification) -> bool {
        Self::view(user, notification).await
    }
}

impl InAppNotification {
    /// Notifications belonging to `(firm_id, user_id)` whose linked case (if any) the user can still view.
    pub fn visible_to(user_id: i64, firm_id: i64) -> db::Condition {
        InAppNotification::firm_id.eq(firm_id)
            & InAppNotification::user_id.eq(user_id)
            & (InAppNotification::legal_case_id.is_null()
                | InAppNotification::legal_case_id.is_in(LegalCase::visible_ids(user_id, firm_id)))
    }

    pub async fn notify(
        firm_id: i64,
        user_id: i64,
        kind: &str,
        title: &str,
        body: &str,
        link_url: Option<&str>,
    ) -> laravel::Result<InAppNotification> {
        create!(InAppNotification {
            firm_id,
            user_id,
            kind: kind.to_string(),
            title: title.to_string(),
            body: body.to_string(),
            link_url: link_url.map(str::to_string),
            created_at: laravel::now().timestamp(),
        })
        .await
    }
}
