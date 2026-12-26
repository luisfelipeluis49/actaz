//! Court portal credentials vault (Jurídico > Cofre, #28). Behaviour: `docs/domain/sealed-cases.md`.
//!
//! Pages only ever receive a credential's label (portal, court, case). Login, password and notes stay encrypted
//! and are read through `court_credential_reveals::store` alone.

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::json;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::court_credential::{CourtCredential, CourtCredentialPolicy};
use crate::models::{FirmUser, LegalCase, User, record_activity};
use crate::support::deadlines::CourtRef;
use crate::support::lenient_encrypted::{LenientEncrypted, NotThePlaceholder};

const SUBJECT_TYPE: &str = "CourtCredential";
const INDEX_PATH: &str = "/erp/juridico/cofre";

/// Field names are prefixed with `portal_` so they can be kept out of flashed old input (`src/app.rs`).
#[laravel::input]
#[validate(authenticated)]
pub struct CredentialInput {
    #[validate(
        required.message("Informe o nome do portal."),
        max_length(255).message("Use no máximo :max caracteres.")
    )]
    pub portal_name: String,
    #[validate(max_length(40).message("Use no máximo :max caracteres."))]
    pub court_ref: Option<String>,
    pub legal_case_id: Option<i64>,
    /// The member whose personal login this is (#105): deleted when that member leaves. Empty = a firm login.
    pub holder_user_id: Option<i64>,
    /// Required on create; on update a blank login keeps the stored one (the page never receives it).
    #[validate(max_length(255).message("Use no máximo :max caracteres."), NotThePlaceholder)]
    pub portal_login: Option<String>,
    /// Required on create; on update a blank password keeps the stored one.
    #[validate(max_length(255).message("Use no máximo :max caracteres."), NotThePlaceholder)]
    pub portal_password: Option<String>,
    /// On update a blank value keeps the stored notes; `portal_clear_notes` removes them.
    #[validate(max_length(5000).message("Use no máximo :max caracteres."), NotThePlaceholder)]
    pub portal_notes: Option<String>,
    #[serde(default)]
    pub portal_clear_notes: bool,
}

#[derive(Serialize)]
struct CredentialRow {
    id: i64,
    portal_name: String,
    court_ref: Option<String>,
    legal_case_id: Option<i64>,
    case_title: Option<String>,
    holder_user_id: Option<i64>,
    holder_name: Option<String>,
    created_by_name: Option<String>,
    /// The login or the password cannot be opened, so the credential is as good as missing (#519).
    is_unreadable: bool,
    updated_at: Timestamp,
}

#[derive(Serialize)]
struct CaseOption {
    id: i64,
    title: String,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CourtCredentialPolicy::view_any, ctx.firm.id).await?;

    let credentials = CourtCredential::query()
        .filter(CourtCredential::visible_to(user.id, ctx.firm.id))
        .order_by(CourtCredential::portal_name.asc())
        .order_by(CourtCredential::id.asc())
        .get()
        .await?;

    let cases = visible_cases(&user, ctx.firm.id).await?;
    let rows = credential_rows(credentials, &cases).await?;
    let can_manage = CourtCredentialPolicy::create(&user, ctx.firm.id).await;
    let members = active_members(ctx.firm.id).await?;

    Ok(inertia::render(
        "Erp/Law/Credentials/Index",
        props! {
            firm => ctx.firm,
            credentials => rows,
            cases => cases,
            members => members,
            can_manage => can_manage,
        },
    )
    .without_ssr())
}

async fn credential_rows(
    credentials: Vec<CourtCredential>,
    cases: &[CaseOption],
) -> laravel::Result<Vec<CredentialRow>> {
    let titles: HashMap<i64, String> = cases.iter().map(|c| (c.id, c.title.clone())).collect();
    let mut creator_ids: Vec<i64> = credentials.iter().filter_map(|c| c.created_by_id).collect();
    creator_ids.extend(credentials.iter().filter_map(|c| c.holder_user_id));
    let creators: HashMap<i64, String> = User::query()
        .filter(User::id.is_in(&creator_ids))
        .get()
        .await?
        .into_iter()
        .map(|u| (u.id, u.name))
        .collect();
    Ok(credentials
        .into_iter()
        .map(|c| CredentialRow {
            case_title: c.legal_case_id.and_then(|id| titles.get(&id).cloned()),
            created_by_name: c.created_by_id.and_then(|id| creators.get(&id).cloned()),
            holder_name: c.holder_user_id.and_then(|id| creators.get(&id).cloned()),
            holder_user_id: c.holder_user_id,
            is_unreadable: c.login.is_unreadable() || c.password.is_unreadable(),
            id: c.id,
            portal_name: c.portal_name,
            court_ref: c.court_ref,
            legal_case_id: c.legal_case_id,
            updated_at: c.updated_at,
        })
        .collect())
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CredentialInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(CourtCredentialPolicy::create, ctx.firm.id).await?;
    let court_ref = checked_link(&user, ctx.firm.id, &input).await?;
    checked_holder(ctx.firm.id, input.holder_user_id).await?;
    let Some(login) = input.portal_login.filter(|l| !l.is_empty()) else {
        return Err(field_error("portal_login", "Informe o login do portal."));
    };
    let Some(password) = input.portal_password.filter(|p| !p.is_empty()) else {
        return Err(field_error("portal_password", "Informe a senha do portal."));
    };

    let credential = create!(CourtCredential {
        firm_id: ctx.firm.id,
        legal_case_id: input.legal_case_id,
        court_ref: court_ref,
        portal_name: input.portal_name,
        login: login,
        password: password,
        notes: input.portal_notes,
        created_by_id: Some(user.id),
        holder_user_id: input.holder_user_id,
    })
    .await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "court_credential.created",
        Some(SUBJECT_TYPE),
        Some(credential.id),
        json!({ "legal_case_id": credential.legal_case_id }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Credencial salva no cofre."))
}

/// The new values of a credential and the names of the fields that change. A blank login or password keeps
/// the stored secret; notes can be cleared explicitly.
struct CredentialEdit {
    portal_name: String,
    court_ref: Option<String>,
    legal_case_id: Option<i64>,
    holder_user_id: Option<i64>,
    login: LenientEncrypted<String>,
    password: LenientEncrypted<String>,
    notes: LenientEncrypted<String>,
    fields: Vec<&'static str>,
}

/// A stored value and whether the edit gives another one. A blank field keeps its bytes, readable or not.
async fn next_value(
    stored: &LenientEncrypted<String>,
    typed: Option<String>,
    credential_id: i64,
) -> laravel::Result<(LenientEncrypted<String>, bool)> {
    let Some(typed) = typed.filter(|text| !text.is_empty()) else {
        return Ok((stored.clone(), false));
    };
    let changed = stored.read("court_credentials", credential_id) != Ok(Some(&typed));
    Ok((stored.after_form(Some(typed)).await?, changed))
}

fn changed_places(credential: &CourtCredential, input: &CredentialInput, court_ref: Option<&str>) -> Vec<&'static str> {
    [
        ("portal_name", credential.portal_name != input.portal_name),
        ("court_ref", credential.court_ref.as_deref() != court_ref),
        ("legal_case_id", credential.legal_case_id != input.legal_case_id),
        ("holder_user_id", credential.holder_user_id != input.holder_user_id),
    ]
    .into_iter()
    .filter_map(|(field, changed)| changed.then_some(field))
    .collect()
}

impl CredentialEdit {
    async fn plan(
        credential: &CourtCredential,
        input: CredentialInput,
        court_ref: Option<String>,
    ) -> laravel::Result<Self> {
        let mut fields = changed_places(credential, &input, court_ref.as_deref());
        let (notes, notes_changed) = if input.portal_clear_notes {
            (LenientEncrypted::default(), credential.notes.is_some())
        } else {
            next_value(&credential.notes, input.portal_notes, credential.id).await?
        };
        if notes_changed {
            fields.push("notes");
        }
        let (login, login_changed) = next_value(&credential.login, input.portal_login, credential.id).await?;
        if login_changed {
            fields.push("login");
        }
        if input.portal_password.as_deref().is_some_and(|p| !p.is_empty()) {
            fields.push("password");
        }
        let (password, _) = next_value(&credential.password, input.portal_password, credential.id).await?;
        Ok(Self {
            portal_name: input.portal_name,
            court_ref,
            legal_case_id: input.legal_case_id,
            holder_user_id: input.holder_user_id,
            login,
            password,
            notes,
            fields,
        })
    }
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(credential_id): Params<i64>,
    Valid(input): Valid<CredentialInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut credential = CourtCredential::find_visible(user.id, ctx.firm.id, credential_id).await?;
    user.authorize(CourtCredentialPolicy::update, &credential).await?;
    let court_ref = checked_link(&user, ctx.firm.id, &input).await?;
    checked_holder(ctx.firm.id, input.holder_user_id).await?;

    let edit = CredentialEdit::plan(&credential, input, court_ref).await?;
    let fields = edit.fields;
    update!(credential {
        portal_name: edit.portal_name,
        court_ref: edit.court_ref,
        legal_case_id: edit.legal_case_id,
        holder_user_id: edit.holder_user_id,
        login: edit.login,
        password: edit.password,
        notes: edit.notes,
    })
    .await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "court_credential.updated",
        Some(SUBJECT_TYPE),
        Some(credential.id),
        json!({ "fields": fields }),
    )
    .await?;

    Ok(Redirect::back().with("status", "Credencial atualizada."))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(credential_id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let credential = CourtCredential::find_visible(user.id, ctx.firm.id, credential_id).await?;
    user.authorize(CourtCredentialPolicy::delete, &credential).await?;

    let id = credential.id;
    credential.delete().await?;

    record_activity(
        Some(ctx.firm.id),
        Some(user.id),
        "court_credential.deleted",
        Some(SUBJECT_TYPE),
        Some(id),
        json!({}),
    )
    .await?;

    Ok(Redirect::to(INDEX_PATH).with("status", "Credencial excluída."))
}

/// Validates the optional case link (same message for other firms' and hidden sealed cases) and the court ref.
async fn checked_link(user: &User, firm_id: i64, input: &CredentialInput) -> laravel::Result<Option<String>> {
    if !LegalCase::can_view_id(user.id, firm_id, input.legal_case_id).await? {
        return Err(field_error("legal_case_id", "Selecione um processo do escritório."));
    }

    match input.court_ref.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(code) => match CourtRef::parse(code).and_then(|r| r.code()) {
            Some(normalized) => Ok(Some(normalized)),
            None => Err(field_error(
                "court_ref",
                "Informe o tribunal no formato J.TR do número CNJ (ex.: 8.26 para o TJSP).",
            )),
        },
    }
}

/// The holder must be an active member of the firm (same message for other firms' users).
async fn checked_holder(firm_id: i64, holder_user_id: Option<i64>) -> laravel::Result<()> {
    let Some(holder) = holder_user_id else {
        return Ok(());
    };
    if FirmUser::active_in_firm(holder, firm_id).await?.is_none() {
        return Err(field_error(
            "holder_user_id",
            "Selecione um membro ativo do escritório.",
        ));
    }
    Ok(())
}

/// Active members, for the holder select.
async fn active_members(firm_id: i64) -> laravel::Result<Vec<CaseOption>> {
    let ids: Vec<i64> = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_id) & FirmUser::active.eq(true))
        .get()
        .await?
        .into_iter()
        .map(|m| m.user_id)
        .collect();
    let mut members: Vec<CaseOption> = User::query()
        .filter(User::id.is_in(&ids))
        .get()
        .await?
        .into_iter()
        .map(|u| CaseOption {
            id: u.id,
            title: u.name,
        })
        .collect();
    members.sort_by_cached_key(|m| (m.title.to_lowercase(), m.id));
    Ok(members)
}

async fn visible_cases(user: &User, firm_id: i64) -> laravel::Result<Vec<CaseOption>> {
    let mut cases: Vec<CaseOption> = LegalCase::query()
        .filter(LegalCase::visible_to(user.id, firm_id))
        .get()
        .await?
        .into_iter()
        .map(|c| CaseOption {
            id: c.id,
            title: c.text().title,
        })
        .collect();
    cases.sort_by_cached_key(|c| (c.title.to_lowercase(), c.id));
    Ok(cases)
}

fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field.to_string(), message.to_string());
    errors.into()
}
