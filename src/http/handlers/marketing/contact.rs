use laravel::model::create;
use laravel::prelude::*;

use crate::models::MarketingInquiry;

pub const MARKETING_CONTACT_FLASH_KEY: &str = "marketing_contact_status";
const CONSENT_TEXT_VERSION: &str = "marketing-demo-2026-12";
const THANK_YOU: &str = "Recebemos seu pedido de demonstração. Nossa equipe responderá pelo e-mail informado.";

#[laravel::input]
#[validate(anyone)]
pub struct MarketingContactForm {
    #[validate(
        required.message("Informe seu nome."),
        min_length(2).message("Informe pelo menos :min caracteres."),
        max_length(120).message("Use no máximo :max caracteres."),
    )]
    pub name: String,
    #[validate(
        required.message("Informe seu e-mail."),
        email.message("Informe um e-mail válido."),
        max_length(160).message("Use no máximo :max caracteres."),
    )]
    pub email: String,
    #[validate(max_length(160).message("Use no máximo :max caracteres."))]
    pub firm: Option<String>,
    #[validate(max_length(40).message("Use no máximo :max caracteres."))]
    pub phone: Option<String>,
    #[validate(one_of(["1", "2-5", "6-20", "21+"]).message("Selecione um tamanho de equipe válido."))]
    pub team_size: Option<String>,
    #[validate(
        required.message("Conte brevemente como podemos ajudar."),
        min_length(10).message("Escreva pelo menos :min caracteres."),
        max_length(2000).message("Use no máximo :max caracteres."),
    )]
    pub message: String,
    #[serde(default)]
    #[validate(accepted.message("Confirme a autorização LGPD para enviar o pedido."))]
    pub lgpd_consent: bool,
    #[validate(
        required.message("Versão do termo de consentimento inválida."),
        one_of(["marketing-demo-2026-12"]).message("Versão do termo de consentimento inválida."),
    )]
    pub consent_text_version: String,
    /// Honeypot: real visitors never see or fill this field.
    #[serde(default)]
    pub website: Option<String>,
}

pub async fn store_contact(request: Request) -> laravel::Result<Redirect> {
    let form: MarketingContactForm = request.validate().await?;
    if is_bot(&form.website) {
        return Ok(Redirect::to("/contato").with(MARKETING_CONTACT_FLASH_KEY, THANK_YOU));
    }

    let now = laravel::now().timestamp();
    create!(MarketingInquiry {
        name_encrypted: form.name.trim().to_owned(),
        email_encrypted: form.email.trim().to_owned(),
        phone_encrypted: non_empty(form.phone),
        message_encrypted: form.message.trim().to_owned(),
        firm_name: non_empty(form.firm),
        team_size: non_empty(form.team_size),
        consent_text_version: CONSENT_TEXT_VERSION.to_owned(),
        consented_at: now,
        created_at: now,
    })
    .await?;

    Ok(Redirect::to("/contato").with(MARKETING_CONTACT_FLASH_KEY, THANK_YOU))
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

fn is_bot(honeypot: &Option<String>) -> bool {
    honeypot.as_deref().is_some_and(|v| !v.trim().is_empty())
}
