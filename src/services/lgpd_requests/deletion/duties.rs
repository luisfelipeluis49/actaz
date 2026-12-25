//! Who may decide a deletion request (ADR 0063 §4): not the person who registered it, unless the firm has nobody else.

use laravel::db::{self, Transaction};

use crate::models::{LGPD_MANAGE_PERMISSION, record_activity};
use crate::services::lgpd_requests::record_event_in;
use crate::support::validation::field_error;

const MIN_REASON_CHARS: usize = 10;

/// In what role somebody decides a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decider {
    /// Somebody else registered the request, or the person themselves did in the portal.
    SecondPerson,
    /// They registered it, and no other active member holds the permission. Needs a reason, which is logged.
    Alone,
    /// They registered it, and a colleague can decide.
    Registrant,
}

pub async fn decider(firm_id: i64, user_id: i64, registered_by: Option<i64>) -> laravel::Result<Decider> {
    if registered_by != Some(user_id) {
        return Ok(Decider::SecondPerson);
    }
    if colleague_can_decide(firm_id, user_id).await? {
        return Ok(Decider::Registrant);
    }
    Ok(Decider::Alone)
}

async fn colleague_can_decide(firm_id: i64, user_id: i64) -> laravel::Result<bool> {
    let colleague = db::query!(
        "SELECT 1 FROM firm_user fu
         JOIN profile_permission pp ON pp.profile_id = fu.profile_id
         JOIN permissions p ON p.id = pp.permission_id
         WHERE fu.firm_id = {firm_id} AND fu.user_id <> {user_id} AND fu.active AND fu.status = 'ativo'
           AND fu.removed_at IS NULL AND p.key = {LGPD_MANAGE_PERMISSION}
         LIMIT 1"
    )
    .scalar::<i32>()
    .await?;
    Ok(colleague.is_some())
}

pub(super) async fn check(firm_id: i64, user_id: i64, registered_by: Option<i64>) -> laravel::Result<Decider> {
    let decider = decider(firm_id, user_id, registered_by).await?;
    if decider == Decider::Registrant {
        return Err(laravel::abort_with(
            403,
            "Segregação de funções: quem registrou a solicitação não pode decidir sobre a eliminação.",
        ));
    }
    Ok(decider)
}

/// The reason may name people, so it goes encrypted into the history of the request. The activity log only says that
/// it happened.
pub(super) async fn record_alone_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    request_id: i64,
    user_id: i64,
    reason: Option<&str>,
) -> laravel::Result<()> {
    let reason = reason.unwrap_or_default().trim();
    if reason.chars().count() < MIN_REASON_CHARS {
        return Err(field_error(
            "alone_reason",
            "Você registrou este pedido e ninguém mais no escritório pode decidi-lo. Explique, em pelo menos 10 caracteres, por que decide sem uma segunda pessoa.",
        ));
    }
    record_event_in(
        tx,
        firm_id,
        request_id,
        Some(user_id),
        "staff",
        "decided_alone",
        None,
        None,
        Some(reason),
    )
    .await?;
    record_activity(
        Some(firm_id),
        Some(user_id),
        "lgpd.request.decided_alone",
        Some("data_subject_request"),
        Some(request_id),
        serde_json::json!({}),
    )
    .await?;
    Ok(())
}
