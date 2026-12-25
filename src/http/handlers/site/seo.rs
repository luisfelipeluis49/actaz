use laravel::head::{self, Head};
use serde_json::{Value, json};

use crate::models::Firm;
use crate::services::public_site::PublicSite;

pub(super) fn public_identity(firm: &Firm) -> Option<Value> {
    let identity = firm.published_site_identity().filter(|_| firm.website_enabled)?;
    let registrations: Vec<_> = identity
        .registrations
        .iter()
        .map(|registration| format!("OAB/{} {}", registration.state, registration.number))
        .collect();
    Some(json!({ "name": identity.responsible_name, "registrations": registrations }))
}

pub(super) fn merge_site_title(firm: &Firm, title: &str) {
    head::merge(Head::new().exact_title(format!("{title} | {}", firm.name)));
}

pub(super) fn site_seo(firm: &Firm, site: &PublicSite, path: &str) -> Value {
    let origin = canonical_origin(firm);
    let mut metadata = json!({
        "firmName": site.name,
        "jsonLd": service_json_ld(&legal_service(site, origin.as_deref())),
    });
    if let Some(origin) = origin {
        metadata["canonicalUrl"] = json!(format!("{origin}{path}"));
    }
    metadata
}

fn legal_service(site: &PublicSite, origin: Option<&str>) -> Value {
    let mut service = json!({
        "@context": "https://schema.org",
        "@type": "LegalService",
        "name": site.name,
    });
    if let Some(origin) = origin {
        service["url"] = json!(format!("{origin}/"));
    }
    if let Some(phone) = &site.phone {
        service["telephone"] = json!(phone.number);
    }
    if let Some(email) = &site.email {
        service["email"] = json!(email);
    }
    if let Some(address) = &site.address {
        service["address"] = json!({ "@type": "PostalAddress", "streetAddress": address });
    }
    service
}

fn service_json_ld(service: &Value) -> String {
    serde_json::to_string(service)
        .unwrap_or_else(|_| "{}".to_string())
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}

pub(super) fn canonical_origin(firm: &Firm) -> Option<String> {
    if let Some(domain) = firm.domain.as_deref().filter(|domain| is_trusted_domain(domain)) {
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

#[cfg(test)]
mod seo_serialization_tests {
    use super::service_json_ld;
    use serde_json::json;

    #[test]
    fn json_ld_escapes_html_significant_characters() {
        let encoded = service_json_ld(&json!({ "name": "Firm <script>&" }));
        assert!(encoded.contains("\\u003cscript\\u003e\\u0026"));
        assert!(!encoded.contains('<'));
    }
}
