use std::collections::HashMap;
use std::sync::Arc;

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{Rule, Rules, ValidatesRequest};
use serde_json::json;

use crate::config::services::Whatsapp as WhatsappConfig;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{
    Contact, User, VaultDocument, WhatsappConnection, WhatsappMessage, WhatsappPolicy, WhatsappThread,
};
use crate::services::vault;
use crate::services::whatsapp::{
    FakeWhatsappClient, MetaWhatsappClient, WhatsappClient, WhatsappClientOverride, WhatsappTransport, opt_in,
    retention, templates,
};

#[laravel::input]
#[serde(deny_unknown_fields)]
pub struct ManualReplyInput {
    body: String,
}

impl ValidatesRequest for ManualReplyInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field(
            "body",
            [
                Rule::required().message("Digite a mensagem antes de enviar."),
                Rule::max_length(4096).message("A mensagem deve ter no máximo 4096 caracteres."),
            ],
        ))
    }
}

#[laravel::input]
#[serde(deny_unknown_fields)]
pub struct RecordOptInInput {
    #[serde(default)]
    evidence: Option<String>,
    #[serde(default)]
    regrant: bool,
}

impl ValidatesRequest for RecordOptInInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field(
            "evidence",
            [Rule::max_length(500).message("A evidência do consentimento deve ter no máximo 500 caracteres.")],
        ))
    }
}

fn default_template_language() -> String {
    templates::TEMPLATE_LANGUAGE_PT_BR.to_string()
}

#[laravel::input]
#[serde(deny_unknown_fields)]
pub struct SendTemplateInput {
    template_name: String,
    #[serde(default = "default_template_language")]
    language_code: String,
    #[serde(default)]
    params: Vec<String>,
}

impl ValidatesRequest for SendTemplateInput {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        Ok(request.user::<User>().await?.is_some())
    }

    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules
            .field(
                "template_name",
                [
                    Rule::required().message("Selecione um modelo aprovado para envio."),
                    Rule::max_length(128).message("Nome de modelo inválido."),
                ],
            )
            .field(
                "language_code",
                [Rule::max_length(16).message("Código de idioma inválido.")],
            ))
    }
}

pub fn routes(route: &mut Router) {
    route.get("/erp/crm/whatsapp", index);
    route.get("/erp/crm/whatsapp/{thread_id}", show);
    route.post("/erp/crm/whatsapp/{thread_id}/reply", reply);
    route.post("/erp/crm/whatsapp/{thread_id}/opt-in", record_opt_in);
    route.post("/erp/crm/whatsapp/{thread_id}/template", send_template);
    route.get("/erp/crm/whatsapp/{thread_id}/media/{message_id}", download_media);
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    render_inbox(&user, None).await
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(thread_id): Params<i64>) -> laravel::Result<Page> {
    render_inbox(&user, Some(thread_id)).await
}

async fn render_inbox(user: &User, selected_thread_id: Option<i64>) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(user).await?;
    user.authorize(WhatsappPolicy::manage, ctx.firm.id).await?;

    let threads = recent_threads(ctx.firm.id).await?;
    let contact_names = thread_contact_names(ctx.firm.id, &threads).await?;
    let now = laravel::now().timestamp();
    let thread_views = thread_list_json(&threads, &contact_names, now);

    let active_thread = match selected_thread_id {
        Some(tid) => Some(
            threads
                .into_iter()
                .find(|t| t.id == tid)
                .ok_or_else(|| laravel::abort(404))?,
        ),
        None => threads.into_iter().next(),
    };
    let (active_thread_view, messages_view) = match active_thread {
        Some(t) => (
            Some(thread_json(&t, &contact_names, now)),
            thread_messages_json(ctx.firm.id, t.id).await?,
        ),
        None => (None, Vec::new()),
    };

    Ok(inertia::render(
        "Erp/Crm/Whatsapp",
        props! {
            firm => ctx.firm,
            threads => thread_views,
            active_thread => active_thread_view,
            messages => messages_view,
            templates => templates::catalog_json(),
        },
    )
    .without_ssr()
    .encrypt_history(true)
    .with_header("cache-control", "private, no-store"))
}

async fn recent_threads(firm_id: i64) -> laravel::Result<Vec<WhatsappThread>> {
    WhatsappThread::query()
        .filter(WhatsappThread::firm_id.eq(firm_id))
        .order_by(WhatsappThread::last_message_at.desc())
        .order_by(WhatsappThread::id.desc())
        .limit(100)
        .get()
        .await
}

fn thread_list_json(
    threads: &[WhatsappThread],
    contact_names: &HashMap<i64, String>,
    now: Timestamp,
) -> Vec<serde_json::Value> {
    threads
        .iter()
        .map(|t| {
            let mut view = thread_json(t, contact_names, now);
            view["last_message_at"] = json!(t.last_message_at.as_ref().map(|ts| ts.as_second()));
            view
        })
        .collect()
}

async fn thread_contact_names(firm_id: i64, threads: &[WhatsappThread]) -> laravel::Result<HashMap<i64, String>> {
    let contact_ids: Vec<i64> = threads.iter().filter_map(|t| t.contact_id).collect();
    if contact_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let contacts = Contact::query()
        .filter(Contact::firm_id.eq(firm_id) & Contact::id.is_in(contact_ids))
        .get()
        .await?;
    Ok(contacts.into_iter().map(|c| (c.id, c.name)).collect())
}

/// The inbox row of a thread: the contact's name, else the name WhatsApp sent, else the phone number.
fn thread_json(t: &WhatsappThread, contact_names: &HashMap<i64, String>, now: Timestamp) -> serde_json::Value {
    let display_name = t
        .contact_id
        .and_then(|cid| contact_names.get(&cid).cloned())
        .or_else(|| t.contact_name_encrypted.as_ref().map(|n| n.as_str().to_string()))
        .unwrap_or_else(|| t.phone_encrypted.as_str().to_string());
    json!({
        "id": t.id,
        "contact_id": t.contact_id,
        "display_name": display_name,
        "phone": t.phone_encrypted.as_str(),
        "window_open": t.is_window_open(now) && !t.is_opted_out(),
        "window_expires_at": t.window_expires_at.as_ref().map(|ts| ts.as_second()),
        "opted_in": t.is_opted_in(),
        "opted_in_at": t.opted_in_at.as_ref().map(|ts| ts.as_second()),
        "opted_out": t.is_opted_out(),
        "opted_out_at": t.opted_out_at.as_ref().map(|ts| ts.as_second()),
        "needs_human_attention": t.needs_human_attention,
    })
}

async fn thread_messages_json(firm_id: i64, thread_id: i64) -> laravel::Result<Vec<serde_json::Value>> {
    let msgs = WhatsappMessage::query()
        .filter(WhatsappMessage::firm_id.eq(firm_id) & WhatsappMessage::thread_id.eq(thread_id))
        .order_by(WhatsappMessage::event_timestamp.asc())
        .order_by(WhatsappMessage::id.asc())
        .limit(200)
        .get()
        .await?;

    let user_ids: Vec<i64> = msgs.iter().filter_map(|m| m.sender_user_id).collect();
    let mut user_names = HashMap::<i64, String>::new();
    if !user_ids.is_empty() {
        let users = User::query().filter(User::id.is_in(user_ids)).get().await?;
        user_names.extend(users.into_iter().map(|u| (u.id, u.name)));
    }
    Ok(msgs
        .into_iter()
        .map(|m| {
            json!({
                "id": m.id,
                "direction": m.direction,
                "message_type": m.message_type,
                "sender_kind": m.sender_kind,
                "sender_user_name": m.sender_user_id.and_then(|uid| user_names.get(&uid).cloned()),
                "body": m.body_encrypted.as_str(),
                "template_name": m.template_name,
                "vault_document_id": m.vault_document_id,
                "media_mime_type": m.media_mime_type,
                "media_status": m.media_status,
                "media_download_url": m
                    .vault_document_id
                    .map(|_| format!("/erp/crm/whatsapp/{thread_id}/media/{}", m.id)),
                "event_timestamp": m.event_timestamp.as_second(),
                "delivery_status": m.delivery_status,
            })
        })
        .collect())
}

async fn resolve_whatsapp_client(
    firm_id: i64,
    whatsapp_config: &WhatsappConfig,
    whatsapp_transport: Inject<dyn WhatsappTransport>,
    override_whatsapp: &WhatsappClientOverride,
) -> laravel::Result<Arc<dyn WhatsappClient>> {
    if let Some(custom) = &override_whatsapp.0 {
        return Ok(Arc::clone(custom));
    }
    if !whatsapp_config.is_meta_provider() {
        return Ok(Arc::new(FakeWhatsappClient::default()));
    }
    let conn = WhatsappConnection::query()
        .filter(WhatsappConnection::firm_id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(422, "Conexão WhatsApp não configurada para o escritório."))?;
    if conn.status != "connected" || conn.access_token_encrypted.as_str().is_empty() {
        return Err(laravel::abort_with(422, "A conexão do WhatsApp está desconectada."));
    }
    Ok(Arc::new(MetaWhatsappClient::new(
        &whatsapp_config.graph_base_url,
        conn.phone_number_id,
        conn.access_token_encrypted.as_str(),
        conn.verify_token_encrypted.as_str(),
        whatsapp_transport.into(),
    )))
}

pub async fn reply(
    Authenticated(user): Authenticated<User>,
    Params(thread_id): Params<i64>,
    whatsapp_config: Section<WhatsappConfig>,
    whatsapp_transport: Inject<dyn WhatsappTransport>,
    override_whatsapp: Inject<WhatsappClientOverride>,
    Valid(form): Valid<ManualReplyInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(WhatsappPolicy::manage, ctx.firm.id).await?;
    let client = resolve_whatsapp_client(ctx.firm.id, &whatsapp_config, whatsapp_transport, &override_whatsapp).await?;
    retention::send_manual_reply(ctx.firm.id, thread_id, user.id, &form.body, &client).await?;
    Ok(Redirect::to(format!("/erp/crm/whatsapp/{thread_id}")))
}

pub async fn record_opt_in(
    Authenticated(user): Authenticated<User>,
    Params(thread_id): Params<i64>,
    Valid(form): Valid<RecordOptInInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(WhatsappPolicy::manage, ctx.firm.id).await?;
    opt_in::record_thread_opt_in(ctx.firm.id, thread_id, user.id, form.evidence.as_deref(), form.regrant).await?;
    Ok(Redirect::to(format!("/erp/crm/whatsapp/{thread_id}")))
}

pub async fn send_template(
    Authenticated(user): Authenticated<User>,
    Params(thread_id): Params<i64>,
    whatsapp_config: Section<WhatsappConfig>,
    whatsapp_transport: Inject<dyn WhatsappTransport>,
    override_whatsapp: Inject<WhatsappClientOverride>,
    Valid(form): Valid<SendTemplateInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(WhatsappPolicy::manage, ctx.firm.id).await?;
    let client = resolve_whatsapp_client(ctx.firm.id, &whatsapp_config, whatsapp_transport, &override_whatsapp).await?;
    retention::send_template_message(
        ctx.firm.id,
        thread_id,
        Some(user.id),
        &form.template_name,
        &form.language_code,
        &form.params,
        &client,
    )
    .await?;
    Ok(Redirect::to(format!("/erp/crm/whatsapp/{thread_id}")))
}

pub async fn download_media(
    Authenticated(user): Authenticated<User>,
    Params((thread_id, message_id)): Params<(i64, i64)>,
) -> laravel::Result<Response> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(WhatsappPolicy::manage, ctx.firm.id).await?;
    let document = load_media_document(ctx.firm.id, thread_id, message_id).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    let bytes = vault::contents(&document).await?;
    vault::record_download(user.id, &document).await?;
    Ok(
        Download::new(media_download_name(document.id, &document.mime_type), bytes)
            .content_type(document.mime_type)
            .with_headers([
                ("x-content-type-options", "nosniff"),
                ("cache-control", "private, no-store"),
            ])
            .into_response(),
    )
}

async fn load_media_document(firm_id: i64, thread_id: i64, message_id: i64) -> laravel::Result<VaultDocument> {
    let message = WhatsappMessage::query()
        .filter(
            WhatsappMessage::firm_id.eq(firm_id)
                & WhatsappMessage::thread_id.eq(thread_id)
                & WhatsappMessage::id.eq(message_id),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let doc_id = message.vault_document_id.ok_or_else(|| laravel::abort(404))?;
    VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(firm_id)
                & VaultDocument::id.eq(doc_id)
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null(),
        )
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

fn media_download_name(id: i64, mime: &str) -> String {
    let ext = match mime {
        "application/pdf" => "pdf",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/heic" => "heic",
        "image/heif" => "heif",
        "audio/wav" => "wav",
        "audio/ogg" => "ogg",
        "audio/mp3" | "audio/mpeg" => "mp3",
        "audio/m4a" => "m4a",
        "audio/webm" | "video/webm" => "webm",
        "video/mp4" => "mp4",
        _ => "bin",
    };
    format!("whatsapp-midia-{id}.{ext}")
}
