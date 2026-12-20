use crate::models::Firm;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use super::seo::{canonical_origin, merge_site_title, public_identity, site_seo};
use crate::config::services::Gemini;
use crate::http::handlers::marketing;
use crate::http::middleware::resolve_firm::{is_marketing_request, resolve_public_firm};
use crate::models::firm::LegacyRevocationContact;
use crate::services::site_assistant;
use crate::services::site_theme;
use crate::support::br_phone::normalize_phone;
use crate::support::practice_areas::PRACTICE_AREAS;

pub async fn home(request: Request) -> laravel::Result<Page> {
    if is_marketing_request(&request) {
        return marketing::home(request).await;
    }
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
    if is_marketing_request(&request) {
        return marketing::clientes(request).await;
    }
    render_site_page(&request, "Site/Clients", "/clientes", "Clientes").await
}

pub async fn contact(request: Request) -> laravel::Result<Page> {
    if is_marketing_request(&request) {
        return marketing::contato(request).await;
    }
    render_site_page(&request, "Site/Contact", "/contato", "Contato").await
}

fn assistant_transfer_json(firm: &Firm) -> Option<serde_json::Value> {
    let identity = firm.public_site_identity.as_ref()?;
    Some(json!({
        "mechanism": identity.transfer_mechanism.map(crate::models::firm::WebsiteTransferMechanism::key),
        "destination_countries": identity.transfer_destination_countries.clone(),
    }))
}

async fn dpo_json(firm: Option<&Firm>) -> laravel::Result<Option<serde_json::Value>> {
    let Some(firm) = firm else {
        return Ok(None);
    };
    let record = crate::models::LgpdGovernanceRecord::query()
        .filter(crate::models::LgpdGovernanceRecord::firm_id.eq(firm.id))
        .first()
        .await?;
    Ok(record.map(|r| {
        json!({
            "name": r.dpo_name,
            "email": r.dpo_email,
            "phone": r.dpo_phone,
        })
    }))
}

/// The data controller shown on the privacy page, with the contact through which consent can be revoked.
fn controller_json(firm: Firm) -> serde_json::Value {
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
}

pub async fn privacy(gemini: Section<Gemini>, request: Request) -> laravel::Result<Page> {
    let firm = resolve_public_firm(&request).await?;
    let seo = site_seo(firm.as_ref(), "/privacidade")?;
    merge_site_title(firm.as_ref(), "Política de Privacidade");
    let public_identity = public_identity(firm.as_ref());
    let site_theme = site_theme::resolve_for_firm(firm.as_ref()).await?;
    let assistant_enabled = site_assistant::effective_website_assistant_enabled(&gemini, firm.as_ref());
    let assistant_transfer = firm.as_ref().and_then(assistant_transfer_json);
    let dpo = dpo_json(firm.as_ref()).await?;
    let controller = firm.map(controller_json);
    Ok(inertia::render(
        "Site/Privacy",
        props! {
            seo, controller, dpo, publicIdentity => public_identity, siteTheme => site_theme,
            assistantEnabled => assistant_enabled, assistantTransfer => assistant_transfer
        },
    ))
}

pub async fn sitemap(request: Request) -> laravel::Result<Response> {
    if is_marketing_request(&request) {
        return marketing::sitemap(request).await;
    }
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
    if is_marketing_request(&request) {
        return marketing::robots(request).await;
    }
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
