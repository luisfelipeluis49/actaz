use laravel::auth::Authenticated;
use laravel::db::{self, Transaction};
use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use super::portal_releases::{CaseNotices, tell_client};
use crate::http::links::firm_address;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    Contact, ContactPolicy, Deadline, DocumentRequirement, Firm, LegalCase, LegalCasePolicy, PortalAccessPolicy,
    Publication, User, record_activity,
};
use crate::services::crm_funnel::field_error;
use crate::services::portal::{self, InvitationOutcome, RequestNotice};
use crate::support::lenient_encrypted::{LenientEncrypted, NotThePlaceholder};

#[laravel::input]
#[validate(authenticated)]
pub struct CasePortalInput {
    pub portal_enabled: bool,
    #[validate(max_length(1000).message("Use até :max caracteres."), NotThePlaceholder)]
    pub portal_status_summary: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct PublicationPortalInput {
    pub portal_visible: bool,
    #[validate(max_length(2000).message("Use até :max caracteres."), NotThePlaceholder)]
    pub portal_summary: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DeadlinePortalInput {
    pub portal_visible: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RequirementPortalInput {
    pub portal_requested: bool,
    #[validate(max_length(1000).message("Use até :max caracteres."), NotThePlaceholder)]
    pub portal_instruction: Option<String>,
    pub portal_due_on: Option<laravel::time::civil::Date>,
    #[validate(max_length(1000).message("Use até :max caracteres."), NotThePlaceholder)]
    pub portal_client_message: Option<String>,
}

pub fn routes(route: &mut Router) {
    route.post("/erp/crm/contacts/{id}/portal/convite", invite_contact);
    route.post("/erp/crm/contacts/{id}/portal/suspender", suspend_contact);
    route.post("/erp/crm/contacts/{id}/portal/revogar", revoke_contact);
    route.put("/erp/juridico/cases/{id}/portal", update_case_portal);
    route.put(
        "/erp/juridico/cases/{case_id}/publicacoes/{pub_id}/portal",
        update_publication_portal,
    );
    route.put(
        "/erp/juridico/cases/{case_id}/prazos/{deadline_id}/portal",
        update_deadline_portal,
    );
    route.put(
        "/erp/juridico/processos/{case_id}/documentos-exigidos/{id}/portal",
        update_requirement_portal,
    );
}

fn req_ip(request: &Request) -> Option<String> {
    Some(request.ip().to_string())
}

fn req_ua(request: &Request) -> Option<String> {
    request.header("user-agent").map(str::to_owned)
}

async fn find_firm_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Contact> {
    Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// The address the invitation goes to, or why this contact cannot be invited. The portal sends its login there, so it
/// must open no other access.
async fn invitation_address(contact: &Contact) -> laravel::Result<&str> {
    if contact.anonymized_at.is_some() {
        return Err(field_error("portal", "Contato anonimizado não pode acessar o portal."));
    }
    let Some(email) = contact.email.as_deref().map(str::trim).filter(|e| !e.is_empty()) else {
        return Err(field_error(
            "portal",
            "Cadastre um e-mail no contato antes de convidar para o portal.",
        ));
    };
    if portal::email_opens_another_access(contact.firm_id, contact.id, email).await? {
        return Err(field_error(
            "portal",
            "Outro contato já entra no portal com este e-mail. Use outro e-mail, ou revogue o acesso do outro contato.",
        ));
    }
    Ok(email)
}

async fn invite_contact(
    Authenticated(user): Authenticated<User>,
    Params(contact_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PortalAccessPolicy::manage, ctx.firm.id).await?;
    let contact = find_firm_contact(ctx.firm.id, contact_id).await?;
    user.authorize(ContactPolicy::view, &contact).await?;

    let email = invitation_address(&contact).await?;
    let origin = firm_address(&request, &ctx.firm);
    let ip = req_ip(&request);
    let ua = req_ua(&request);
    let invitation = portal::Invitation {
        actor_user_id: user.id,
        ip: ip.as_deref(),
        user_agent: ua.as_deref(),
        portal_origin: &origin,
    };
    let outcome = portal::invite_contact(&ctx.firm, &contact, email, invitation).await?;
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "contact.portal_invited",
        Some("contact"),
        Some(contact.id),
        json!({}),
    )
    .await?;

    let status = match outcome {
        InvitationOutcome::Queued => "Acesso ao portal liberado. O convite vai por e-mail para o cliente.",
        InvitationOutcome::AccessRestored => {
            "Acesso ao portal liberado de novo. O cliente recebeu o convite há menos de 10 minutos, por isso não vai outro."
        }
    };
    Ok(Redirect::to(format!("/erp/crm/contacts/{}", contact.id)).with("status", status))
}

async fn suspend_contact(
    Authenticated(user): Authenticated<User>,
    Params(contact_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PortalAccessPolicy::manage, ctx.firm.id).await?;
    let contact = find_firm_contact(ctx.firm.id, contact_id).await?;
    user.authorize(ContactPolicy::view, &contact).await?;

    let ip = req_ip(&request);
    let ua = req_ua(&request);
    portal::suspend_access(ctx.firm.id, contact.id, user.id, ip.as_deref(), ua.as_deref()).await?;
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "contact.portal_suspended",
        Some("contact"),
        Some(contact.id),
        json!({}),
    )
    .await?;

    Ok(Redirect::to(format!("/erp/crm/contacts/{}", contact.id))
        .with("status", "Acesso ao Portal do Cliente suspenso."))
}

async fn revoke_contact(
    Authenticated(user): Authenticated<User>,
    Params(contact_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PortalAccessPolicy::manage, ctx.firm.id).await?;
    let contact = find_firm_contact(ctx.firm.id, contact_id).await?;
    user.authorize(ContactPolicy::view, &contact).await?;

    let ip = req_ip(&request);
    let ua = req_ua(&request);
    portal::revoke_access(ctx.firm.id, contact.id, user.id, ip.as_deref(), ua.as_deref()).await?;
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "contact.portal_revoked",
        Some("contact"),
        Some(contact.id),
        json!({}),
    )
    .await?;

    Ok(Redirect::to(format!("/erp/crm/contacts/{}", contact.id))
        .with("status", "Acesso ao Portal do Cliente revogado."))
}

/// Trims a free-text value and drops it when nothing is left.
fn non_blank(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// Audit entry for switching the client portal on or off for a case.
async fn record_case_portal_change(
    firm_id: i64,
    legal_case: &LegalCase,
    actor_id: i64,
    enabled: bool,
) -> laravel::Result<()> {
    portal::record_audit(
        firm_id,
        legal_case.contact_id,
        Some(legal_case.id),
        Some(actor_id),
        if enabled {
            "portal.case.enabled"
        } else {
            "portal.case.disabled"
        },
        None,
        None,
        json!({}),
    )
    .await?;
    Ok(())
}

/// Tells the client of a released case about the requests and releases they have not heard of. An e-mail about what they
/// no longer have is stopped.
async fn notify_client_of_case(firm: &Firm, legal_case: &LegalCase, origin: &str) -> laravel::Result<CaseNotices> {
    let Some(contact_id) = legal_case.contact_id else {
        return Ok(CaseNotices::NONE);
    };
    if legal_case.is_released_to_client() {
        return Ok(CaseNotices {
            releases: tell_client(firm, contact_id, origin).await,
            requests: portal::notify_open_requests(firm, contact_id, origin).await?,
        });
    }
    portal::withdraw_empty_notices(firm.id, contact_id).await?;
    Ok(CaseNotices::NONE)
}

async fn update_case_portal(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let origin = firm_address(&request, &ctx.firm);
    let input = request.validate::<CasePortalInput>().await?;
    user.authorize(PortalAccessPolicy::manage, ctx.firm.id).await?;
    let mut legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    if input.portal_enabled && !legal_case.can_be_released_to_client() {
        return Err(field_error(
            "portal_enabled",
            "Processos em segredo de justiça nunca podem ser exibidos no Portal do Cliente.",
        ));
    }

    let summary_encrypted = legal_case
        .portal_status_summary_encrypted
        .after_form(non_blank(input.portal_status_summary.as_deref()))
        .await?;

    update!(legal_case {
        portal_enabled: input.portal_enabled,
        portal_status_summary_encrypted: summary_encrypted,
    })
    .await?;

    record_case_portal_change(ctx.firm.id, &legal_case, user.id, input.portal_enabled).await?;
    let notices = notify_client_of_case(&ctx.firm, &legal_case, &origin).await?;

    Ok(Redirect::to(format!("/erp/juridico/cases/{}", legal_case.id)).with("status", notices.status()))
}

/// Locked until the summary is saved, so it cannot land on a publication that is just moving to another case.
async fn lock_publication(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    legal_case_id: i64,
    pub_id: i64,
) -> laravel::Result<Publication> {
    tx.query("SELECT id FROM publications WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(pub_id)
        .scalar::<i64>()
        .await?;
    Publication::query()
        .filter(
            Publication::firm_id.eq(firm_id)
                & Publication::legal_case_id.eq(Some(legal_case_id))
                & Publication::id.eq(pub_id),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// A publication can only be shown to the client with a plain-language summary.
fn require_summary(portal_visible: bool, summary: Option<&str>) -> laravel::Result<()> {
    if portal_visible && summary.is_none() {
        return Err(field_error(
            "portal_summary",
            "Informe um resumo em linguagem clara antes de exibir ao cliente.",
        ));
    }
    Ok(())
}

async fn save_publication_portal(
    mut publication: Publication,
    input: &PublicationPortalInput,
    user_id: i64,
) -> laravel::Result<()> {
    let summary = non_blank(input.portal_summary.as_deref());
    require_summary(input.portal_visible, summary.as_deref())?;
    if summary.is_none() && publication.portal_summary_encrypted.is_unreadable() {
        // The form shows it as an empty field, so an empty one is no order to delete it (#519).
        return update!(publication { portal_visible: false }).await;
    }
    let approved_at = summary.as_ref().map(|_| laravel::now().timestamp());
    update!(publication {
        portal_visible: input.portal_visible,
        portal_summary_approved_by_id: approved_at.map(|_| user_id),
        portal_summary_approved_at: approved_at,
        portal_summary_encrypted: summary,
    })
    .await?;
    Ok(())
}

async fn update_publication_portal(
    Authenticated(user): Authenticated<User>,
    Params((case_id, pub_id)): Params<(i64, i64)>,
    Valid(input): Valid<PublicationPortalInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PortalAccessPolicy::manage, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    if input.portal_visible && !legal_case.can_be_released_to_client() {
        return Err(field_error(
            "portal_visible",
            "Processos em segredo de justiça não podem exibir andamentos no portal.",
        ));
    }

    db::transaction(async |tx| {
        let publication = lock_publication(tx, ctx.firm.id, legal_case.id, pub_id).await?;
        save_publication_portal(publication, &input, user.id).await
    })
    .await?;

    Ok(Redirect::to(format!("/erp/juridico/cases/{}", legal_case.id))
        .with("status", "Visibilidade do andamento atualizada."))
}

async fn update_deadline_portal(
    Authenticated(user): Authenticated<User>,
    Params((case_id, deadline_id)): Params<(i64, i64)>,
    Valid(input): Valid<DeadlinePortalInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PortalAccessPolicy::manage, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    let mut deadline = Deadline::query()
        .filter(
            Deadline::firm_id.eq(ctx.firm.id)
                & Deadline::legal_case_id.eq(legal_case.id)
                & Deadline::id.eq(deadline_id),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if input.portal_visible {
        ensure_releasable(&legal_case, &deadline).await?;
    }

    update!(deadline {
        portal_visible: input.portal_visible,
    })
    .await?;

    Ok(Redirect::to(format!("/erp/juridico/cases/{}", legal_case.id))
        .with("status", "Visibilidade do prazo atualizada."))
}

async fn ensure_releasable(legal_case: &LegalCase, deadline: &Deadline) -> laravel::Result<()> {
    if !legal_case.can_be_released_to_client() {
        return Err(field_error(
            "portal_visible",
            "Processos em segredo de justiça não podem exibir prazos no portal.",
        ));
    }
    if deadline.has_moved_publication().await? {
        return Err(field_error(
            "portal_visible",
            "A publicação deste prazo foi movida para outro processo. Confira o prazo antes de liberar.",
        ));
    }
    Ok(())
}

/// What staff read after saving a request: whether the client hears of a new one. The e-mail is only queued here.
fn request_status(new_request: bool, notice: RequestNotice) -> &'static str {
    match (new_request, notice) {
        (false, _) => "Solicitação no Portal do Cliente atualizada.",
        (true, RequestNotice::Queued) => "Solicitação salva. O aviso vai por e-mail para o cliente.",
        (true, RequestNotice::QueuedForLater) => {
            "Solicitação salva. O cliente recebeu um aviso há pouco; o próximo vai por e-mail em até 10 minutos."
        }
        (true, RequestNotice::None) => {
            "Solicitação salva, mas o cliente ainda não foi avisado. Para isso, o processo precisa estar liberado no \
             portal, o cliente precisa de um e-mail cadastrado e de acesso ao portal, e o envio de e-mails precisa \
             estar configurado neste sistema."
        }
    }
}

/// Only the case's client can see and answer a request in the portal. A document of somebody else, or of the client the
/// case had before, would wait for a person who never hears of it.
fn ensure_client_can_answer(req: &DocumentRequirement, legal_case: &LegalCase) -> laravel::Result<()> {
    if !legal_case.can_be_released_to_client() {
        return Err(field_error(
            "portal_requested",
            "Processos em segredo de justiça não podem solicitar documentos pelo portal.",
        ));
    }
    if legal_case.contact_id == Some(req.contact_id) {
        return Ok(());
    }
    Err(field_error(
        "portal_requested",
        "Este documento é de outra pessoa, não do cliente atual do processo. Troque a pessoa do documento antes de \
         pedi-lo pelo portal.",
    ))
}

async fn texts_for_client(
    req: &DocumentRequirement,
    input: &RequirementPortalInput,
) -> laravel::Result<(LenientEncrypted<String>, LenientEncrypted<String>)> {
    let instruction = non_blank(input.portal_instruction.as_deref());
    let message = non_blank(input.portal_client_message.as_deref());
    Ok((
        req.portal_instruction_encrypted.after_form(instruction).await?,
        req.portal_client_message_encrypted.after_form(message).await?,
    ))
}

async fn update_requirement_portal(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let origin = firm_address(&request, &ctx.firm);
    let input = request.validate::<RequirementPortalInput>().await?;
    user.authorize(PortalAccessPolicy::manage, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    let mut req = DocumentRequirement::find_in_case(ctx.firm.id, legal_case.id, id).await?;
    if input.portal_requested {
        ensure_client_can_answer(&req, &legal_case)?;
    }
    let new_request = input.portal_requested && !req.portal_requested;
    let notified_at = req.portal_notified_at.filter(|_| !new_request);
    let (instruction, client_message) = texts_for_client(&req, &input).await?;

    update!(req {
        portal_requested: input.portal_requested,
        portal_instruction_encrypted: instruction,
        portal_due_on: input.portal_due_on,
        portal_client_message_encrypted: client_message,
        portal_notified_at: notified_at,
    })
    .await?;
    if !req.portal_requested {
        portal::withdraw_empty_notices(ctx.firm.id, req.contact_id).await?;
    }
    let notice = if new_request {
        notify_client_of_case(&ctx.firm, &legal_case, &origin).await?.requests
    } else {
        RequestNotice::None
    };
    let status = request_status(new_request, notice);
    Ok(Redirect::to(format!("/erp/juridico/cases/{}", legal_case.id)).with("status", status))
}
