//! "Assinaturas" (#67, ADR 0068): send approved Vault documents for electronic signature through the hosted provider.
//! Human members with `assinaturas.gerir` create, send, consult and cancel; the page is otherwise read-only and never
//! shows a document the viewer cannot see. Spec: `docs/adr/0068-electronic-signatures.md`.

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::container::Inject;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::config::services::Signatures as SignaturesConfig;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{SignatureRequest, SignatureRequestPolicy, User, VaultDocument};
use crate::services::signing::{self, NewSigner, SignerOverride};

const INDEX_PATH: &str = "/erp/juridico/assinaturas";
const MAX_ROWS: i64 = 200;

#[laravel::query]
#[derive(Serialize)]
pub struct SignatureFilters {
    /// Selects one request to show its signers and trail.
    pub request: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SignatureRequestInput {
    pub vault_document_id: String,
    /// One signer per line: `Nome | email@dominio.com.br`.
    pub signers: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SendInput {
    pub revision: String,
    /// The SHA-256 the member reviewed on the page. It must equal the pinned digest.
    pub confirmed_sha256: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RevisionInput {
    pub revision: String,
}

#[derive(Serialize)]
struct RequestRowDto {
    id: i64,
    status: String,
    revision: i64,
    provider: Option<String>,
    document_title: Option<String>,
    document_sha256: String,
    vault_version_number: i32,
    sent_at: Option<String>,
    signed_at: Option<String>,
    signed_sha256: Option<String>,
    created_at: String,
    signers: Vec<signing::SignerView>,
    can_send: bool,
    can_consult: bool,
    can_cancel: bool,
}

#[derive(Serialize)]
struct DocumentOption {
    id: i64,
    title: String,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    config: Section<SignaturesConfig>,
    override_signer: Inject<SignerOverride>,
    Query(filters): Query<SignatureFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(SignatureRequestPolicy::view_any, ctx.firm.id).await?;
    let can_manage = SignatureRequestPolicy::manage(&user, ctx.firm.id).await;
    let signing_enabled = signing::resolve_signer(&override_signer, &config)?.is_some();

    let rows = request_rows(&user, ctx.firm.id, can_manage).await?;

    let selected = filters
        .request
        .and_then(|id| rows.iter().find(|row| row.id == id).map(|row| row.id));
    let events = match selected {
        Some(id) => signing::events_for(ctx.firm.id, id).await?,
        None => Vec::new(),
    };
    let documents = document_options(&user, ctx.firm.id, can_manage).await?;

    Ok(inertia::render(
        "Erp/Law/Assinaturas/Index",
        props! {
            firm => ctx.firm,
            rows => rows,
            selected => selected,
            events => events,
            documents => documents,
            filters => filters,
            can_manage => can_manage,
            signing_enabled => signing_enabled,
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn request_rows(user: &User, firm_id: i64, can_manage: bool) -> laravel::Result<Vec<RequestRowDto>> {
    let views = signing::views_for(user, firm_id, can_manage, MAX_ROWS).await?;
    Ok(views
        .into_iter()
        .map(|view| {
            let open = !crate::models::signature::is_terminal(&view.request.status);
            row_dto(view, can_manage, open)
        })
        .collect())
}

async fn document_options(user: &User, firm_id: i64, can_manage: bool) -> laravel::Result<Vec<DocumentOption>> {
    if !can_manage {
        return Ok(Vec::new());
    }
    let documents = signing::eligible_documents(user, firm_id).await?;
    Ok(documents
        .into_iter()
        .map(|(id, title)| DocumentOption { id, title })
        .collect())
}

fn row_dto(view: signing::RequestView, can_manage: bool, open: bool) -> RequestRowDto {
    let request: SignatureRequest = view.request;
    let pending = request.status == crate::models::signature::STATUS_PENDING;
    let sent = request.status == crate::models::signature::STATUS_SENT;
    RequestRowDto {
        id: request.id,
        status: request.status.clone(),
        revision: request.revision,
        provider: request.provider.clone(),
        document_title: view.document_title,
        document_sha256: request.pre_sign_sha256.clone(),
        vault_version_number: request.vault_version_number,
        sent_at: request.sent_at.map(|t| t.to_string()),
        signed_at: request.signed_at.map(|t| t.to_string()),
        signed_sha256: request.signed_sha256.clone(),
        created_at: request.created_at.to_string(),
        signers: view.signers,
        can_send: can_manage && pending,
        can_consult: can_manage && sent,
        can_cancel: can_manage && open,
    }
}

/// A document the user cannot see, or one that is sigiloso, confidencial or in a sealed case, is a plain 404.
async fn visible_document_id(user: &User, firm_id: i64, raw_id: &str) -> laravel::Result<i64> {
    let document_id = raw_id
        .trim()
        .parse::<i64>()
        .map_err(|_| invalid("vault_document_id", "Selecione um documento."))?;
    let document = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !document.is_visible_to(user).await? {
        return Err(laravel::abort(404));
    }
    Ok(document_id)
}

fn parse_signers(text: &str) -> laravel::Result<Vec<(String, String)>> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| match line.split_once('|') {
            Some((name, email)) => Ok((name.trim().to_string(), email.trim().to_string())),
            None => Err(invalid(
                "signers",
                "Use o formato: Nome | email@dominio.com.br, uma linha por signatário.",
            )),
        })
        .collect()
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<SignatureRequestInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(SignatureRequestPolicy::manage, ctx.firm.id).await?;

    let document_id = visible_document_id(&user, ctx.firm.id, &input.vault_document_id).await?;
    let parsed = parse_signers(&input.signers)?;
    let signers: Vec<NewSigner<'_>> = parsed
        .iter()
        .map(|(name, email)| NewSigner {
            name,
            email,
            contact_id: None,
        })
        .collect();

    let id = signing::create(ctx.firm.id, user.id, document_id, &signers).await?;
    Ok(Redirect::to(format!("{INDEX_PATH}?request={id}")).with("status", "Solicitação de assinatura criada."))
}

pub async fn send(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    config: Section<SignaturesConfig>,
    override_signer: Inject<SignerOverride>,
    Valid(input): Valid<SendInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(SignatureRequestPolicy::manage, ctx.firm.id).await?;
    find_visible_request(&user, ctx.firm.id, id).await?;
    let signer = signing::resolve_signer(&override_signer, &config)?.ok_or_else(|| {
        laravel::abort_with(
            422,
            "Assinatura não configurada. Peça à administração para configurar o provedor.",
        )
    })?;
    let revision = parse_revision(&input.revision)?;
    signing::send(
        ctx.firm.id,
        user.id,
        id,
        revision,
        &input.confirmed_sha256,
        signer,
        &config.app_url,
    )
    .await?;
    Ok(Redirect::to(format!("{INDEX_PATH}?request={id}")).with("status", "Documento enviado para assinatura."))
}

pub async fn consult(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    config: Section<SignaturesConfig>,
    override_signer: Inject<SignerOverride>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(SignatureRequestPolicy::manage, ctx.firm.id).await?;
    find_visible_request(&user, ctx.firm.id, id).await?;
    let signer = signing::resolve_signer(&override_signer, &config)?
        .ok_or_else(|| laravel::abort_with(422, "Assinatura não configurada."))?;
    let status = signing::consult(ctx.firm.id, id, &signer).await?;
    let message = match status.as_str() {
        "signed" => "Documento assinado. A versão assinada foi guardada no Cofre.",
        "refused" => "Um signatário recusou a assinatura.",
        "failed" => "A solicitação foi encerrada com falha.",
        _ => "Ainda aguardando os signatários.",
    };
    Ok(Redirect::to(format!("{INDEX_PATH}?request={id}")).with("status", message))
}

pub async fn cancel(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<RevisionInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(SignatureRequestPolicy::manage, ctx.firm.id).await?;
    find_visible_request(&user, ctx.firm.id, id).await?;
    let revision = parse_revision(&input.revision)?;
    signing::cancel(ctx.firm.id, user.id, id, revision).await?;
    Ok(Redirect::to(format!("{INDEX_PATH}?request={id}")).with("status", "Solicitação cancelada."))
}

/// Loads a request the viewer may act on. A request whose document the viewer cannot see is a 404.
async fn find_visible_request(user: &User, firm_id: i64, id: i64) -> laravel::Result<SignatureRequest> {
    let request = SignatureRequest::query()
        .filter(SignatureRequest::firm_id.eq(firm_id) & SignatureRequest::id.eq(id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if let Some(document_id) = request.vault_document_id {
        let document = VaultDocument::query()
            .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if !document.is_visible_to(user).await? {
            return Err(laravel::abort(404));
        }
    }
    Ok(request)
}

fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

fn parse_revision(value: &str) -> laravel::Result<i64> {
    value
        .trim()
        .parse::<i64>()
        .map_err(|_| laravel::abort_with(409, "Recarregue a página e tente novamente."))
}
