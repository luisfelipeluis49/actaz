//! The CPF recorded for a firm member who files with a certificate of their own (#457, ADR 0079).

use laravel::model::model;
use laravel::time::Timestamp;

use crate::support::lenient_encrypted::LenientEncrypted;

#[model]
pub struct FilingMemberCpf {
    pub id: i64,
    pub firm_id: i64,
    pub user_id: i64,
    /// 11 digits, encrypted with `APP_KEY`. Only compared with the CPF inside a certificate.
    #[serde(skip)]
    pub cpf: LenientEncrypted<String>,
    /// The last two digits, for display (`***.***.***-12`).
    pub cpf_hint: String,
    pub recorded_by_user_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl FilingMemberCpf {
    pub async fn for_member(firm_id: i64, user_id: i64) -> laravel::Result<Option<Self>> {
        Self::query()
            .filter(Self::firm_id.eq(firm_id) & Self::user_id.eq(user_id))
            .first()
            .await
    }
}
