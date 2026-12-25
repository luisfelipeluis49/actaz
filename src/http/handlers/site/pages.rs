use laravel::config::Section;
use laravel::inertia::{self, Page, Props, props};
use laravel::prelude::*;
use serde_json::json;

use super::seo::{canonical_origin, merge_site_title, public_identity, site_seo};
use crate::config::services::Gemini;
use crate::http::handlers::marketing;
use crate::http::middleware::resolve_firm::{is_marketing_request, require_public_firm};
use crate::models::firm::{LegacyRevocationContact, WebsiteTransferMechanism};
use crate::models::{Firm, LgpdGovernanceRecord};
use crate::services::public_site::PublicSite;
use crate::services::site_assistant;
use crate::services::site_theme;
use crate::support::br_phone::normalize_phone;

/// A page of the website: the one designed for the demo firm, and the one that every other firm has.
struct SitePage {
    title: &'static str,
    demo: &'static str,
    own: &'static str,
}

/// With the website off, the domain leads to the login page of the firm's team.
pub async fn home(request: Request) -> laravel::Result<Response> {
    if is_marketing_request(&request) {
        return Ok(marketing::home(request).await?.into_response());
    }
    let firm = require_public_firm(&request).await?;
    if !firm.website_enabled {
        return Ok(Redirect::to("/login").into_response());
    }
    let page = SitePage {
        title: "Home",
        demo: "Site/Home",
        own: "Site/Firm/Home",
    };
    Ok(render(&firm, &page, "/").await?.into_response())
}

pub async fn office(request: Request) -> laravel::Result<Page> {
    let page = SitePage {
        title: "Escritório",
        demo: "Site/Office",
        own: "Site/Firm/Office",
    };
    render_if(&request, &page, "/escritorio", |site| site.has_office).await
}

pub async fn practice_areas(request: Request) -> laravel::Result<Page> {
    let page = SitePage {
        title: "Áreas de Atuação",
        demo: "Site/PracticeAreas",
        own: "Site/Firm/PracticeAreas",
    };
    render_if(&request, &page, "/atuacao", |site| !site.practice_areas.is_empty()).await
}

/// Only for the areas that the firm has published.
pub async fn practice_area(Params(slug): Params<String>, request: Request) -> laravel::Result<Page> {
    let firm = require_public_firm(&request).await?;
    let area = PublicSite::of(&firm)
        .area(&slug)
        .cloned()
        .ok_or_else(|| laravel::abort(404))?;
    let page = SitePage {
        title: area.title,
        demo: "Site/PracticeArea",
        own: "Site/Firm/PracticeArea",
    };
    let props = page_props(&firm, area.title, &format!("/atuacao/{}", area.slug)).await?;
    Ok(inertia::render(
        page.component(&firm),
        props
            .with("slug", area.slug)
            .with("title", area.title)
            .with("summary", area.summary),
    ))
}

pub async fn booking(request: Request) -> laravel::Result<Page> {
    render_if(
        &request,
        &SitePage::shared("Agendamento", "Site/Booking"),
        "/agendamento",
        |_| true,
    )
    .await
}

pub async fn clients(request: Request) -> laravel::Result<Page> {
    if is_marketing_request(&request) {
        return marketing::clientes(request).await;
    }
    render_if(
        &request,
        &SitePage::shared("Clientes", "Site/Clients"),
        "/clientes",
        |_| true,
    )
    .await
}

pub async fn contact(request: Request) -> laravel::Result<Page> {
    if is_marketing_request(&request) {
        return marketing::contato(request).await;
    }
    render_if(
        &request,
        &SitePage::shared("Contato", "Site/Contact"),
        "/contato",
        |_| true,
    )
    .await
}

impl SitePage {
    /// A page that shows nothing but data of the firm, so all firms share it.
    const fn shared(title: &'static str, component: &'static str) -> Self {
        Self {
            title,
            demo: component,
            own: component,
        }
    }

    fn component(&self, firm: &Firm) -> &'static str {
        let is_demo = firm
            .public_site_content
            .as_ref()
            .is_some_and(|content| content.demo.is_some());
        if is_demo { self.demo } else { self.own }
    }
}

/// Renders a page that exists only when `has_content` says so.
async fn render_if(
    request: &Request,
    page: &SitePage,
    path: &str,
    has_content: fn(&PublicSite) -> bool,
) -> laravel::Result<Page> {
    let firm = require_public_firm(request).await?;
    if !has_content(&PublicSite::of(&firm)) {
        return Err(laravel::abort(404));
    }
    render(&firm, page, path).await
}

async fn render(firm: &Firm, page: &SitePage, path: &str) -> laravel::Result<Page> {
    let props = page_props(firm, page.title, path).await?;
    Ok(inertia::render(page.component(firm), props))
}

/// What the frame of every page needs. Merges the title into the document as well.
async fn page_props(firm: &Firm, title: &str, path: &str) -> laravel::Result<Props> {
    merge_site_title(firm, title);
    let site = PublicSite::of(firm);
    let seo = site_seo(firm, &site, path);
    let theme = site_theme::resolve_for_firm(Some(firm)).await?;
    Ok(props! { site, seo, publicIdentity => public_identity(firm), siteTheme => theme })
}

fn assistant_transfer_json(firm: &Firm) -> Option<serde_json::Value> {
    let identity = firm.public_site_identity.as_ref()?;
    Some(json!({
        "mechanism": identity.transfer_mechanism.map(WebsiteTransferMechanism::key),
        "destination_countries": identity.transfer_destination_countries.clone(),
    }))
}

async fn dpo_json(firm: &Firm) -> laravel::Result<Option<serde_json::Value>> {
    let record = LgpdGovernanceRecord::query()
        .filter(LgpdGovernanceRecord::firm_id.eq(firm.id))
        .first()
        .await?;
    Ok(record.map(|record| json!({ "name": record.dpo_name, "email": record.dpo_email, "phone": record.dpo_phone })))
}

/// The data controller shown on the privacy page, with the contact through which consent can be revoked.
fn controller_json(firm: Firm) -> serde_json::Value {
    let legacy_contact = firm.legacy_revocation_contact();
    let identity = firm.public_site_identity.unwrap_or_default();
    let email = identity.revocation_email;
    let mut phone = identity.revocation_phone.as_deref().and_then(normalize_phone);
    let mut institutional_email = None;
    if email.is_none() && phone.is_none() {
        match legacy_contact {
            Some(LegacyRevocationContact::InstitutionalEmail(address)) => institutional_email = Some(address),
            Some(LegacyRevocationContact::Phone(number)) => phone = Some(number),
            None => {}
        }
    }
    json!({
        "name": firm.name,
        "email": email,
        "phone": phone,
        "uses_institutional_email": institutional_email.is_some(),
        "institutional_email": institutional_email,
    })
}

/// The privacy notice stays when the website is off: the law asks for it, and the portal treats data as well.
pub async fn privacy(gemini: Section<Gemini>, request: Request) -> laravel::Result<Page> {
    let firm = require_public_firm(&request).await?;
    let props = page_props(&firm, "Política de Privacidade", "/privacidade").await?;
    let assistant_enabled =
        firm.website_enabled && site_assistant::effective_website_assistant_enabled(&gemini, Some(&firm));
    let props = props
        .with("assistantEnabled", assistant_enabled)
        .with("assistantTransfer", assistant_transfer_json(&firm))
        .with("dpo", dpo_json(&firm).await?)
        .with("controller", controller_json(firm));
    Ok(inertia::render("Site/Privacy", props))
}

pub async fn sitemap(request: Request) -> laravel::Result<Response> {
    if is_marketing_request(&request) {
        return marketing::sitemap(request).await;
    }
    let firm = require_public_firm(&request).await?;
    let urls = canonical_origin(&firm).map_or_else(String::new, |origin| {
        let paths = PublicSite::of(&firm).paths();
        paths
            .iter()
            .map(|path| format!("<url><loc>{origin}{path}</loc></url>"))
            .collect()
    });

    Ok(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">{urls}</urlset>")
        .with_header("content-type", "application/xml; charset=utf-8"))
}

pub async fn robots(request: Request) -> laravel::Result<Response> {
    if is_marketing_request(&request) {
        return marketing::robots(request).await;
    }
    let firm = require_public_firm(&request).await?;
    if !firm.website_enabled {
        return Ok("User-agent: *\nDisallow: /\n".with_header("content-type", "text/plain; charset=utf-8"));
    }
    let sitemap = canonical_origin(&firm)
        .map(|origin| format!("Sitemap: {origin}/sitemap.xml\n"))
        .unwrap_or_default();
    Ok(
        format!("User-agent: *\nAllow: /\nDisallow: /login\nDisallow: /erp\nDisallow: /adm\n{sitemap}")
            .with_header("content-type", "text/plain; charset=utf-8"),
    )
}
