use laravel::auth::Authenticated;
use laravel::db::{self, query};
use laravel::inertia::{self, Page, Props, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;

use super::{contact_interactions, follow_ups, funnel, intake_checklists};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::contact_consent::{ConsentPurpose, ContactConsentPolicy};
use crate::models::contact_interaction::ContactInteractionPolicy;
use crate::models::opportunity::OpportunityPolicy;
use crate::models::{Contact, ContactPolicy, Profile, User, record_activity};
use crate::services::channel_capture::{self, CaptureChannel, CapturePayload, CaptureSender};
use crate::services::contact_intake::{self, ConsentChoices};

pub fn routes(route: &mut Router) {
    route.post("/erp/crm/contatos/{id}/eliminacao", super::crm_retention::store);
    route.get("/erp/crm/registros-de-conflito", super::crm_retention::index);
    route.get("/erp/crm/registros-de-conflito/{id}", super::crm_retention::show);
    route.get("/erp/crm/contacts", index);
    route.get("/erp/crm/contacts.csv", export_csv);
    route.get("/erp/crm/clientes", index);
    route.get("/erp/crm/triagem", create);
    route.post("/erp/crm/contacts", store);
    route.get("/erp/crm/contacts/{id}", show);
    route.patch("/erp/crm/oportunidades/{id}/triagem", update_triage);
    route.get("/erp/crm/contatos/{id}/destinos", merge_targets);
    route.post("/erp/crm/contatos/{id}/mesclar", merge);
    route.post("/erp/crm/contacts/{id}/interactions", contact_interactions::store);
    route.delete("/erp/crm/contacts/{id}/consents/{purpose}", revoke);
}

#[laravel::query]
#[derive(Serialize)]
pub struct ContactFilters {
    #[validate(max_length(120))]
    pub q: Option<String>,
    #[serde(rename = "type")]
    #[validate(one_of("lead", "client"))]
    pub contact_type: Option<String>,
    #[validate(max_length(64))]
    pub status: Option<String>,
    #[validate(max_length(64))]
    pub source: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreContactInput {
    pub practice_area: Option<String>,
    #[validate(required.message("Informe o nome."), max_length(255).message("Use até :max caracteres."))]
    pub name: String,
    #[validate(email.message("Informe um e-mail válido."), max_length(255).message("Use até :max caracteres."))]
    pub email: Option<String>,
    #[validate(max_length(50).message("Use até :max caracteres."))]
    pub phone: Option<String>,
    #[validate(max_length(255).message("Use até :max caracteres."))]
    pub subject: Option<String>,
    #[validate(max_length(5000).message("Use até :max caracteres."))]
    pub description: Option<String>,
    #[validate(one_of("telefone", "presencial").message("Selecione telefone ou presencial."))]
    pub channel: Option<String>,
    #[serde(default)]
    pub service_sensitive_data: bool,
    #[serde(default)]
    pub newsletter: bool,
    #[validate(max_length(32))]
    pub consent_text_version: Option<String>,
}

#[derive(db::FromRow, Serialize)]
struct ContactListRow {
    id: i64,
    name: String,
    email: Option<String>,
    phone: Option<String>,
    contact_type: String,
    status: String,
    source: String,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<ContactFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ContactPolicy::view_any, ctx.firm.id).await?;

    let condition = contact_condition(ctx.firm.id, &filters);
    let contacts = db::table("contacts")
        .select(["id", "name", "email", "phone", "contact_type", "status", "source"])
        .filter(condition)
        .order_by(Contact::created_at.desc())
        .order_by(Contact::id.desc())
        .paginate::<ContactListRow>(25)
        .await?
        .with_query_string();

    let can_create = ContactPolicy::create(&user, ctx.firm.id).await;
    Ok(inertia::render(
        "Erp/Crm/Contacts",
        props! {
            firm => ctx.firm,
            contacts => contacts,
            filters => filters,
            can_create => can_create,
        },
    )
    .without_ssr())
}

pub async fn export_csv(
    Authenticated(user): Authenticated<User>,
    Query(filters): Query<ContactFilters>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ContactPolicy::view_any, ctx.firm.id).await?;
    crate::services::export_guard::authorize_and_check_rate_limit(ctx.firm.id, user.id).await?;

    let condition = contact_condition(ctx.firm.id, &filters);
    let contacts = db::table("contacts")
        .select(["id", "name", "email", "phone", "contact_type", "status", "source"])
        .filter(condition)
        .order_by(Contact::id.desc())
        .limit(5000)
        .get::<ContactListRow>()
        .await?;

    let row_count = contacts.len();
    let csv = contacts_csv(&contacts);
    crate::services::export_guard::record_export(ctx.firm.id, user.id, "contacts_csv", row_count).await?;

    Ok(
        laravel::http::Download::new("contatos.csv", csv.into_bytes())
            .content_type("text/csv; charset=utf-8")
            .with_headers([
                ("cache-control", "private, no-store"),
                ("x-content-type-options", "nosniff"),
            ])
            .into_response(),
    )
}

/// CSV body for the contact export: a header row, then one CRLF-terminated line per contact.
fn contacts_csv(contacts: &[ContactListRow]) -> String {
    let mut csv = vec!["id,nome,email,telefone,tipo,status,origem".to_owned()];
    for c in contacts {
        csv.push(format!(
            "{},{},{},{},{},{},{}",
            c.id,
            crate::services::export_guard::csv_cell(&c.name),
            crate::services::export_guard::csv_cell(c.email.as_deref().unwrap_or("")),
            crate::services::export_guard::csv_cell(c.phone.as_deref().unwrap_or("")),
            crate::services::export_guard::csv_cell(&c.contact_type),
            crate::services::export_guard::csv_cell(&c.status),
            crate::services::export_guard::csv_cell(&c.source),
        ));
    }
    csv.join("\r\n") + "\r\n"
}

pub async fn create(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ContactPolicy::create, ctx.firm.id).await?;
    let legal_triage = can_perform_legal_triage(&ctx).await?;

    Ok(inertia::render(
        "Erp/Crm/Triage",
        props! {
            firm => ctx.firm,
            legal_triage => legal_triage,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<StoreContactInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(ContactPolicy::create, ctx.firm.id).await?;
    let legal_triage = can_perform_legal_triage(&ctx).await?;
    let consents = ConsentChoices {
        sensitive_data: legal_triage && input.service_sensitive_data,
        newsletter: legal_triage && input.newsletter,
        text_version: input.consent_text_version,
    };
    check_consent_evidence(&consents, input.channel.is_some(), input.email.is_some())?;

    let consent_channel = input.channel.unwrap_or_else(|| "staff".to_owned());
    channel_capture::capture(
        ctx.firm.id,
        CaptureChannel::Manual,
        CaptureSender {
            name: Some(input.name),
            email: input.email,
            email_verified: true,
            phone: input.phone,
            phone_verified: true,
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("staff_triage".to_owned()),
            practice_area: input.practice_area,
            subject: input.subject.filter(|_| legal_triage),
            description: input.description.filter(|_| legal_triage),
            consent_channel: Some(consent_channel),
            actor_user_id: Some(user.id),
            consents,
            ..Default::default()
        },
    )
    .await?;

    Ok(Redirect::to("/erp/crm/contacts"))
}

/// Consents that need evidence are refused without it: a channel for any consent, an e-mail for newsletters.
fn check_consent_evidence(consents: &ConsentChoices, has_channel: bool, has_email: bool) -> laravel::Result<()> {
    if (consents.sensitive_data || consents.newsletter) && !has_channel {
        let mut errors = InvalidInput::new();
        errors.add("channel", "Informe o canal em que a autorização foi dada.");
        return Err(errors.into());
    }
    if consents.newsletter && !has_email {
        let mut errors = InvalidInput::new();
        errors.add("email", "Informe o e-mail autorizado para receber novidades.");
        return Err(errors.into());
    }
    Ok(())
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(contact_id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let contact = find_contact(ctx.firm.id, contact_id).await?;
    user.authorize(ContactPolicy::view, &contact).await?;
    let legal_triage = can_perform_legal_triage(&ctx).await?;
    let can_revoke = ContactPolicy::create(&user, ctx.firm.id).await;
    let consents = consent_summaries(&user, ctx.firm.id, contact.id).await?;

    user.authorize(ContactInteractionPolicy::view_any, ctx.firm.id).await?;
    let member_id = ctx.membership.id;
    let assisted_ids = assisted_opportunity_ids(ctx.firm.id, contact.id, member_id).await?;
    let can_log_interactions = !assisted_ids.is_empty()
        || (ctx.membership.supervision_kind.is_none() && ContactInteractionPolicy::create(&user, ctx.firm.id).await);
    let related = related_props(&user, &ctx, &contact, legal_triage, can_revoke).await?;

    let mut props = props! {
        portal_access => crate::models::PortalAccess::find_for_contact(ctx.firm.id, contact.id).await?,
        can_manage_portal => crate::models::PortalAccessPolicy::manage(&user, ctx.firm.id).await,
        firm => &ctx.firm,
        contact => &contact,
        subject => contact.subject.as_deref().filter(|_| legal_triage || !assisted_ids.is_empty()),
        description => contact.description.as_deref().filter(|_| legal_triage || !assisted_ids.is_empty()),
        consents => consents,
        can_revoke => can_revoke,
        can_erase => ContactPolicy::erase(&user, &contact).await,
        retention_due => crate::services::crm_retention::due(ctx.firm.id, contact.id).await?,
        can_log_interactions => can_log_interactions,
        legal_interactions => legal_triage || !assisted_ids.is_empty(),
        is_supervised => ctx.membership.supervision_kind.is_some(),
        assisted_ids => assisted_ids,
        assistant_manager_id => member_id,
        assistant_options => funnel::assistant_options(&user, ctx.firm.id).await?,
        can_manage_conflicts => OpportunityPolicy::manage_conflicts(&user, ctx.firm.id).await,
    };
    props.extend(related);
    Ok(inertia::render("Erp/Crm/ContactDetail", props)
        .without_ssr()
        .encrypt_history(true)
        .with_header("cache-control", "private, no-store"))
}

/// Consent summaries for the detail page; only consents the viewer may see are listed.
async fn consent_summaries(user: &User, firm_id: i64, contact_id: i64) -> laravel::Result<Vec<serde_json::Value>> {
    let mut consents = Vec::new();
    for purpose in ConsentPurpose::ALL {
        if let Some(consent) = contact_intake::current_consent(firm_id, contact_id, purpose).await? {
            user.authorize(ContactConsentPolicy::view, &consent).await?;
            consents.push(json!({
                "purpose": consent.purpose,
                "status": consent.status,
                "revoked_at": consent.revoked_at,
            }));
        }
    }
    Ok(consents)
}

/// Ids of the opportunities on this contact that the viewing member assists.
async fn assisted_opportunity_ids(firm_id: i64, contact_id: i64, member_id: i64) -> laravel::Result<Vec<i64>> {
    let ids = query!(
        "SELECT id FROM opportunities WHERE firm_id = {firm_id}
        AND contact_id = {contact_id} AND assistant_membership_id = {member_id}"
    )
    .select_as::<(i64,)>()
    .await?
    .into_iter()
    .map(|(id,)| id)
    .collect::<Vec<_>>();
    Ok(ids)
}

/// Record lists for the contact detail page: interactions, opportunities, follow-ups, checklists and
/// the pickers they need. Loaded in the same order the page always used.
async fn related_props(
    user: &User,
    ctx: &FirmContext,
    contact: &Contact,
    legal_triage: bool,
    can_revoke: bool,
) -> laravel::Result<Props> {
    let firm_id = ctx.firm.id;
    let interactions = contact_interactions::timeline(firm_id, contact.id, legal_triage, ctx.membership.id).await?;
    let opportunities = funnel::contact_opportunities(firm_id, contact.id).await?;
    let follow_ups = follow_ups::for_contact(user, firm_id, contact.id).await?;
    let checklists = intake_checklists::for_contact(firm_id, contact.id).await?;
    let checklist_templates = if can_revoke {
        intake_checklists::template_options(firm_id).await?
    } else {
        Vec::new()
    };
    let can_edit_opportunities = legal_triage && OpportunityPolicy::manage(user, firm_id).await;
    let opportunity_members = if can_edit_opportunities {
        funnel::eligible_members(firm_id).await?
    } else {
        Vec::new()
    };
    Ok(props! {
        interactions => interactions,
        opportunities => opportunities,
        follow_ups => follow_ups,
        checklists => checklists,
        checklist_templates => checklist_templates,
        can_edit_opportunities => can_edit_opportunities,
        opportunity_members => opportunity_members,
    })
}

pub async fn revoke(
    Authenticated(user): Authenticated<User>,
    Params((contact_id, purpose)): Params<(i64, String)>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let contact = find_contact(ctx.firm.id, contact_id).await?;
    user.authorize(ContactPolicy::create, ctx.firm.id).await?;
    let purpose = ConsentPurpose::parse(&purpose).ok_or_else(|| laravel::abort(404))?;
    contact_intake::revoke(&user, contact, purpose).await?;
    inertia::clear_history()?;

    Ok(Redirect::to(format!("/erp/crm/contacts/{contact_id}")))
}

pub(super) async fn find_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Contact> {
    Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.eq(contact_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

pub(super) async fn can_perform_legal_triage(ctx: &FirmContext) -> laravel::Result<bool> {
    let profile = Profile::find_or_fail(ctx.membership.profile_id).await?;
    Ok(matches!(profile.name.as_str(), "Administrator" | "AutonomousLawyer"))
}

#[laravel::input]
#[validate(authenticated)]
struct TriageInput {
    #[validate(max_length(200))]
    subject: Option<String>,
    #[validate(max_length(5000))]
    description: Option<String>,
}

async fn update_triage(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    let contact_id = db::transaction(async |_| triage_contact(&user, firm_id, id, request).await).await?;
    Ok(Redirect::to(format!("/erp/crm/contacts/{contact_id}")))
}

/// Locks the opportunity's contact, replaces its triage text and records that it changed.
async fn triage_contact(user: &User, firm_id: i64, id: i64, request: Request) -> laravel::Result<i64> {
    let opportunity = crate::services::crm_funnel::find_opportunity(firm_id, id).await?;
    let contact_id = opportunity.contact_id;
    query!("SELECT id FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id} FOR UPDATE")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let opportunity = crate::services::crm_funnel::lock_opportunity(firm_id, id).await?;
    user.authorize(OpportunityPolicy::assist, &opportunity).await?;
    let mut contact = find_contact(firm_id, contact_id).await?;
    if contact.anonymized_at.is_some() {
        return Err(laravel::abort(403));
    }
    let input: TriageInput = request.validate().await?;
    update!(contact {
        subject: input.subject.filter(|value| !value.trim().is_empty()),
        description: input.description.filter(|value| !value.trim().is_empty()),
    })
    .await?;
    // The audit records that triage changed, never its content (rule 6, LGPD minimization).
    record_activity(
        Some(firm_id),
        Some(user.id),
        "contact.triage_updated",
        Some("Contact"),
        Some(contact_id),
        json!({"contact_id": contact_id, "opportunity_id": id}),
    )
    .await?;
    Ok(contact_id)
}

fn search_condition(term: &str) -> db::Condition {
    Contact::name.contains(term) | Contact::email.contains(term) | Contact::phone.contains(term)
}

/// Firm scope plus the list filters shared by the contacts page and its CSV export.
fn contact_condition(firm_id: i64, filters: &ContactFilters) -> db::Condition {
    let mut condition = Contact::firm_id.eq(firm_id);
    if let Some(term) = filters.q.as_deref().map(str::trim).filter(|term| !term.is_empty()) {
        condition &= search_condition(term);
    }
    if let Some(value) = &filters.contact_type {
        condition &= Contact::contact_type.eq(value);
    }
    if let Some(value) = &filters.status {
        condition &= Contact::status.eq(value);
    }
    if let Some(value) = &filters.source {
        condition &= Contact::source.eq(value);
    }
    condition
}

#[derive(Serialize, db::FromRow)]
struct MergeTarget {
    id: i64,
    name: String,
    email: Option<String>,
    phone: Option<String>,
    contact_type: String,
}

async fn merge_targets(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Query(filters): Query<ContactFilters>,
) -> laravel::Result<impl IntoResponse> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    let source = find_contact(firm_id, id).await?;
    user.authorize(ContactPolicy::erase, &source).await?;
    let targets = match filters.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        Some(q) => {
            db::table("contacts")
                .select(["id", "name", "email", "phone", "contact_type"])
                .filter(
                    Contact::firm_id.eq(firm_id)
                        & Contact::id.ne(id)
                        & Contact::anonymized_at.is_null()
                        & search_condition(q),
                )
                .order_by(Contact::name.asc())
                .order_by(Contact::id.asc())
                .limit(20)
                .get::<MergeTarget>()
                .await?
        }
        None => Vec::new(),
    };
    Ok(Json(targets).with_header("cache-control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
struct MergeInput {
    target_contact_id: i64,
}

async fn merge(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let firm_id = ctx.firm.id;
    let source = find_contact(firm_id, id).await?;
    user.authorize(ContactPolicy::erase, &source).await?;
    let input: MergeInput = request.parse()?;
    find_contact(firm_id, input.target_contact_id).await?;
    let input: MergeInput = request.validate().await?;
    crate::services::contact_merge::merge(&user, firm_id, id, input.target_contact_id).await?;
    inertia::clear_history()?;
    Ok(Redirect::to(format!("/erp/crm/contacts/{}", input.target_contact_id)))
}
