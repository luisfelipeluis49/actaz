use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{FirmUser, LegalCase, User};
use crate::support::lenient_encrypted::LenientEncrypted;

pub const CREDENTIALS_VIEW_PERMISSION: &str = "law.credentials.view";
pub const CREDENTIALS_MANAGE_PERMISSION: &str = "law.credentials.manage";

/// A court portal login (e-SAJ, PJe, eproc...) kept in the firm's vault (#28, ADR 0014).
///
/// `login`, `password` and `notes` are encrypted with `APP_KEY` and are never serialized: the only way to read
/// them is the reveal endpoint (`court_credential_reveals::store`), which asks for the user's password and logs the
/// reveal without the value. A credential linked to a sealed case follows that case's allow-list.
#[model]
pub struct CourtCredential {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: Option<i64>,
    /// `J.TR` court reference (e.g. `8.26` for TJSP), optional.
    pub court_ref: Option<String>,
    pub portal_name: String,
    #[serde(skip)]
    pub login: LenientEncrypted<String>,
    #[serde(skip)]
    pub password: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub notes: LenientEncrypted<String>,
    pub created_by_id: Option<i64>,
    /// The member whose personal login this is (#105). Hard-deleted when that member leaves the firm (#81 F5).
    /// `None` for a firm login.
    pub holder_user_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct CourtCredentialPolicy;

#[policy]
impl CourtCredentialPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, CREDENTIALS_VIEW_PERMISSION).await
    }

    /// Revealing the login and password; the handler also requires the current password.
    pub async fn reveal(user: &User, credential: &CourtCredential) -> bool {
        Self::has(user, credential.firm_id, CREDENTIALS_VIEW_PERMISSION).await
            && Self::case_visible(user, credential).await
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        Self::has(user, firm_id, CREDENTIALS_MANAGE_PERMISSION).await
    }

    pub async fn update(user: &User, credential: &CourtCredential) -> bool {
        Self::has(user, credential.firm_id, CREDENTIALS_MANAGE_PERMISSION).await
            && Self::case_visible(user, credential).await
    }

    pub async fn delete(user: &User, credential: &CourtCredential) -> bool {
        Self::has(user, credential.firm_id, CREDENTIALS_MANAGE_PERMISSION).await
            && Self::case_visible(user, credential).await
    }
}

impl CourtCredentialPolicy {
    async fn has(user: &User, firm_id: i64, permission: &str) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, permission)
            .await
            .unwrap_or(false)
    }

    async fn case_visible(user: &User, credential: &CourtCredential) -> bool {
        LegalCase::can_view_id(user.id, credential.firm_id, credential.legal_case_id)
            .await
            .unwrap_or(false)
    }
}

impl CourtCredential {
    /// The firm's credentials this user may know about: unlinked ones and those of cases the user can see.
    pub fn visible_to(user_id: i64, firm_id: i64) -> laravel::db::Condition {
        CourtCredential::firm_id.eq(firm_id)
            & (CourtCredential::legal_case_id.is_null()
                | CourtCredential::legal_case_id.is_in(LegalCase::visible_ids(user_id, firm_id)))
    }

    /// The credential if the user may know it exists, otherwise `404`.
    pub async fn find_visible(user_id: i64, firm_id: i64, id: i64) -> laravel::Result<CourtCredential> {
        CourtCredential::query()
            .filter(CourtCredential::id.eq(id) & CourtCredential::visible_to(user_id, firm_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }
}
