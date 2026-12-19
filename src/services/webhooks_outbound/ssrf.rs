use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use laravel::http::client::reqwest::Url;

#[derive(Clone, Debug)]
pub struct ValidatedWebhookUrl {
    pub url: String,
    pub host: String,
    pub port: u16,
}

pub fn validate_webhook_url(raw: &str) -> Result<ValidatedWebhookUrl, String> {
    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed).map_err(|_| "URL de webhook inválida.".to_string())?;
    if parsed.scheme() != "https" {
        return Err("A URL do webhook deve usar HTTPS.".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("A URL do webhook não pode conter credenciais embutidas.".to_string());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "A URL do webhook deve informar um host válido.".to_string())?;
    check_hostname(host)?;
    let port = parsed.port_or_known_default().unwrap_or(443);
    Ok(ValidatedWebhookUrl {
        url: parsed.to_string(),
        host: normalize_host(host),
        port,
    })
}

fn normalize_host(host: &str) -> String {
    host.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase()
}

fn check_hostname(host: &str) -> Result<(), String> {
    let normalized = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let bare = normalized.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err("Endereço IP privado ou reservado não é permitido para webhooks.".to_string());
        }
        return Ok(());
    }
    if normalized.is_empty()
        || normalized == "localhost"
        || normalized.ends_with(".localhost")
        || normalized.ends_with(".local")
        || normalized.ends_with(".internal")
        || !normalized.contains('.')
    {
        return Err("Host interno ou local não é permitido para webhooks.".to_string());
    }
    Ok(())
}

pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_blocked_ipv4(v4: Ipv4Addr) -> bool {
    let [a, b, c, _] = v4.octets();
    v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_multicast()
        || v4.is_unspecified()
        || a == 0
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || a >= 240
}

fn is_blocked_ipv6(v6: Ipv6Addr) -> bool {
    if let Some(mapped) = v6.to_ipv4_mapped() {
        return is_blocked_ipv4(mapped);
    }
    if v6.to_ipv4().is_some() || v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() {
        return true;
    }
    let seg = v6.segments();
    let is_unique_local = (seg[0] & 0xfe00) == 0xfc00;
    let is_link_local = (seg[0] & 0xffc0) == 0xfe80;
    let is_site_local = (seg[0] & 0xffc0) == 0xfec0;
    let is_documentation = seg[0] == 0x2001 && seg[1] == 0x0db8;
    let is_nat64_well_known = seg[0] == 0x0064 && seg[1] == 0xff9b && seg[2..6] == [0, 0, 0, 0];
    let is_nat64_local = seg[0] == 0x0064 && seg[1] == 0xff9b && seg[2] == 0x0001;
    let is_6to4 = seg[0] == 0x2002;
    let is_teredo = seg[0] == 0x2001 && seg[1] == 0x0000;
    is_unique_local
        || is_link_local
        || is_site_local
        || is_documentation
        || is_nat64_well_known
        || is_nat64_local
        || is_6to4
        || is_teredo
}

pub async fn resolve_and_validate(raw: &str) -> Result<(ValidatedWebhookUrl, Vec<SocketAddr>), String> {
    let validated = validate_webhook_url(raw)?;
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((validated.host.as_str(), validated.port))
        .await
        .map_err(|_| "Não foi possível resolver o DNS do host de webhook.".to_string())?
        .collect();
    if addrs.is_empty() {
        return Err("O host do webhook não retornou endereços IP.".to_string());
    }
    if addrs.iter().any(|addr| is_blocked_ip(addr.ip())) {
        return Err("Destino bloqueado pela proteção SSRF (IP privado ou reservado).".to_string());
    }
    Ok((validated, addrs))
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::{is_blocked_ip, validate_webhook_url};

    #[test]
    fn blocks_private_loopback_link_local_cgnat_and_mapped_ipv6() {
        for raw in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "::1",
            "::",
            "fc00::1",
            "fd12::1",
            "fe80::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:169.254.169.254",
        ] {
            let ip: IpAddr = raw.parse().unwrap();
            assert!(is_blocked_ip(ip), "expected {raw} to be blocked");
        }
        assert!(!is_blocked_ip("93.184.216.34".parse().unwrap()));
        assert!(!is_blocked_ip("2606:2800:220:1:248:1893:25c8:1946".parse().unwrap()));
    }

    #[test]
    fn blocks_transition_and_reserved_ipv4_and_ipv6_ranges() {
        for raw in [
            "192.0.0.1",
            "192.88.99.1",
            "::127.0.0.1",
            "::10.0.0.1",
            "64:ff9b::127.0.0.1",
            "64:ff9b:1::1",
            "2002:7f00:0001::1",
            "2001:0000:4136:e378:8000:63bf:3fff:fdd2",
        ] {
            let ip: IpAddr = raw.parse().unwrap();
            assert!(is_blocked_ip(ip), "expected {raw} to be blocked");
        }
    }

    #[test]
    fn strips_brackets_from_ipv6_literal_host() {
        let validated = validate_webhook_url("https://[2606:2800:220:1:248:1893:25c8:1946]/hook").unwrap();
        assert_eq!(validated.host, "2606:2800:220:1:248:1893:25c8:1946");
    }

    #[test]
    fn validates_https_scheme_and_rejects_local_urls() {
        assert!(validate_webhook_url("http://hooks.example.com/actaz").is_err());
        assert!(validate_webhook_url("https://user:pass@hooks.example.com/actaz").is_err());
        assert!(validate_webhook_url("https://127.0.0.1/hook").is_err());
        assert!(validate_webhook_url("https://localhost/hook").is_err());
        assert!(validate_webhook_url("https://[::ffff:169.254.169.254]/hook").is_err());
        assert!(validate_webhook_url("https://hooks.example.com/actaz").is_ok());
    }
}
