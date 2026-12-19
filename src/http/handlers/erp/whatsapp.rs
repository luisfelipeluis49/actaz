use std::collections::HashMap;
use std::sync::Arc;

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{Rule, Rules, ValidatesRequest};
use serde_json::json;

use crate::config::services::Whatsapp as WhatsappConfig;
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::{Contact, User, WhatsappConnection, WhatsappMessage, WhatsappPolicy, WhatsappThread};
use crate::services::whatsapp::{
    FakeWhatsappClient, MetaWhatsappClient, WhatsappClient, WhatsappClientOverride, WhatsappTransport, retention,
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

pub fn routes(route: &mut Router) {
    route.get("/erp/crm/whatsapp", index);
    route.get("/erp/crm/whatsapp/{thread_id}", show);
    route.post("/erp/crm/whatsapp/{thread_id}/reply", reply);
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
        "opted_out": t.is_opted_out(),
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
                "event_timestamp": m.event_timestamp.as_second(),
                "delivery_status": m.delivery_status,
            })
        })
        .collect())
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

    let client: Arc<dyn WhatsappClient> = if let Some(custom) = &override_whatsapp.0 {
        Arc::clone(custom)
    } else if whatsapp_config.is_meta_provider() {
        let conn = WhatsappConnection::query()
            .filter(WhatsappConnection::firm_id.eq(ctx.firm.id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort_with(422, "Conexão WhatsApp não configurada para o escritório."))?;
        if conn.status != "connected" || conn.access_token_encrypted.as_str().is_empty() {
            return Err(laravel::abort_with(422, "A conexão do WhatsApp está desconectada."));
        }
        Arc::new(MetaWhatsappClient::new(
            &whatsapp_config.graph_base_url,
            conn.phone_number_id,
            conn.access_token_encrypted.as_str(),
            conn.verify_token_encrypted.as_str(),
            whatsapp_transport.into(),
        ))
    } else {
        Arc::new(FakeWhatsappClient::default())
    };

    retention::send_manual_reply(ctx.firm.id, thread_id, user.id, &form.body, &client).await?;

    Ok(Redirect::to(format!("/erp/crm/whatsapp/{thread_id}")))
}
