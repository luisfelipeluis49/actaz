//! Expiration and obligation records (#68, ADR 0067): dates that matter for documents and contracts (renewals, powers
//! of attorney, certificates, payment and filing obligations). They are NOT procedural deadlines: no court calendar
//! and no involvement of the deadline engine (ADR 0011).

use laravel::auth::policy;
use laravel::model::model;
use laravel::time::{Timestamp, civil};

use crate::models::{FirmUser, User};
use crate::support::lenient_encrypted::LenientEncrypted;

pub const KIND_VENCIMENTO_DOCUMENTO: &str = "vencimento_documento";
pub const KIND_RENOVACAO_CONTRATO: &str = "renovacao_contrato";
pub const KIND_VALIDADE_PROCURACAO: &str = "validade_procuracao";
pub const KIND_VALIDADE_CERTIDAO: &str = "validade_certidao";
pub const KIND_OBRIGACAO_PAGAMENTO: &str = "obrigacao_pagamento";
pub const KIND_OBRIGACAO_ENTREGA: &str = "obrigacao_entrega";
pub const KIND_OUTRO: &str = "outro";

pub const KINDS: [&str; 7] = [
    KIND_VENCIMENTO_DOCUMENTO,
    KIND_RENOVACAO_CONTRATO,
    KIND_VALIDADE_PROCURACAO,
    KIND_VALIDADE_CERTIDAO,
    KIND_OBRIGACAO_PAGAMENTO,
    KIND_OBRIGACAO_ENTREGA,
    KIND_OUTRO,
];

pub const STATUS_ABERTA: &str = "aberta";
pub const STATUS_CUMPRIDA: &str = "cumprida";
pub const STATUS_RENOVADA: &str = "renovada";
pub const STATUS_CANCELADA: &str = "cancelada";

pub const RECURRENCE_NONE: &str = "none";
pub const RECURRENCE_MONTHLY: &str = "monthly";
pub const RECURRENCE_YEARLY: &str = "yearly";
pub const RECURRENCE_CUSTOM_DAYS: &str = "custom_days";

/// Notifications a responsible member gets for one obligation: the default lead times (days before the due date).
pub const DEFAULT_LEAD_DAYS: &str = "30,15,7,1";
/// Snooze bounds (ADR 0067): one snooze is at most 14 days, and an obligation can be snoozed at most 3 times.
pub const MAX_SNOOZE_DAYS: i64 = 14;
pub const MAX_SNOOZES: i32 = 3;

pub const MANAGE_PERMISSION: &str = "vencimentos.gerir";

#[model]
pub struct DocumentObligation {
    pub id: i64,
    pub firm_id: i64,
    pub kind: String,
    #[serde(skip)]
    pub title_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub notes_encrypted: LenientEncrypted<String>,
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub vault_document_id: Option<i64>,
    pub due_on: civil::Date,
    pub series_start_on: civil::Date,
    pub occurrence_index: i32,
    pub recurrence_kind: String,
    pub recurrence_interval_days: Option<i32>,
    pub recurrence_ends_on: Option<civil::Date>,
    pub lead_days: String,
    pub responsible_user_id: Option<i64>,
    pub status: String,
    pub snoozed_until: Option<civil::Date>,
    pub snooze_count: i32,
    pub renewed_from_id: Option<i64>,
    pub closed_at: Option<Timestamp>,
    pub closed_by_user_id: Option<i64>,
    pub created_by_user_id: Option<i64>,
    pub updated_by_user_id: Option<i64>,
    pub revision: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl DocumentObligation {
    pub fn is_open(&self) -> bool {
        self.status == STATUS_ABERTA
    }
}

pub struct DocumentObligationPolicy;

#[policy]
impl DocumentObligationPolicy {
    /// Anyone who is an active member of the firm may open the Vencimentos page. Rows are then filtered to what the
    /// user may see (case and document visibility, responsibility), so the page never lists a hidden item.
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::query()
            .filter(
                FirmUser::user_id.eq(user.id)
                    & FirmUser::firm_id.eq(firm_id)
                    & FirmUser::active.eq(true)
                    & FirmUser::status.eq(crate::models::profile::MEMBER_STATUS_ACTIVE),
            )
            .exists()
            .await
            .unwrap_or(false)
    }

    /// Creating, closing, snoozing and reassigning obligations needs `vencimentos.gerir`.
    pub async fn manage(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, MANAGE_PERMISSION)
            .await
            .unwrap_or(false)
    }
}
