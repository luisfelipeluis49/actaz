//! The data of one request on its page.

use laravel::time::civil::Date;

use crate::models::DataSubjectRequest;
use crate::services::lgpd_requests::deletion::DeletionPreview;
use crate::services::lgpd_requests::deletion::duties::Decider;
use crate::services::lgpd_requests::export::{self, RestrictedCount};
use crate::services::lgpd_requests::{self};
use crate::support::lenient_encrypted::Unreadable;

const REQUESTS: &str = "data_subject_requests";

/// Serialises the request for the detail page. The response text is the stored one, or else the ready one.
pub(super) fn request_view(
    req: &DataSubjectRequest,
    preview: Option<&DeletionPreview>,
    today: Date,
    decider: Decider,
) -> serde_json::Value {
    let mut view = serde_json::json!({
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
        "identity_verification_method": req.identity_verification_method_encrypted.shown(REQUESTS, req.id),
        "response_sent_at": req.response_sent_at.map(|t| t.as_second()),
        "response_channel": req.response_channel,
        "interim_text": req.interim_response_encrypted.shown(REQUESTS, req.id),
        "interim_sent_at": req.interim_response_sent_at.map(|t| t.as_second()),
        "interim_template": lgpd_requests::interim_template(req.due_on, today),
        "export_status": req.export_status,
        "export_expires_at": req.export_expires_at.map(|t| t.as_second()),
        "export_error_code": req.export_error_code,
        "correction_task_id": req.correction_task_id,
        "revision": req.revision,
        "can_decide_deletion": decider != Decider::Registrant,
        "decides_alone": decider == Decider::Alone && req.is_open(),
    });
    if let Some(fields) = view.as_object_mut() {
        fields.extend(decision_and_answer(req, preview));
    }
    view
}

/// The reason of the decision and the answer to the person, which the forms of the page start with.
fn decision_and_answer(
    req: &DataSubjectRequest,
    preview: Option<&DeletionPreview>,
) -> serde_json::Map<String, serde_json::Value> {
    // The reason goes into the ready answer and into the form of the decision, so only the real one counts (#519).
    let reason = req.decision_reason_encrypted.read(REQUESTS, req.id).ok().flatten();
    let reason = reason.map(String::as_str);
    let (response_text, response_saved) = response_text(req, reason);
    let reason_unreadable = req.decision_reason_encrypted.is_unreadable();
    let response_unreadable = req.response_text_encrypted.is_unreadable();
    let fields = [
        ("decision_reason", serde_json::json!(reason)),
        ("decision_reason_unreadable", serde_json::json!(reason_unreadable)),
        ("response_text", serde_json::json!(response_text)),
        ("response_saved", serde_json::json!(response_saved)),
        ("response_unreadable", serde_json::json!(response_unreadable)),
        (
            "response_templates",
            serde_json::json!(ready_templates(req, preview, reason)),
        ),
    ];
    fields
        .map(|(name, value)| (name.to_string(), value))
        .into_iter()
        .collect()
}

/// The stored answer (and `true`), or the ready one for the request as it stands.
fn response_text(req: &DataSubjectRequest, reason: Option<&str>) -> (String, bool) {
    match req.response_text_encrypted.read(REQUESTS, req.id) {
        Ok(Some(stored)) => (stored.clone(), true),
        // An answer is stored and cannot be read: the field stays empty, and no ready text pretends to be it.
        Err(Unreadable) => (String::new(), true),
        Ok(None) => {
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
