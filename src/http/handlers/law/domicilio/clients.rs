//! Client companies followed in the Domicílio (#82, J1).

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use serde::Serialize;
use serde_json::json;

use super::communications::{CommunicationRow, rows};
use super::{client_path, field_error, log_admin};
use crate::config::services::Domicilio;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::domicilio::{DomicilioClient, DomicilioCredential, DomicilioPolicy, DomicilioRepresentative};
use crate::models::{Contact, FirmUser, User};
use crate::support::br_documents::{mask_cpf, parse_cnpj};

#[laravel::input]
#[validate(authenticated)]
pub struct NewClientInput {
    #[validate(required.message("Selecione o cliente."))]
    pub contact_id: i64,
    #[validate(required.message("Informe o CNPJ."), max_length(20).message("CNPJ inválido."))]
    pub cnpj: String,
    #[validate(
        required.message("Informe a razão social."),
        max_length(255).message("Use no máximo :max caracteres.")
    )]
    pub legal_name: String,
    #[validate(
        required.message("Informe a natureza jurídica."),
        one_of(["private", "public"]).message("Natureza jurídica inválida.")
    )]
    pub legal_nature: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ClientInput {
    #[validate(
        required.message("Informe a razão social."),
        max_length(255).message("Use no máximo :max caracteres.")
    )]
    pub legal_name: String,
    #[validate(
        required.message("Informe a natureza jurídica."),
        one_of(["private", "public"]).message("Natureza jurídica inválida.")
    )]
    pub legal_nature: String,
    /// The end of the client contract: credentials are deleted at once and monitoring stops (#81 J6).
    #[validate(date.message("Informe uma data válida."))]
    pub contract_ended_on: Option<civil::Date>,
}

#[derive(Serialize)]
struct ClientRow {
    id: i64,
    legal_name: String,
    cnpj: String,
    legal_nature: String,
    checklist_complete: bool,
    monitoring_enabled: bool,
    has_credentials: bool,
    representatives: usize,
    last_listed_at: Option<Timestamp>,
    last_list_error: Option<String>,
    contract_ended_on: Option<civil::Date>,
}

#[derive(db::FromRow, Serialize)]
struct Option_ {
    id: i64,
    name: String,
}

pub async fn index(Authenticated(user): Authenticated<User>, config: Section<Domicilio>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DomicilioPolicy::view_any, ctx.firm.id).await?;
    let can_manage = DomicilioPolicy::manage(&user, ctx.firm.id).await;

    let clients = DomicilioClient::query()
        .filter(DomicilioClient::firm_id.eq(ctx.firm.id))
        .order_by(DomicilioClient::legal_name.asc())
        .order_by(DomicilioClient::id.asc())
        .get()
        .await?;
    let client_rows = client_rows(&clients).await?;

    let communications = rows(&user, ctx.firm.id, None, can_manage).await?;
    let alerts: Vec<&CommunicationRow> = communications.iter().filter(|c| c.alert_kind.is_some()).collect();

    let contacts = client_contacts(ctx.firm.id, can_manage).await?;

    Ok(inertia::render(
        "Erp/Law/Domicilio/Index",
        props! {
            firm => ctx.firm,
            clients => client_rows,
            alerts => alerts,
            communications => communications,
            contacts => contacts,
            can_manage => can_manage,
            sync_enabled => config.sync_enabled,
        },
    )
    .without_ssr())
}

async fn client_contacts(firm_id: i64, can_manage: bool) -> laravel::Result<Vec<Option_>> {
    if !can_manage {
        return Ok(Vec::new());
    }
    db::table("contacts")
        .select(["id", "name"])
        .filter(Contact::firm_id.eq(firm_id) & Contact::contact_type.eq("client"))
        .order_by(Contact::name.asc())
        .get::<Option_>()
        .await
}

pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DomicilioPolicy::manage, ctx.firm.id).await?;
    let input = request.validate::<NewClientInput>().await?;

    let cnpj = validate_new_client(ctx.firm.id, &input).await?;

    let client = create!(DomicilioClient {
        firm_id: ctx.firm.id,
        contact_id: input.contact_id,
        cnpj: cnpj,
        legal_name: input.legal_name.trim().to_string(),
        legal_nature: input.legal_nature,
        created_by_id: Some(user.id),
    })
    .await?;
    log_admin(
        &client,
        user.id,
        "client_created",
        json!({ "legal_nature": client.legal_nature }),
    )
    .await?;

    Ok(Redirect::to(client_path(client.id)).with("status", "Empresa cadastrada. Preencha a autorização (checklist)."))
}

/// Checks the contact belongs to the firm and the CNPJ is valid and new; returns the normalized CNPJ.
async fn validate_new_client(firm_id: i64, input: &NewClientInput) -> laravel::Result<String> {
    let in_firm = Contact::query()
        .filter(Contact::id.eq(input.contact_id) & Contact::firm_id.eq(firm_id))
        .exists()
        .await?;
    if !in_firm {
        return Err(field_error("contact_id", "Selecione um cliente do escritório."));
    }
    let Some(cnpj) = parse_cnpj(&input.cnpj) else {
        return Err(field_error("cnpj", "CNPJ inválido: confira os dígitos verificadores."));
    };
    let taken = DomicilioClient::query()
        .filter(DomicilioClient::firm_id.eq(firm_id) & DomicilioClient::cnpj.eq(cnpj.clone()))
        .exists()
        .await?;
    if taken {
        return Err(field_error("cnpj", "Esta empresa já está cadastrada no Domicílio."));
    }
    Ok(cnpj)
}

#[derive(Serialize)]
struct ChecklistItem {
    on: Option<civil::Date>,
    reference: Option<String>,
    signed_by: Option<String>,
    recorded_by: Option<String>,
}

#[derive(Serialize)]
struct RepresentativeRow {
    id: i64,
    user_id: i64,
    name: String,
    cpf: String,
    /// No key opens the CPF: nothing goes to the API for this person.
    cpf_unreadable: bool,
    active: bool,
}

#[derive(Serialize)]
struct CredentialStatus {
    present: bool,
    /// Stored, and no key opens them: they must be typed again.
    unreadable: bool,
    tenant_known: bool,
    tested_at: Option<Timestamp>,
    test_ok: Option<bool>,
    updated_at: Option<Timestamp>,
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DomicilioPolicy::view_any, ctx.firm.id).await?;
    let client = DomicilioClient::find_for_firm(ctx.firm.id, id).await?;
    let can_manage = DomicilioPolicy::manage(&user, ctx.firm.id).await;

    let representatives = DomicilioRepresentative::query()
        .filter(DomicilioRepresentative::domicilio_client_id.eq(client.id))
        .order_by(DomicilioRepresentative::id.asc())
        .get()
        .await?;
    let names = names_of(&recorder_and_representative_ids(&client, &representatives)).await?;
    let representative_rows = representative_rows(ctx.firm.id, &representatives, &names).await?;
    let credential_status = credential_status(client.id).await?;
    let checklist = checklist_json(&client, &names);
    let members = if can_manage {
        active_members(ctx.firm.id).await?
    } else {
        Vec::new()
    };
    let communications = rows(&user, ctx.firm.id, Some(client.id), can_manage).await?;

    Ok(inertia::render(
        "Erp/Law/Domicilio/Show",
        props! {
            firm => ctx.firm,
            client => client_json(&client),
            checklist => checklist,
            representatives => representative_rows,
            credential => credential_status,
            members => members,
            communications => communications,
            can_manage => can_manage,
        },
    )
    .without_ssr())
}

fn recorder_and_representative_ids(client: &DomicilioClient, representatives: &[DomicilioRepresentative]) -> Vec<i64> {
    let mut user_ids: Vec<i64> = representatives.iter().map(|r| r.user_id).collect();
    user_ids.extend(
        [
            client.representation_recorded_by_id,
            client.authorization_recorded_by_id,
            client.dpa_recorded_by_id,
        ]
        .into_iter()
        .flatten(),
    );
    user_ids
}

async fn representative_rows(
    firm_id: i64,
    representatives: &[DomicilioRepresentative],
    names: &HashMap<i64, String>,
) -> laravel::Result<Vec<RepresentativeRow>> {
    let mut rows = Vec::new();
    for representative in representatives {
        rows.push(RepresentativeRow {
            id: representative.id,
            user_id: representative.user_id,
            name: names.get(&representative.user_id).cloned().unwrap_or_default(),
            cpf: mask_cpf(&representative.cpf_hint),
            cpf_unreadable: representative.cpf_for_api().is_err(),
            active: FirmUser::active_in_firm(representative.user_id, firm_id)
                .await?
                .is_some(),
        });
    }
    Ok(rows)
}

async fn credential_status(client_id: i64) -> laravel::Result<CredentialStatus> {
    let credential = DomicilioCredential::for_client(client_id).await?;
    Ok(CredentialStatus {
        present: credential.is_some(),
        unreadable: credential.as_ref().is_some_and(|c| c.secret_for_api().is_err()),
        tenant_known: credential.as_ref().is_some_and(|c| c.tenant_id.is_some()),
        tested_at: credential.as_ref().and_then(|c| c.tested_at),
        test_ok: credential.as_ref().and_then(|c| c.test_ok),
        updated_at: credential.as_ref().map(|c| c.updated_at),
    })
}

fn checklist_json(client: &DomicilioClient, names: &HashMap<i64, String>) -> serde_json::Value {
    let recorded = |id: Option<i64>| id.and_then(|id| names.get(&id).cloned());
    json!({
        "representation": ChecklistItem {
            on: client.representation_confirmed_on,
            reference: client.representation_reference.clone(),
            signed_by: None,
            recorded_by: recorded(client.representation_recorded_by_id),
        },
        "authorization": ChecklistItem {
            on: client.authorization_signed_on,
            reference: client.authorization_reference.clone(),
            signed_by: client.authorization_signed_by.clone(),
            recorded_by: recorded(client.authorization_recorded_by_id),
        },
        "dpa": ChecklistItem {
            on: client.dpa_signed_on,
            reference: client.dpa_reference.clone(),
            signed_by: None,
            recorded_by: recorded(client.dpa_recorded_by_id),
        },
        "complete": client.checklist_complete(),
    })
}

fn client_json(client: &DomicilioClient) -> serde_json::Value {
    json!({
        "id": client.id,
        "legal_name": client.legal_name,
        "cnpj": client.formatted_cnpj(),
        "legal_nature": client.legal_nature,
        "monitoring_enabled": client.monitoring_enabled,
        "monitoring_changed_at": client.monitoring_changed_at,
        "last_listed_at": client.last_listed_at,
        "last_list_error": client.last_list_error,
        "listed_through": client.listed_through,
        "contract_ended_on": client.contract_ended_on,
    })
}

fn changed_fields(client: &DomicilioClient, input: &ClientInput) -> Vec<&'static str> {
    let mut fields = Vec::new();
    if client.legal_name != input.legal_name.trim() {
        fields.push("legal_name");
    }
    if client.legal_nature != input.legal_nature {
        fields.push("legal_nature");
    }
    if client.contract_ended_on != input.contract_ended_on {
        fields.push("contract_ended_on");
    }
    fields
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    request: Request,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(DomicilioPolicy::manage, ctx.firm.id).await?;
    let mut client = DomicilioClient::find_for_firm(ctx.firm.id, id).await?;
    let input = request.validate::<ClientInput>().await?;

    let fields = changed_fields(&client, &input);
    let ending = client.contract_ended_on.is_none() && input.contract_ended_on.is_some();
    let monitoring = client.monitoring_enabled && input.contract_ended_on.is_none();
    update!(client {
        legal_name: input.legal_name.trim().to_string(),
        legal_nature: input.legal_nature,
        contract_ended_on: input.contract_ended_on,
        monitoring_enabled: monitoring,
    })
    .await?;
    log_admin(&client, user.id, "client_updated", json!({ "fields": fields })).await?;

    if ending {
        // #81 J6: "eliminação imediata (0 dias) na revogação ou término do contrato".
        let deleted = super::credentials::hard_delete(&client).await?;
        log_admin(
            &client,
            user.id,
            "contract_ended",
            json!({ "credentials_deleted": deleted }),
        )
        .await?;
    }

    Ok(Redirect::back().with("status", "Empresa atualizada."))
}

async fn client_rows(clients: &[DomicilioClient]) -> laravel::Result<Vec<ClientRow>> {
    let mut rows = Vec::with_capacity(clients.len());
    for client in clients {
        let representatives = DomicilioRepresentative::query()
            .filter(DomicilioRepresentative::domicilio_client_id.eq(client.id))
            .count()
            .await?;
        rows.push(ClientRow {
            id: client.id,
            legal_name: client.legal_name.clone(),
            cnpj: client.formatted_cnpj(),
            legal_nature: client.legal_nature.clone(),
            checklist_complete: client.checklist_complete(),
            monitoring_enabled: client.monitoring_enabled,
            has_credentials: DomicilioCredential::for_client(client.id)
                .await?
                .is_some_and(|credential| credential.secret_for_api().is_ok()),
            representatives: usize::try_from(representatives).unwrap_or(0),
            last_listed_at: client.last_listed_at,
            last_list_error: client.last_list_error.clone(),
            contract_ended_on: client.contract_ended_on,
        });
    }
    Ok(rows)
}

async fn names_of(ids: &[i64]) -> laravel::Result<HashMap<i64, String>> {
    Ok(User::query()
        .filter(User::id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .map(|u| (u.id, u.name))
        .collect())
}

async fn active_members(firm_id: i64) -> laravel::Result<Vec<Option_>> {
    let ids: Vec<i64> = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_id) & FirmUser::active.eq(true))
        .get()
        .await?
        .into_iter()
        .map(|m| m.user_id)
        .collect();
    let mut members: Vec<Option_> = names_of(&ids)
        .await?
        .into_iter()
        .map(|(id, name)| Option_ { id, name })
        .collect();
    members.sort_by_cached_key(|m| (m.name.to_lowercase(), m.id));
    Ok(members)
}
