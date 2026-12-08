//! Public institutional website (`site` area).
//!
//! Pages are built from the Figma file `z2gTtWLnKpaiJVD2WhbQLc`. The contact and
//! booking forms capture leads (`source = "website_form"`) for the firm resolved
//! from the request host, with purpose-specific opt-ins, a honeypot field and rate limiting.

use laravel::config::Section;
use laravel::head::{self, Head};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::storage;
use serde_json::{Value, json};

use crate::config::filesystems::PUBLIC_SITE_ASSETS_DISK;
use crate::config::services::Gemini;
use crate::http::middleware::resolve_firm::{intake_firm, resolve_public_firm};
use crate::models::firm::LegacyRevocationContact;
use crate::models::{FaqItem, Firm, FirmSiteTheme, record_activity};
use crate::services::agents::gemini::GeminiProvider;
use crate::services::agents::gemini::GeminiTransport;
use crate::services::channel_capture::{self, CaptureChannel, CapturePayload, CaptureSender};
use crate::services::contact_intake::ConsentChoices;
use crate::services::site_assistant::{self, Turn};
use crate::services::site_theme::{self, AssetKind};
use crate::support::br_phone::normalize_phone;
use crate::support::i18n::SITE_CHATBOT_NOT_CONFIGURED_PT_BR;

/// Practice areas shown on the site: (slug, pt-BR title).
pub use crate::support::practice_areas::PRACTICE_AREAS;

const THANK_YOU: &str = "Recebemos sua mensagem. Em breve entraremos em contato.";

pub async fn home(request: Request) -> laravel::Result<Page> {
    render_site_page(&request, "Site/Home", "/", "Home").await
}

pub async fn office(request: Request) -> laravel::Result<Page> {
    render_site_page(&request, "Site/Office", "/escritorio", "Escritório").await
}

pub async fn practice_areas(request: Request) -> laravel::Result<Page> {
    render_site_page(&request, "Site/PracticeAreas", "/atuacao", "Áreas de Atuação").await
}

pub async fn practice_area(Params(slug): Params<String>, request: Request) -> laravel::Result<Page> {
    let Some((slug, title)) = PRACTICE_AREAS.iter().find(|(s, _)| *s == slug) else {
        return Err(laravel::abort(404));
    };

    let firm = resolve_public_firm(&request).await?;
    let seo = site_seo(firm.as_ref(), &format!("/atuacao/{slug}"))?;
    merge_site_title(firm.as_ref(), title);
    let public_identity = public_identity(firm.as_ref());
    let site_theme = site_theme::resolve_for_firm(firm.as_ref()).await?;
    Ok(inertia::render(
        "Site/PracticeArea",
        props! { slug => *slug, title => *title, seo, publicIdentity => public_identity, siteTheme => site_theme },
    ))
}

pub async fn booking(request: Request) -> laravel::Result<Page> {
    render_site_page(&request, "Site/Booking", "/agendamento", "Agendamento").await
}

pub async fn clients(request: Request) -> laravel::Result<Page> {
    render_site_page(&request, "Site/Clients", "/clientes", "Clientes").await
}

pub async fn contact(request: Request) -> laravel::Result<Page> {
    render_site_page(&request, "Site/Contact", "/contato", "Contato").await
}

pub async fn privacy(gemini: Section<Gemini>, request: Request) -> laravel::Result<Page> {
    let firm = resolve_public_firm(&request).await?;
    let seo = site_seo(firm.as_ref(), "/privacidade")?;
    merge_site_title(firm.as_ref(), "Política de Privacidade");
    let public_identity = public_identity(firm.as_ref());
    let site_theme = site_theme::resolve_for_firm(firm.as_ref()).await?;
    let assistant_enabled = site_assistant::effective_website_assistant_enabled(&gemini, firm.as_ref());
    let assistant_transfer = firm.as_ref().and_then(|firm| {
        let identity = firm.public_site_identity.as_ref()?;
        Some(json!({
            "mechanism": identity.transfer_mechanism.map(crate::models::firm::WebsiteTransferMechanism::key),
            "destination_countries": identity.transfer_destination_countries.clone(),
        }))
    });
    let dpo = if let Some(firm_ref) = firm.as_ref() {
        crate::models::LgpdGovernanceRecord::query()
            .filter(crate::models::LgpdGovernanceRecord::firm_id.eq(firm_ref.id))
            .first()
            .await?
            .map(|r| {
                json!({
                    "name": r.dpo_name,
                    "email": r.dpo_email,
                    "phone": r.dpo_phone,
                })
            })
    } else {
        None
    };
    let controller = firm.map(|firm| {
        let legacy_contact = firm.legacy_revocation_contact();
        let identity = firm.public_site_identity.unwrap_or_default();
        let email = identity.revocation_email;
        let mut phone = identity.revocation_phone.as_deref().and_then(normalize_phone);
        let mut uses_institutional_email = false;
        if email.is_none() && phone.is_none() {
            match legacy_contact {
                Some(LegacyRevocationContact::InstitutionalEmail) => uses_institutional_email = true,
                Some(LegacyRevocationContact::Phone(number)) => phone = Some(number),
                None => {}
            }
        }
        json!({
            "name": firm.name,
            "email": email,
            "phone": phone,
            "uses_institutional_email": uses_institutional_email,
        })
    });
    Ok(inertia::render(
        "Site/Privacy",
        props! {
            seo, controller, dpo, publicIdentity => public_identity, siteTheme => site_theme,
            assistantEnabled => assistant_enabled, assistantTransfer => assistant_transfer
        },
    ))
}

pub async fn sitemap(request: Request) -> laravel::Result<Response> {
    let firm = resolve_public_firm(&request).await?;
    let origin = canonical_origin(firm.as_ref());
    let paths = [
        "/",
        "/escritorio",
        "/atuacao",
        "/agendamento",
        "/clientes",
        "/contato",
        "/privacidade",
    ];
    let area_paths = PRACTICE_AREAS.iter().map(|(slug, _)| format!("/atuacao/{slug}"));
    let urls = origin
        .as_ref()
        .map(|origin| {
            paths
                .iter()
                .map(|path| format!("<url><loc>{origin}{path}</loc></url>"))
                .chain(area_paths.map(|path| format!("<url><loc>{origin}{path}</loc></url>")))
                .collect::<String>()
        })
        .unwrap_or_default();

    Ok(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">{urls}</urlset>")
        .with_header("content-type", "application/xml; charset=utf-8"))
}

pub async fn robots(request: Request) -> laravel::Result<Response> {
    let firm = resolve_public_firm(&request).await?;
    let sitemap = canonical_origin(firm.as_ref())
        .map(|origin| format!("Sitemap: {origin}/sitemap.xml\n"))
        .unwrap_or_default();
    Ok(
        format!("User-agent: *\nAllow: /\nDisallow: /login\nDisallow: /erp\nDisallow: /adm\n{sitemap}")
            .with_header("content-type", "text/plain; charset=utf-8"),
    )
}

async fn render_site_page(request: &Request, component: &str, path: &str, title: &str) -> laravel::Result<Page> {
    let firm = resolve_public_firm(request).await?;
    let seo = site_seo(firm.as_ref(), path)?;
    merge_site_title(firm.as_ref(), title);
    let public_identity = public_identity(firm.as_ref());
    let site_theme = site_theme::resolve_for_firm(firm.as_ref()).await?;
    Ok(inertia::render(
        component,
        props! { seo, publicIdentity => public_identity, siteTheme => site_theme },
    ))
}

pub async fn logo(request: Request) -> laravel::Result<Response> {
    serve_public_asset(&request, AssetKind::Logo).await
}

pub async fn favicon(request: Request) -> laravel::Result<Response> {
    serve_public_asset(&request, AssetKind::Favicon).await
}

async fn serve_public_asset(request: &Request, kind: AssetKind) -> laravel::Result<Response> {
    let firm = resolve_public_firm(request).await?.ok_or_else(|| laravel::abort(404))?;
    let theme = FirmSiteTheme::query()
        .filter(FirmSiteTheme::firm_id.eq(firm.id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let (path, mime) = match kind {
        AssetKind::Logo => (theme.logo_path, theme.logo_mime_type),
        AssetKind::Favicon => (theme.favicon_path, theme.favicon_mime_type),
    };
    let path = path.ok_or_else(|| laravel::abort(404))?;
    let mime = mime.unwrap_or_else(|| "image/png".to_owned());
    let bytes = storage::disk(PUBLIC_SITE_ASSETS_DISK)?
        .get(&path)
        .await
        .map_err(|_| laravel::abort(404))?;

    let requested_version = request.uri().query().and_then(|q| {
        q.split('&')
            .find_map(|pair| pair.strip_prefix("v="))
            .and_then(|v| v.parse::<i64>().ok())
    });
    let cache_control = if requested_version == Some(theme.revision) {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=3600"
    };

    Ok(bytes
        .with_header("content-type", &mime)
        .with_header("x-content-type-options", "nosniff")
        .with_header("vary", "Host")
        .with_header("cache-control", cache_control))
}

fn public_identity(firm: Option<&Firm>) -> Option<Value> {
    let identity = firm?.published_site_identity()?;
    let registrations: Vec<_> = identity
        .registrations
        .iter()
        .map(|registration| format!("OAB/{} {}", registration.state, registration.number))
        .collect();
    Some(json!({ "name": identity.responsible_name, "registrations": registrations }))
}

fn merge_site_title(firm: Option<&Firm>, title: &str) {
    let name = firm.map(|firm| firm.name.as_str()).unwrap_or("Gammaro & Gonçalves");
    head::merge(Head::new().exact_title(format!("{title} | {name}")));
}

fn site_seo(firm: Option<&Firm>, path: &str) -> laravel::Result<Value> {
    let origin = canonical_origin(firm);
    let name = firm
        .map(|firm| firm.name.as_str())
        .unwrap_or("Gammaro & Gonçalves Advogados");
    let mut service = json!({
        "@context": "https://schema.org",
        "@type": "LegalService",
        "name": name,
    });
    if let Some(origin) = origin.as_deref() {
        service["url"] = json!(format!("{origin}/"));
    }
    if let Some(firm) = firm {
        if let Some(phone) = firm.phone.as_deref().filter(|value| is_public_phone(value)) {
            service["telephone"] = json!(phone);
        }
        if let Some(address) = firm.address.as_deref().filter(|value| is_public_metadata(value)) {
            service["address"] = json!({ "@type": "PostalAddress", "streetAddress": address });
        }
    }
    let json_ld = service_json_ld(&service);
    let mut metadata = json!({ "firmName": name, "jsonLd": json_ld });
    if let Some(origin) = origin {
        metadata["canonicalUrl"] = json!(format!("{origin}{path}"));
    }
    Ok(metadata)
}

fn service_json_ld(service: &Value) -> String {
    serde_json::to_string(service)
        .unwrap_or_else(|_| "{}".to_string())
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}

#[cfg(test)]
mod seo_serialization_tests {
    use super::{is_public_phone, service_json_ld};
    use serde_json::json;

    #[test]
    fn json_ld_escapes_html_significant_characters() {
        let encoded = service_json_ld(&json!({ "name": "Firm <script>&" }));
        assert!(encoded.contains("\\u003cscript\\u003e\\u0026"));
        assert!(!encoded.contains('<'));
    }

    #[test]
    fn placeholder_phone_numbers_are_not_public_metadata() {
        assert!(!is_public_phone("+55 11 0000-0000"));
        assert!(!is_public_phone("placeholder"));
        assert!(is_public_phone("+55 11 98765-4321"));
    }
}

fn canonical_origin(firm: Option<&Firm>) -> Option<String> {
    if let Some(domain) = firm
        .and_then(|firm| firm.domain.as_deref())
        .filter(|domain| is_trusted_domain(domain))
    {
        return Some(format!("https://{domain}"));
    }

    let app_url = std::env::var("APP_URL").unwrap_or_else(|_| "http://localhost:8000".into());
    let origin = app_url.strip_suffix('/').unwrap_or(&app_url);
    let (scheme, authority) = origin.split_once("://")?;
    let valid_scheme = matches!(scheme, "https" | "http");
    let mut authority_parts = authority.split(':');
    let host = authority_parts.next().unwrap_or_default();
    let port = authority_parts.next();
    let valid_authority = is_trusted_domain(host)
        && authority_parts.next().is_none()
        && port.is_none_or(|port| port.parse::<u16>().is_ok_and(|port| port > 0));
    if valid_scheme && valid_authority {
        Some(origin.to_string())
    } else {
        None
    }
}

fn is_trusted_domain(domain: &str) -> bool {
    !domain.is_empty()
        && domain.len() <= 253
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                && label.as_bytes().last().is_some_and(u8::is_ascii_alphanumeric)
                && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn is_public_metadata(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty()
        && !value.to_ascii_lowercase().contains("placeholder")
        && !value.to_ascii_lowercase().contains("confirmar")
        && !value
            .chars()
            .all(|character| !character.is_ascii_digit() || character == '0')
}

fn is_public_phone(value: &str) -> bool {
    if !is_public_metadata(value) {
        return false;
    }

    let digits = value.chars().filter(char::is_ascii_digit).collect::<String>();
    !digits.is_empty() && !digits.chars().all(|digit| digit == '0') && !digits.ends_with("00000000")
}

/// Return only the resolved firm's public FAQ entries for browser-side semantic matching.
const CHATBOT_UNAVAILABLE: &str =
    "O assistente não está disponível agora. Fale com a nossa equipe pelo botão \"Prefiro falar com a equipe\".";
fn chatbot_not_configured() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "unavailable": true, "reply": SITE_CHATBOT_NOT_CONFIGURED_PT_BR })),
    )
        .into_response()
}

/// One earlier turn of the website assistant conversation.
#[laravel::input]
pub struct ChatbotTurn {
    #[validate(
        required.message("Mensagem inválida."),
        one_of("user", "assistant").message("Mensagem inválida.")
    )]
    pub role: String,
    #[validate(
        required.message("Mensagem inválida."),
        max_length(2000).message("Use no máximo :max caracteres.")
    )]
    pub content: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ChatbotMessageForm {
    #[validate(
        required.message("Escreva sua pergunta."),
        max_length(1000).message("Use no máximo :max caracteres.")
    )]
    pub message: String,
    #[serde(default)]
    #[validate(max_items(40).message("A conversa ficou longa demais. Recomece a conversa."))]
    pub history: Vec<ChatbotTurn>,
}

/// Website assistant (ADR 0010): answers from the site's content through Gemini and logs each
/// exchange metadata in `activity_log` (AGENTS.md rule 6). Without the paid-service opt-in and key it answers 503.
pub async fn store_chatbot_message(
    gemini: Section<Gemini>,
    transport: Inject<dyn GeminiTransport>,
    request: Request,
) -> laravel::Result<Response> {
    let firm = intake_firm(&request)?;
    if !site_assistant::effective_website_assistant_enabled(&gemini, Some(firm)) {
        return Ok(chatbot_not_configured());
    }
    let form: ChatbotMessageForm = request.validate().await?;
    let Some(api_key) = gemini.api_key.clone() else {
        return Ok(chatbot_not_configured());
    };

    let provider = GeminiProvider::with_transport(
        api_key,
        [gemini.fast_model(), gemini.balanced_model(), gemini.reasoning_model()],
        gemini.fallback_models(),
        gemini.embedding_model(),
        transport.into(),
    );
    let faq: Vec<FaqItem> = serde_json::from_value(firm.faq_items.clone()).unwrap_or_default();
    let history: Vec<Turn> = form
        .history
        .iter()
        .map(|turn| Turn {
            from_visitor: turn.role == "user",
            content: turn.content.clone(),
        })
        .collect();
    let completion = match site_assistant::reply(
        &provider,
        site_assistant::system_prompt(PRACTICE_AREAS, &faq),
        &history,
        &form.message,
    )
    .await
    {
        Ok(completion) => completion,
        Err(error) => {
            tracing::warn!(%error, "website assistant unavailable");
            return Ok(chatbot_unavailable());
        }
    };

    record_activity(
        Some(firm.id),
        None,
        "website_chatbot.reply",
        None,
        None,
        json!({
            "kind": "assistant_reply",
            "provider": completion.provider,
            "model": completion.model,
            "finish_reason": completion.finish_reason,
            "usage": completion.usage,
            "request_id": completion.request_id,
        }),
    )
    .await?;

    Ok(Json(json!({ "reply": completion.content })).into_response())
}

fn chatbot_unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "unavailable": true, "reply": CHATBOT_UNAVAILABLE })),
    )
        .into_response()
}

#[laravel::input]
#[validate(anyone)]
pub struct ContactForm {
    pub practice_area: Option<String>,
    #[validate(
        required.message("Informe seu nome."),
        max_length(120).message("Use no máximo :max caracteres."),
    )]
    pub first_name: String,
    #[validate(
        required.message("Informe seu sobrenome."),
        max_length(120).message("Use no máximo :max caracteres."),
    )]
    pub last_name: String,
    #[validate(
        required.message("Informe seu telefone."),
        max_length(50).message("Use no máximo :max caracteres."),
    )]
    pub phone: String,
    #[validate(
        required.message("Informe seu e-mail."),
        email.message("Informe um e-mail válido."),
        max_length(255).message("Use no máximo :max caracteres."),
    )]
    pub email: String,
    #[validate(max_length(5000).message("Use no máximo :max caracteres."))]
    pub message: Option<String>,
    #[validate(accepted.message("Confirme que leu o aviso de privacidade."))]
    pub privacy_acknowledged: bool,
    #[serde(default)]
    pub service_sensitive_data: bool,
    #[serde(default)]
    pub newsletter: bool,
    #[validate(max_length(32))]
    pub consent_text_version: Option<String>,
    /// Honeypot: real visitors never see or fill this field.
    #[serde(default)]
    pub website: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct BookingForm {
    pub practice_area: Option<String>,
    #[validate(
        required.message("Informe seu nome."),
        max_length(255).message("Use no máximo :max caracteres."),
    )]
    pub name: String,
    #[validate(
        required.message("Informe seu e-mail."),
        email.message("Informe um e-mail válido."),
        max_length(255).message("Use no máximo :max caracteres."),
    )]
    pub email: String,
    #[validate(
        required.message("Informe seu telefone."),
        max_length(50).message("Use no máximo :max caracteres."),
    )]
    pub phone: String,
    #[validate(
        required.message("Escolha a área de atuação."),
        max_length(64).message("Use no máximo :max caracteres."),
    )]
    pub area: String,
    #[validate(required.message("Escolha a data."), date.message("Informe uma data válida."))]
    pub date: String,
    #[validate(
        required.message("Escolha o horário."),
        max_length(5).message("Use no máximo :max caracteres."),
    )]
    pub time: String,
    #[validate(max_length(5000).message("Use no máximo :max caracteres."))]
    pub message: Option<String>,
    #[validate(accepted.message("Confirme que leu o aviso de privacidade."))]
    pub privacy_acknowledged: bool,
    #[serde(default)]
    pub service_sensitive_data: bool,
    #[serde(default)]
    pub newsletter: bool,
    #[validate(max_length(32))]
    pub consent_text_version: Option<String>,
    #[serde(default)]
    pub website: Option<String>,
}

pub async fn store_contact(request: Request) -> laravel::Result<Redirect> {
    let firm = intake_firm(&request)?;
    let form: ContactForm = request.validate().await?;
    if is_bot(&form.website) {
        return Ok(Redirect::back().with("status", THANK_YOU));
    }

    channel_capture::capture(
        firm.id,
        CaptureChannel::WebsiteForm,
        CaptureSender {
            name: Some(format!("{} {}", form.first_name, form.last_name)),
            email: Some(form.email),
            email_verified: false,
            phone: Some(form.phone),
            phone_verified: false,
            ip_address: Some(request.ip().to_string()),
            user_agent: request.header("user-agent").map(str::to_owned),
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("contact_form".to_owned()),
            practice_area: form.practice_area,
            subject: Some("Contato pelo site".to_owned()),
            description: form.message,
            privacy_acknowledged: form.privacy_acknowledged,
            consents: ConsentChoices {
                sensitive_data: form.service_sensitive_data,
                newsletter: form.newsletter,
                text_version: form.consent_text_version,
            },
            needs_human_reply: true,
            ..Default::default()
        },
    )
    .await?;

    Ok(Redirect::back().with("status", THANK_YOU))
}

pub async fn store_booking(request: Request) -> laravel::Result<Redirect> {
    let firm = intake_firm(&request)?;
    let form: BookingForm = request.validate().await?;
    if is_bot(&form.website) {
        return Ok(Redirect::back().with("status", THANK_YOU));
    }

    let Some((_, area_title)) = PRACTICE_AREAS.iter().find(|(s, _)| *s == form.area) else {
        return Err(laravel::abort(422));
    };

    channel_capture::capture(
        firm.id,
        CaptureChannel::WebsiteForm,
        CaptureSender {
            name: Some(form.name),
            email: Some(form.email),
            email_verified: false,
            phone: Some(form.phone),
            phone_verified: false,
            ip_address: Some(request.ip().to_string()),
            user_agent: request.header("user-agent").map(str::to_owned),
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("booking_form".to_owned()),
            practice_area: form.practice_area,
            subject: Some(format!("Agendamento: {area_title} em {} às {}", form.date, form.time)),
            description: form.message,
            privacy_acknowledged: form.privacy_acknowledged,
            consents: ConsentChoices {
                sensitive_data: form.service_sensitive_data,
                newsletter: form.newsletter,
                text_version: form.consent_text_version,
            },
            needs_human_reply: true,
            ..Default::default()
        },
    )
    .await?;

    Ok(Redirect::back().with("status", THANK_YOU))
}

#[laravel::input]
#[validate(anyone)]
pub struct ChatbotLeadForm {
    #[validate(max_length(50))]
    pub phone: Option<String>,
    #[validate(
        required.message("Informe seu nome."),
        max_length(120).message("Use no máximo :max caracteres."),
    )]
    pub name: String,
    #[validate(
        required.message("Informe seu e-mail."),
        email.message("Informe um e-mail válido."),
        max_length(255).message("Use no máximo :max caracteres."),
    )]
    pub email: String,
    #[validate(
        required.message("Informe o assunto."),
        max_length(255).message("Use no máximo :max caracteres."),
    )]
    pub subject: String,
    #[validate(
        required.message("Descreva sua solicitação."),
        max_length(5000).message("Use no máximo :max caracteres."),
    )]
    pub description: String,
    #[validate(accepted.message("Confirme que leu o aviso de privacidade."))]
    pub privacy_acknowledged: bool,
    #[serde(default)]
    pub service_sensitive_data: bool,
    #[serde(default)]
    pub newsletter: bool,
    #[validate(max_length(32))]
    pub consent_text_version: Option<String>,
}

pub async fn store_chatbot_lead(request: Request) -> laravel::Result<Redirect> {
    let firm = intake_firm(&request)?;
    let form: ChatbotLeadForm = request.validate().await?;
    channel_capture::capture(
        firm.id,
        CaptureChannel::WebsiteChatbot,
        CaptureSender {
            name: Some(form.name),
            email: Some(form.email),
            email_verified: false,
            phone: form.phone,
            phone_verified: false,
            ip_address: Some(request.ip().to_string()),
            user_agent: request.header("user-agent").map(str::to_owned),
            ..Default::default()
        },
        CapturePayload {
            entry_point: Some("chatbot_lead".to_owned()),
            subject: Some(form.subject),
            description: Some(form.description),
            privacy_acknowledged: form.privacy_acknowledged,
            consents: ConsentChoices {
                sensitive_data: form.service_sensitive_data,
                newsletter: form.newsletter,
                text_version: form.consent_text_version,
            },
            needs_human_reply: true,
            ..Default::default()
        },
    )
    .await?;

    Ok(Redirect::back().with("status", THANK_YOU))
}

fn is_bot(honeypot: &Option<String>) -> bool {
    honeypot.as_deref().is_some_and(|v| !v.trim().is_empty())
}
