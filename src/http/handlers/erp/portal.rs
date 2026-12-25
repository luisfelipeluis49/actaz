use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::http::links::firm_address;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    Contact, ContactPolicy, Deadline, DocumentRequirement, LegalCase, LegalCasePolicy, PortalAccessPolicy, Publication,
    User, record_activity,
};
use crate::services::crm_funnel::field_error;
use crate::services::mail_delivery::mail_goes_to_the_log;
use crate::services::portal;

#[laravel::input]
#[validate(authenticated)]
pub struct CasePortalInput {
    pub portal_enabled: bool,
    #[validate(max_length(1000).message("Use até :max caracteres."))]
    pub portal_status_summary: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct PublicationPortalInput {
    pub portal_visible: bool,
    #[validate(max_length(2000).message("Use até :max caracteres."))]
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
    #[validate(max_length(1000).message("Use até :max caracteres."))]
    pub portal_instruction: Option<String>,
    pub portal_due_on: Option<laravel::time::civil::Date>,
    #[validate(max_length(1000).message("Use até :max caracteres."))]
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

/// The address the invitation goes to, or why this contact cannot be invited.
fn invitation_address(contact: &Contact) -> laravel::Result<&str> {
    if contact.anonymized_at.is_some() {
        return Err(field_error("portal", "Contato anonimizado não pode acessar o portal."));
    }
    let Some(email) = contact.email.as_deref().map(str::trim).filter(|e| !e.is_empty()) else {
        return Err(field_error(
            "portal",
            "Cadastre um e-mail no contato antes de convidar para o portal.",
        ));
    };
    if mail_goes_to_the_log(&laravel::config()) {
        return Err(field_error(
            "portal",
            "O convite não foi enviado: o envio de e-mails ainda não está configurado neste sistema.",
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

    let email = invitation_address(&contact)?;
    let origin = firm_address(&request, &ctx.firm);
    let ip = req_ip(&request);
    let ua = req_ua(&request);
    let invitation = portal::Invitation {
        actor_user_id: user.id,
        ip: ip.as_deref(),
        user_agent: ua.as_deref(),
        portal_origin: &origin,
    };
    portal::invite_contact(&ctx.firm, &contact, email, invitation).await?;
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "contact.portal_invited",
        Some("contact"),
        Some(contact.id),
        json!({}),
    )
    .await?;

    Ok(Redirect::to(format!("/erp/crm/contacts/{}", contact.id)).with(
        "status",
        "Acesso ao portal liberado. O convite vai por e-mail para o cliente.",
    ))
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

fn case_portal_status(client_told_of_requests: bool) -> &'static str {
    if client_told_of_requests {
        "Configurações do Portal do Cliente atualizadas. O cliente foi avisado por e-mail dos documentos pedidos."
    } else {
        "Configurações do Portal do Cliente atualizadas."
    }
}

async fn update_case_portal(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let origin = firm_address(&request, &ctx.firm);
    let input = request.parse::<CasePortalInput>()?;
    user.authorize(PortalAccessPolicy::manage, ctx.firm.id).await?;
    let mut legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    if input.portal_enabled && !legal_case.can_be_released_to_client() {
        return Err(field_error(
            "portal_enabled",
            "Processos em segredo de justiça nunca podem ser exibidos no Portal do Cliente.",
        ));
    }

    let summary_encrypted = non_blank(input.portal_status_summary.as_deref());

    update!(legal_case {
        portal_enabled: input.portal_enabled,
        portal_status_summary_encrypted: summary_encrypted,
    })
    .await?;

    record_case_portal_change(ctx.firm.id, &legal_case, user.id, input.portal_enabled).await?;
    let told = portal::notify_open_requests(&ctx.firm, &legal_case, &origin).await?;

    Ok(Redirect::to(format!("/erp/juridico/cases/{}", legal_case.id)).with("status", case_portal_status(told)))
}

async fn find_publication(firm_id: i64, legal_case_id: i64, pub_id: i64) -> laravel::Result<Publication> {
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

    let mut pub_row = find_publication(ctx.firm.id, legal_case.id, pub_id).await?;
    let summary = input.portal_summary.as_deref().map(str::trim).filter(|s| !s.is_empty());
    require_summary(input.portal_visible, summary)?;

    let summary_encrypted = summary.map(str::to_owned);
    let (approved_by, approved_at) = if summary_encrypted.is_some() {
        (Some(user.id), Some(laravel::now().timestamp()))
    } else {
        (None, None)
    };

    update!(pub_row {
        portal_visible: input.portal_visible,
        portal_summary_encrypted: summary_encrypted,
        portal_summary_approved_by_id: approved_by,
        portal_summary_approved_at: approved_at,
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

    if input.portal_visible && !legal_case.can_be_released_to_client() {
        return Err(field_error(
            "portal_visible",
            "Processos em segredo de justiça não podem exibir prazos no portal.",
        ));
    }

    let mut deadline = Deadline::query()
        .filter(
            Deadline::firm_id.eq(ctx.firm.id)
                & Deadline::legal_case_id.eq(legal_case.id)
                & Deadline::id.eq(deadline_id),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    update!(deadline {
        portal_visible: input.portal_visible,
    })
    .await?;

    Ok(Redirect::to(format!("/erp/juridico/cases/{}", legal_case.id))
        .with("status", "Visibilidade do prazo atualizada."))
}

/// What staff read after saving a request: whether the client knows of a new one.
fn request_status(new_request: bool, client_told: bool) -> &'static str {
    match (new_request, client_told) {
        (false, _) => "Solicitação no Portal do Cliente atualizada.",
        (true, true) => "Solicitação enviada. O cliente foi avisado por e-mail.",
        (true, false) => {
            "Solicitação salva, mas o cliente ainda não foi avisado. Para isso, o processo precisa estar liberado no \
             portal e o cliente precisa de um e-mail cadastrado e de acesso ao portal."
        }
    }
}

async fn update_requirement_portal(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let origin = firm_address(&request, &ctx.firm);
    let input = request.parse::<RequirementPortalInput>()?;
    user.authorize(PortalAccessPolicy::manage, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    if input.portal_requested && !legal_case.can_be_released_to_client() {
        return Err(field_error(
            "portal_requested",
            "Processos em segredo de justiça não podem solicitar documentos pelo portal.",
        ));
    }

    let mut req = DocumentRequirement::find_in_case(ctx.firm.id, legal_case.id, id).await?;
    let new_request = input.portal_requested && !req.portal_requested;
    let notified_at = req.portal_notified_at.filter(|_| !new_request);
    let instruction_encrypted = non_blank(input.portal_instruction.as_deref());
    let client_message_encrypted = non_blank(input.portal_client_message.as_deref());

    update!(req {
        portal_requested: input.portal_requested,
        portal_instruction_encrypted: instruction_encrypted,
        portal_due_on: input.portal_due_on,
        portal_client_message_encrypted: client_message_encrypted,
        portal_notified_at: notified_at,
    })
    .await?;
    let told = new_request && portal::notify_document_request(&ctx.firm, &mut req, &origin).await?;

    Ok(
        Redirect::to(format!("/erp/juridico/cases/{}", legal_case.id))
            .with("status", request_status(new_request, told)),
    )
}
