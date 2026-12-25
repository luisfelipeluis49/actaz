use laravel::validation::Validate;

use super::create::FirmRequest;
use crate::config::site::Site;
use crate::support::validation::field_error;

/// The longest host name in DNS.
const MAX_DOMAIN: usize = 253;
/// The longest part of a host name between two dots. The slug follows it, so it can become a subdomain.
const MAX_LABEL: usize = 63;

/// The checked names of a new firm, in the form that the database stores.
#[derive(Validate)]
pub(super) struct FirmIdentity {
    #[validate(required, max_length(255))]
    pub name: String,
    pub slug: String,
    pub domain: String,
    #[validate(required, max_length(255))]
    pub admin_name: String,
    #[validate(required, email, max_length(255))]
    pub admin_email: String,
}

impl FirmIdentity {
    pub async fn check(request: &FirmRequest<'_>) -> laravel::Result<Self> {
        let identity = Self {
            name: request.name.trim().to_owned(),
            slug: normalize_slug(request.slug)?,
            domain: normalize_domain(request.domain)?,
            admin_name: request.admin_name.trim().to_owned(),
            admin_email: request.admin_email.trim().to_ascii_lowercase(),
        };
        identity.validate().await?;
        refuse_marketing_host(&identity.domain)?;
        Ok(identity)
    }
}

fn is_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= MAX_LABEL
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn normalize_slug(raw: &str) -> laravel::Result<String> {
    let slug = raw.trim().to_ascii_lowercase();
    if is_label(&slug) {
        return Ok(slug);
    }
    Err(field_error(
        "slug",
        "O slug deve ter até 63 letras sem acento, números ou hífens, sem hífen no início ou no fim.",
    ))
}

/// A host name such as `escritorio.com.br`, in lowercase. Refuses an address (`https://…`), a port, a path and an IP.
pub fn normalize_domain(raw: &str) -> laravel::Result<String> {
    let domain = raw.trim().to_ascii_lowercase();
    let labels: Vec<&str> = domain.split('.').collect();
    let is_ip = labels
        .last()
        .is_some_and(|label| label.bytes().all(|byte| byte.is_ascii_digit()));
    if domain.len() <= MAX_DOMAIN && labels.len() > 1 && !is_ip && labels.into_iter().all(is_label) {
        return Ok(domain);
    }
    Err(field_error(
        "domain",
        "Informe só o nome do domínio, como escritorio.com.br, sem https://, porta ou caminho. Domínio com acento: use a \
         forma xn--.",
    ))
}

fn refuse_marketing_host(domain: &str) -> laravel::Result<()> {
    let config = laravel::config();
    let site = config.section::<Site>();
    if site.is_marketing_host(domain) || site.is_marketing_www_host(domain) {
        return Err(field_error(
            "domain",
            "Este domínio é do site do ActaZ (ACTAZ_MARKETING_HOST). Use o domínio do escritório.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_domain_is_a_lowercase_host_name() {
        assert_eq!(
            normalize_domain(" Escritorio-1.COM.br ").expect("valid"),
            "escritorio-1.com.br"
        );
        assert!(normalize_domain("xn--advocacia-so-joo-hpb.com.br").is_ok());
    }

    #[test]
    fn anything_but_a_host_name_is_refused() {
        let long = format!("{}.com.br", "a".repeat(64));
        for wrong in [
            "",
            "localhost",
            "https://escritorio.com.br",
            "escritorio.com.br:8443",
            "escritorio.com.br/erp",
            "escritorio.com.br.",
            "*.escritorio.com.br",
            "escritório.com.br",
            "escritorio..br",
            "-escritorio.com.br",
            "meu escritorio.com.br",
            "eu@escritorio.com.br",
            "10.0.0.1",
            "[::1]",
            &long,
        ] {
            assert!(normalize_domain(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_slug_is_one_part_of_a_host_name() {
        assert_eq!(normalize_slug(" Silva-Souza ").expect("valid"), "silva-souza");
        for wrong in ["", "silva souza", "silva_souza", "são-paulo", "-silva", "silva.souza"] {
            assert!(normalize_slug(wrong).is_err(), "{wrong}");
        }
    }
}
