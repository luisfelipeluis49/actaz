use laravel::head::{self, Head};
use serde_json::{Value, json};

use crate::models::Firm;

pub(super) fn public_identity(firm: Option<&Firm>) -> Option<Value> {
    let identity = firm?.published_site_identity()?;
    let registrations: Vec<_> = identity
        .registrations
        .iter()
        .map(|registration| format!("OAB/{} {}", registration.state, registration.number))
        .collect();
    Some(json!({ "name": identity.responsible_name, "registrations": registrations }))
}

pub(super) fn merge_site_title(firm: Option<&Firm>, title: &str) {
    let name = firm.map(|firm| firm.name.as_str()).unwrap_or("Gammaro & Gonçalves");
    head::merge(Head::new().exact_title(format!("{title} | {name}")));
}

pub(super) fn site_seo(firm: Option<&Firm>, path: &str) -> laravel::Result<Value> {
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

pub(super) fn canonical_origin(firm: Option<&Firm>) -> Option<String> {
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
