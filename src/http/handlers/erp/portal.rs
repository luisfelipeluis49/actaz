use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    Contact, ContactPolicy, Deadline, DocumentRequirement, LegalCase, LegalCasePolicy, PortalAccessPolicy, Publication,
    User, record_activity,
};
use crate::services::crm_funnel::field_error;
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

async fn invite_contact(
    Authenticated(user): Authenticated<User>,
    Params(contact_id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PortalAccessPolicy::manage, ctx.firm.id).await?;
    let contact = find_firm_contact(ctx.firm.id, contact_id).await?;
    user.authorize(ContactPolicy::view, &contact).await?;

    if contact.anonymized_at.is_some() {
        return Err(field_error("portal", "Contato anonimizado não pode acessar o portal."));
    }
    let Some(email) = contact.email.as_deref().map(str::trim).filter(|e| !e.is_empty()) else {
        return Err(field_error(
            "portal",
            "Cadastre um e-mail no contato antes de convidar para o portal.",
        ));
    };
    let _ = email;

    let ip = req_ip(&request);
    let ua = req_ua(&request);
    portal::invite_contact(&ctx.firm, &contact, user.id, ip.as_deref(), ua.as_deref()).await?;
    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "contact.portal_invited",
        Some("contact"),
        Some(contact.id),
        json!({}),
    )
    .await?;

    Ok(Redirect::to(format!("/erp/crm/contacts/{}", contact.id))
        .with("status", "Acesso ao Portal do Cliente habilitado."))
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

async fn update_case_portal(
    Authenticated(user): Authenticated<User>,
    Params(case_id): Params<i64>,
    Valid(input): Valid<CasePortalInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PortalAccessPolicy::manage, ctx.firm.id).await?;
    let mut legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    if input.portal_enabled && legal_case.is_sealed {
        return Err(field_error(
            "portal_enabled",
            "Processos em segredo de justiça nunca podem ser exibidos no Portal do Cliente.",
        ));
    }

    let summary_encrypted = input
        .portal_status_summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    update!(legal_case {
        portal_enabled: input.portal_enabled,
        portal_status_summary_encrypted: summary_encrypted,
    })
    .await?;

    portal::record_audit(
        ctx.firm.id,
        legal_case.contact_id,
        Some(legal_case.id),
        Some(user.id),
        if input.portal_enabled {
            "portal.case.enabled"
        } else {
            "portal.case.disabled"
        },
        None,
        None,
        json!({}),
    )
    .await?;

    Ok(Redirect::to(format!("/erp/juridico/cases/{}", legal_case.id))
        .with("status", "Configurações do Portal do Cliente atualizadas."))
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

    if input.portal_visible && legal_case.is_sealed {
        return Err(field_error(
            "portal_visible",
            "Processos em segredo de justiça não podem exibir andamentos no portal.",
        ));
    }

    let mut pub_row = Publication::query()
        .filter(
            Publication::firm_id.eq(ctx.firm.id)
                & Publication::legal_case_id.eq(Some(legal_case.id))
                & Publication::id.eq(pub_id),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let summary = input.portal_summary.as_deref().map(str::trim).filter(|s| !s.is_empty());

    if input.portal_visible && summary.is_none() {
        return Err(field_error(
            "portal_summary",
            "Informe um resumo em linguagem clara antes de exibir ao cliente.",
        ));
    }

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

    if input.portal_visible && legal_case.is_sealed {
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

async fn update_requirement_portal(
    Authenticated(user): Authenticated<User>,
    Params((case_id, id)): Params<(i64, i64)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let origin = request.origin();
    let input = request.parse::<RequirementPortalInput>()?;
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(PortalAccessPolicy::manage, ctx.firm.id).await?;
    let legal_case = LegalCase::find_visible(user.id, ctx.firm.id, case_id).await?;
    user.authorize(LegalCasePolicy::update, &legal_case).await?;

    if input.portal_requested && legal_case.is_sealed {
        return Err(field_error(
            "portal_requested",
            "Processos em segredo de justiça não podem solicitar documentos pelo portal.",
        ));
    }

    let mut req = DocumentRequirement::find_in_case(ctx.firm.id, legal_case.id, id).await?;
    let was_requested = req.portal_requested;

    let instruction_encrypted = input
        .portal_instruction
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let client_message_encrypted = input
        .portal_client_message
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    update!(req {
        portal_requested: input.portal_requested,
        portal_instruction_encrypted: instruction_encrypted,
        portal_due_on: input.portal_due_on,
        portal_client_message_encrypted: client_message_encrypted,
    })
    .await?;

    if input.portal_requested
        && !was_requested
        && let Some(contact) = Contact::query()
            .filter(Contact::firm_id.eq(ctx.firm.id) & Contact::id.eq(req.contact_id))
            .first()
            .await?
    {
        let portal_url = format!("{}/portal/processos/{}", origin.trim_end_matches('/'), legal_case.id);
        portal::notify_document_request(&ctx.firm, &contact, &mut req, &portal_url).await?;
    }

    Ok(Redirect::to(format!("/erp/juridico/cases/{}", legal_case.id))
        .with("status", "Solicitação no Portal do Cliente atualizada."))
}
