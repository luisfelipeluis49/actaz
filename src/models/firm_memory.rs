use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};
use crate::support::lenient_encrypted::LenientEncrypted;

pub const MEMORY_VIEW_PERMISSION: &str = "law.memory.view";
pub const MEMORY_MANAGE_PERMISSION: &str = "law.memory.manage";

pub const SCOPE_FIRM: &str = "firm";
pub const SCOPE_PERSONAL: &str = "personal";

pub const STATUS_APPROVED: &str = "approved";
pub const STATUS_PROPOSED: &str = "proposed";
pub const STATUS_REJECTED: &str = "rejected";

/// Firm-wide or personal memory entry for RAG & AI agents (#56, ADR 0049).
///
/// Users with `law.memory.manage` can add, edit, and delete approved entries.
/// Agents may only create `proposed` entries; a user must approve them before
/// they are indexed or returned in search (AGENTS.md §5.6).
#[model]
pub struct FirmMemory {
    pub id: i64,
    pub firm_id: i64,
    pub user_id: Option<i64>,
    pub legal_case_id: Option<i64>,
    pub scope: String,
    pub status: String,
    #[serde(skip)]
    pub title_encrypted: LenientEncrypted<String>,
    #[serde(skip)]
    pub content_encrypted: LenientEncrypted<String>,
    pub proposed_by_agent: Option<String>,
    pub approved_by_id: Option<i64>,
    pub approved_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl FirmMemory {
    pub fn is_visible_to(&self, user_id: i64) -> bool {
        self.scope == SCOPE_FIRM || self.user_id == Some(user_id)
    }
}

pub struct FirmMemoryPolicy;

#[policy]
impl FirmMemoryPolicy {
    pub async fn view_any(user: &User, firm_id: &i64) -> bool {
        Self::has(user, *firm_id, MEMORY_VIEW_PERMISSION).await
    }

    pub async fn create(user: &User, firm_id: &i64) -> bool {
        Self::has(user, *firm_id, MEMORY_MANAGE_PERMISSION).await
    }

    pub async fn update(user: &User, memory: &FirmMemory) -> bool {
        Self::has(user, memory.firm_id, MEMORY_MANAGE_PERMISSION).await && memory.is_visible_to(user.id)
    }

    pub async fn delete(user: &User, memory: &FirmMemory) -> bool {
        Self::has(user, memory.firm_id, MEMORY_MANAGE_PERMISSION).await && memory.is_visible_to(user.id)
    }

    pub async fn approve(user: &User, memory: &FirmMemory) -> bool {
        Self::has(user, memory.firm_id, MEMORY_MANAGE_PERMISSION).await && memory.is_visible_to(user.id)
    }
}

impl FirmMemoryPolicy {
    async fn has(user: &User, firm_id: i64, permission: &str) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, permission)
            .await
            .unwrap_or(false)
    }
}
