//! The data of one request on its page.

use laravel::time::civil::Date;

use crate::models::DataSubjectRequest;
use crate::services::lgpd_requests::deletion::DeletionPreview;
use crate::services::lgpd_requests::deletion::duties::Decider;
use crate::services::lgpd_requests::export::{self, RestrictedCount};
use crate::services::lgpd_requests::{self};

/// Serialises the request for the detail page. The response text is the stored one, or else the ready one.
pub(super) fn request_view(
    req: &DataSubjectRequest,
    preview: Option<&DeletionPreview>,
    today: Date,
    decider: Decider,
) -> serde_json::Value {
    let reason = req.decision_reason_encrypted.as_ref().map(|r| r.as_str().to_string());
    let (response_text, response_saved) = response_text(req, reason.as_deref());
    let templates = ready_templates(req, preview, reason.as_deref());
    serde_json::json!({
        "id": req.id,
        "contact_id": req.contact_id,
        "request_type": req.request_type,
        "channel": req.channel,
        "received_on": req.received_on,
        "due_on": req.due_on,
        "simplified_replied_at": req.simplified_replied_at.map(|t| t.as_second()),
        "status": req.status,
        "is_overdue": req.due_on < today && (req.is_open() || req.awaits_answer()),
        "awaits_answer": req.awaits_answer(),
        "identity_verified_at": req.identity_verified_at.map(|t| t.as_second()),
        "identity_verification_method": req.identity_verification_method_encrypted.as_ref().map(|m| m.as_str().to_string()),
        "decision_reason": reason,
        "response_text": response_text,
        "response_saved": response_saved,
        "response_templates": templates,
        "response_sent_at": req.response_sent_at.map(|t| t.as_second()),
        "response_channel": req.response_channel,
        "interim_text": req.interim_response_encrypted.as_ref().map(|text| text.as_str().to_string()),
        "interim_sent_at": req.interim_response_sent_at.map(|t| t.as_second()),
        "interim_template": lgpd_requests::interim_template(req.due_on, today),
        "export_status": req.export_status,
        "export_expires_at": req.export_expires_at.map(|t| t.as_second()),
        "export_error_code": req.export_error_code,
        "correction_task_id": req.correction_task_id,
        "revision": req.revision,
        "can_decide_deletion": decider != Decider::Registrant,
        "decides_alone": decider == Decider::Alone && req.is_open(),
    })
}

/// The stored answer (and `true`), or the ready one for the request as it stands.
fn response_text(req: &DataSubjectRequest, reason: Option<&str>) -> (String, bool) {
    match &req.response_text_encrypted {
        Some(stored) => (stored.as_str().to_string(), true),
        None => {
            let ready = lgpd_requests::default_response_template(&req.request_type, &req.status, reason);
            (ready, false)
        }
    }
}

/// Before the decision, the ready text follows the one chosen in the form.
fn ready_templates(
    req: &DataSubjectRequest,
    preview: Option<&DeletionPreview>,
    reason: Option<&str>,
) -> Option<serde_json::Value> {
    let preview = preview.filter(|_| req.is_open())?;
    let complete = preview.can_erase_completely;
    Some(lgpd_requests::deletion_response_templates(
        &req.request_type,
        complete,
        reason,
    ))
}

/// How many confidential records a copy for this request leaves out; `None` when the request gets no copy.
pub(super) async fn restricted_records(req: &DataSubjectRequest) -> laravel::Result<Option<Vec<RestrictedCount>>> {
    match req.contact_id.filter(|_| req.is_export_type()) {
        Some(contact_id) => Ok(Some(export::restricted_counts(req.firm_id, contact_id).await?)),
        None => Ok(None),
    }
}
