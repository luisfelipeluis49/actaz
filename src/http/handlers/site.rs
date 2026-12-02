//! Public institutional website (`site` area).
//!
//! Pages are built from the Figma file `z2gTtWLnKpaiJVD2WhbQLc`. The contact and
//! booking forms capture leads (`source = "website_form"`) for the firm resolved
//! from the request host, with LGPD consent, a honeypot field and rate limiting.

use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use crate::events::ContactCreated;
use crate::http::middleware::resolve_firm::resolve_public_firm;
use crate::models::{Contact, Firm};

/// Practice areas shown on the site: (slug, pt-BR title).
pub const PRACTICE_AREAS: &[(&str, &str)] = &[
    ("direito-empresarial", "Direito Empresarial"),
    ("direito-do-trabalho", "Direito do Trabalho"),
    ("direito-tributario", "Direito Tributário"),
    ("direito-societario", "Direito Societário"),
    ("recuperacao-judicial-e-falencia", "Recuperação Judicial e Falência"),
    ("direito-do-consumidor", "Direito do Consumidor"),
    ("direito-imobiliario", "Direito Imobiliário"),
    ("direito-administrativo", "Direito Administrativo"),
];

const LEAD_SOURCE: &str = "website_form";
const THANK_YOU: &str = "Recebemos sua mensagem. Em breve entraremos em contato.";

pub async fn home() -> Page {
    inertia::render("Site/Home", props! {})
}

pub async fn office() -> Page {
    inertia::render("Site/Office", props! {})
}

pub async fn practice_areas() -> Page {
    inertia::render("Site/PracticeAreas", props! {})
}

pub async fn practice_area(Params(slug): Params<String>) -> laravel::Result<Page> {
    let Some((slug, title)) = PRACTICE_AREAS.iter().find(|(s, _)| *s == slug) else {
        return Err(laravel::abort(404));
    };

    Ok(inertia::render(
        "Site/PracticeArea",
        props! { slug => *slug, title => *title },
    ))
}

pub async fn booking() -> Page {
    inertia::render("Site/Booking", props! {})
}

pub async fn clients() -> Page {
    inertia::render("Site/Clients", props! {})
}

pub async fn contact() -> Page {
    inertia::render("Site/Contact", props! {})
}

#[laravel::input]
#[validate(anyone)]
pub struct ContactForm {
    #[validate(required, max_length(120))]
    pub first_name: String,
    #[validate(required, max_length(120))]
    pub last_name: String,
    #[validate(required, max_length(50))]
    pub phone: String,
    #[validate(required, email, max_length(255))]
    pub email: String,
    #[validate(max_length(5000))]
    pub message: Option<String>,
    #[validate(accepted)]
    pub lgpd_consent: bool,
    /// Honeypot: real visitors never see or fill this field.
    #[serde(default)]
    pub website: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct BookingForm {
    #[validate(required, max_length(255))]
    pub name: String,
    #[validate(required, email, max_length(255))]
    pub email: String,
    #[validate(required, max_length(50))]
    pub phone: String,
    #[validate(required, max_length(64))]
    pub area: String,
    #[validate(required, date)]
    pub date: String,
    #[validate(required, max_length(5))]
    pub time: String,
    #[validate(max_length(5000))]
    pub message: Option<String>,
    #[validate(accepted)]
    pub lgpd_consent: bool,
    #[serde(default)]
    pub website: Option<String>,
}

pub async fn store_contact(input: ValidRequest<ContactForm>) -> laravel::Result<Redirect> {
    let (form, request) = input.into_parts();
    if is_bot(&form.website) {
        return Ok(Redirect::back().with("status", THANK_YOU));
    }

    let firm = public_firm(&request.host()).await?;
    store_lead(
        &firm,
        format!("{} {}", form.first_name, form.last_name),
        form.email,
        form.phone,
        "Contato pelo site".to_string(),
        form.message,
    )
    .await?;

    Ok(Redirect::back().with("status", THANK_YOU))
}

pub async fn store_booking(input: ValidRequest<BookingForm>) -> laravel::Result<Redirect> {
    let (form, request) = input.into_parts();
    if is_bot(&form.website) {
        return Ok(Redirect::back().with("status", THANK_YOU));
    }

    let Some((_, area_title)) = PRACTICE_AREAS.iter().find(|(s, _)| *s == form.area) else {
        return Err(laravel::abort(422));
    };

    let firm = public_firm(&request.host()).await?;
    store_lead(
        &firm,
        form.name,
        form.email,
        form.phone,
        format!("Agendamento: {area_title} em {} às {}", form.date, form.time),
        form.message,
    )
    .await?;

    Ok(Redirect::back().with("status", THANK_YOU))
}

fn is_bot(honeypot: &Option<String>) -> bool {
    honeypot.as_deref().is_some_and(|v| !v.trim().is_empty())
}

async fn public_firm(host: &str) -> laravel::Result<Firm> {
    resolve_public_firm(Some(host))
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn store_lead(
    firm: &Firm,
    name: String,
    email: String,
    phone: String,
    subject: String,
    description: Option<String>,
) -> laravel::Result<()> {
    let contact = create!(Contact {
        firm_id: firm.id,
        contact_type: "lead",
        status: "new",
        source: LEAD_SOURCE,
        name: name,
        email: Some(email),
        phone: Some(phone),
        subject: Some(subject),
        description: description,
        lgpd_consent_at: Some(laravel::now()),
    })
    .await?;

    ContactCreated {
        firm_id: firm.id,
        actor_user_id: None,
        contact_id: contact.id,
        source: contact.source,
    }
    .dispatch()
    .await?;

    Ok(())
}
