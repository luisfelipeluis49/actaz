//! Notices about what people outside the firm did: a client's upload, a client's LGPD request, a contact from the
//! website (#519). The texts never name a person, a case or a document, because the same text goes into the inbox, the
//! e-mail and the daily digest.

use laravel::db;

use super::events::active_users_with_permission;
use super::{NotificationCategory, NotifyPayload, notify_users};
use crate::models::{CaseMember, DataSubjectRequest, LGPD_MANAGE_PERMISSION, LegalCase};

/// Who hears about something nobody is responsible for.
const ADMINISTRATION_PERMISSION: &str = "adm.users.manage";

/// The kind of a contact from the website. Anybody can cause these, so their e-mails are limited (`emailed_recently`).
pub(super) const KIND_WEBSITE_CONTACT: &str = "website_contact";

/// The client sent a requested document. The case's responsible lawyer hears of it (`upload_recipients`).
pub async fn notify_client_upload(legal_case: &LegalCase, vault_document_id: i64) {
    let recipients = upload_recipients(legal_case).await;
    let notice = NotifyPayload {
        firm_id: legal_case.firm_id,
        legal_case_id: Some(legal_case.id),
        category: NotificationCategory::ClientActivity,
        kind: "client_upload".to_string(),
        title: "Documento recebido pelo portal".to_string(),
        body: "Um cliente enviou um documento que o escritório pediu. Abra o processo para conferir.".to_string(),
        link_url: Some(format!("/erp/juridico/cases/{}", legal_case.id)),
        dedupe_key: Some(format!("client_upload:{vault_document_id}")),
    };
    send(recipients, notice).await;
}

/// The client asked for their data in the portal. Whoever answers LGPD requests hears of it: the legal term runs.
pub async fn notify_lgpd_request(request: &DataSubjectRequest) {
    let recipients = active_users_with_permission(request.firm_id, LGPD_MANAGE_PERMISSION).await;
    let notice = NotifyPayload {
        firm_id: request.firm_id,
        legal_case_id: None,
        category: NotificationCategory::ClientActivity,
        kind: "lgpd_request".to_string(),
        title: "Novo pedido de titular de dados (LGPD)".to_string(),
        body: "Um cliente fez um pedido sobre os próprios dados pelo portal. O prazo de resposta já está correndo."
            .to_string(),
        link_url: Some(format!("/adm/lgpd/{}", request.id)),
        dedupe_key: Some(format!("lgpd_request:{}", request.id)),
    };
    send(recipients, notice).await;
}

/// Somebody wrote through the website. The members responsible for the contact's open matter hear of it.
pub async fn notify_website_contact(firm_id: i64, contact_id: i64, capture_entry_id: i64) {
    let recipients = contact_recipients(firm_id, contact_id).await;
    let notice = NotifyPayload {
        firm_id,
        legal_case_id: None,
        category: NotificationCategory::ClientActivity,
        kind: KIND_WEBSITE_CONTACT.to_string(),
        title: "Novo contato pelo site".to_string(),
        body: "Alguém escreveu para o escritório pelo site e espera uma resposta.".to_string(),
        link_url: Some(format!("/erp/crm/contacts/{contact_id}")),
        dedupe_key: Some(format!("website_contact:{capture_entry_id}")),
    };
    send(recipients, notice).await;
}

/// What the notice is about is already stored, so a failure here must not turn into an error for the client.
async fn send(recipients: laravel::Result<Vec<i64>>, notice: NotifyPayload) {
    let sent = match recipients {
        Ok(recipients) => notify_users(&recipients, &notice).await,
        Err(error) => Err(error),
    };
    if sent.is_err() {
        tracing::warn!(firm_id = notice.firm_id, kind = %notice.kind, "staff notice could not be stored");
    }
}

/// The responsible lawyer; without one who can open the case, its team; without a team, the administrators. The team
/// comes first because administrators may not see a confidential case, and then nobody would hear of the file.
async fn upload_recipients(legal_case: &LegalCase) -> laravel::Result<Vec<i64>> {
    let with_access = CaseMember::with_access(legal_case).await?;
    if let Some(responsible) = legal_case.responsible_user_id.filter(|id| with_access.contains(id)) {
        return Ok(vec![responsible]);
    }
    if !with_access.is_empty() {
        return Ok(with_access);
    }
    active_users_with_permission(legal_case.firm_id, ADMINISTRATION_PERMISSION).await
}

/// The responsible member and the assistant of the contact's open matters, as for a due follow-up.
async fn contact_recipients(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<i64>> {
    let responsible: Vec<i64> = db::query!(
        "SELECT DISTINCT member.user_id FROM opportunities o
         JOIN firm_user member ON member.firm_id = o.firm_id
              AND member.id IN (o.responsible_member_id, o.assistant_membership_id)
         WHERE o.firm_id = {firm_id} AND o.contact_id = {contact_id} AND o.status = 'open'
           AND member.active AND member.status = 'ativo' AND member.removed_at IS NULL"
    )
    .select_as::<(i64,)>()
    .await?
    .into_iter()
    .map(|(user_id,)| user_id)
    .collect();
    if responsible.is_empty() {
        return active_users_with_permission(firm_id, ADMINISTRATION_PERMISSION).await;
    }
    Ok(responsible)
}
