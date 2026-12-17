use laravel::prelude::*;

use crate::http::middleware::resolve_firm::intake_firm;
use crate::services::channel_capture::{self, CaptureChannel, CapturePayload, CaptureSender};
use crate::services::contact_intake::ConsentChoices;
use crate::support::practice_areas::PRACTICE_AREAS;

pub(super) const THANK_YOU: &str = "Recebemos sua mensagem. Em breve entraremos em contato.";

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
