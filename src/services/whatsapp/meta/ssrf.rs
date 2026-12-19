use laravel::http::client::reqwest;
use laravel::http::client::reqwest::Url;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use super::MAX_REDIRECT_HOPS;
use super::error::{WhatsappError, WhatsappErrorKind};

/// Returns `true` for any IP that must never be contacted by outbound WhatsApp requests.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    let is_cgnat = o[0] == 100 && (o[1] & 0b1100_0000) == 64;
    let is_benchmarking = o[0] == 198 && (o[1] == 18 || o[1] == 19);
    let is_ietf_protocol = o[0] == 192 && o[1] == 0 && o[2] == 0;
    let is_6to4_relay = o[0] == 192 && o[1] == 88 && o[2] == 99;
    let is_this_network = o[0] == 0;
    let is_reserved = o[0] >= 240;
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_documentation()
        || is_cgnat
        || is_benchmarking
        || is_ietf_protocol
        || is_6to4_relay
        || is_this_network
        || is_reserved
}

fn is_blocked_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped().or_else(|| ip.to_ipv4()) {
        return is_blocked_ipv4(v4);
    }
    let s = ip.segments();
    let is_ula = (s[0] & 0xfe00) == 0xfc00;
    let is_link_local = (s[0] & 0xffc0) == 0xfe80;
    let is_documentation = s[0] == 0x2001 && s[1] == 0x0db8;
    let is_nat64_wk = s[0] == 0x0064 && s[1] == 0xff9b && s[2] == 0 && s[3] == 0 && s[4] == 0 && s[5] == 0;
    let is_nat64_local = s[0] == 0x0064 && s[1] == 0xff9b && s[2] == 0x0001;
    let is_6to4 = s[0] == 0x2002;
    let is_teredo = s[0] == 0x2001 && s[1] == 0x0000;
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || is_ula
        || is_link_local
        || is_documentation
        || is_nat64_wk
        || is_nat64_local
        || is_6to4
        || is_teredo
}

/// Connect-time DNS resolver that rejects any hostname resolving to a non-public IP address.
#[derive(Clone, Default)]
pub struct PublicIpDnsResolver;

impl reqwest::dns::Resolve for PublicIpDnsResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let host = name.as_str().to_string();
            let addrs = tokio::net::lookup_host((host.as_str(), 0)).await?;
            let public = filter_public_addrs(addrs)?;
            Ok(Box::new(public.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

fn filter_public_addrs(
    addrs: impl Iterator<Item = SocketAddr>,
) -> Result<Vec<SocketAddr>, Box<dyn std::error::Error + Send + Sync>> {
    let mut public = Vec::new();
    for addr in addrs {
        if is_blocked_ip(addr.ip()) {
            return Err(Box::new(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Resolved IP address is blocked by SSRF policy",
            )));
        }
        public.push(addr);
    }
    if public.is_empty() {
        return Err(Box::new(io::Error::new(
            io::ErrorKind::AddrNotAvailable,
            "No IP addresses resolved for host",
        )));
    }
    Ok(public)
}

fn is_public_https_host(host: &str) -> bool {
    let normalized = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if normalized.is_empty() {
        return false;
    }
    let bare = normalized.trim_start_matches('[').trim_end_matches(']');
    if bare.parse::<IpAddr>().is_ok() {
        return false;
    }
    if normalized == "localhost"
        || normalized.ends_with(".localhost")
        || normalized.ends_with(".local")
        || normalized.ends_with(".internal")
        || !normalized.contains('.')
    {
        return false;
    }
    true
}

/// Returns `true` if `host` is an official Meta media host or matches the configured `graph_base_url` host.
pub fn is_allowed_meta_media_host(host: &str, graph_base_url: &str) -> bool {
    let normalized = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if normalized.is_empty() {
        return false;
    }
    if normalized == "lookaside.fbsbx.com"
        || normalized.ends_with(".fbsbx.com")
        || normalized.ends_with(".fbcdn.net")
        || normalized.ends_with(".facebook.com")
    {
        return true;
    }
    Url::parse(graph_base_url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.trim_end_matches('.').to_ascii_lowercase()))
        .is_some_and(|graph_host| graph_host == normalized)
}

fn invalid_url_error(message: &str) -> WhatsappError {
    WhatsappError {
        kind: WhatsappErrorKind::ApiError {
            status: 422,
            code: None,
            message: message.to_string(),
        },
    }
}

/// Validates a WhatsApp media download URL: HTTPS only, no credentials, no IP/loopback/local/internal hosts.
pub fn validate_media_download_url(raw_url: &str) -> Result<Url, WhatsappError> {
    let url = Url::parse(raw_url).map_err(|_| invalid_url_error("Invalid WhatsApp media download URL"))?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err(invalid_url_error(
            "WhatsApp media download URL must use HTTPS without credentials",
        ));
    }
    let Some(host) = url.host_str() else {
        return Err(invalid_url_error("WhatsApp media download URL missing host"));
    };
    if !is_public_https_host(host) {
        return Err(invalid_url_error("WhatsApp media download URL host is not allowed"));
    }
    Ok(url)
}

/// Validates the hop-0 media download URL that carries the firm's Meta Bearer token.
pub fn validate_meta_media_download_url(raw_url: &str, graph_base_url: &str) -> Result<Url, WhatsappError> {
    let url = validate_media_download_url(raw_url)?;
    let allowed = url
        .host_str()
        .is_some_and(|h| is_allowed_meta_media_host(h, graph_base_url));
    if !allowed {
        return Err(invalid_url_error(
            "WhatsApp media download host is not in the Meta allowlist",
        ));
    }
    Ok(url)
}

/// Validates a redirect hop for media downloads, returning `(next_url, same_origin)`.
pub fn validate_media_redirect(
    current_url: &str,
    location: &str,
    hop_count: usize,
) -> Result<(String, bool), WhatsappError> {
    if hop_count >= MAX_REDIRECT_HOPS {
        return Err(WhatsappError {
            kind: WhatsappErrorKind::ApiError {
                status: 502,
                code: None,
                message: "WhatsApp media redirect limit exceeded".to_string(),
            },
        });
    }
    let current = validate_media_download_url(current_url)?;
    let joined = current
        .join(location)
        .map_err(|_| invalid_url_error("Invalid WhatsApp media redirect target"))?;
    let next = validate_media_download_url(joined.as_str())?;
    let same_origin = current.scheme() == next.scheme()
        && current.host_str().map(str::to_ascii_lowercase) == next.host_str().map(str::to_ascii_lowercase)
        && current.port_or_known_default() == next.port_or_known_default();
    Ok((next.to_string(), same_origin))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_ip_rejects_private_loopback_cgnat_ula_and_ipv4_mapped() {
        let blocked = [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "172.31.255.254",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "192.0.2.1",
            "198.51.100.1",
            "203.0.113.1",
            "100.64.0.1",
            "100.127.255.254",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fd12:3456::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.5",
            "::ffff:169.254.169.254",
            "::ffff:100.64.0.1",
        ];
        for raw in blocked {
            let ip: IpAddr = raw.parse().unwrap();
            assert!(is_blocked_ip(ip), "expected {raw} to be blocked");
        }
    }

    #[test]
    fn blocked_ip_allows_public_ipv4_and_ipv6() {
        let allowed = [
            "8.8.8.8",
            "1.1.1.1",
            "157.240.1.35",
            "100.63.255.255",
            "100.128.0.1",
            "2a03:2880:f11c:8083:face:b00c::25de",
            "::ffff:157.240.1.35",
        ];
        for raw in allowed {
            let ip: IpAddr = raw.parse().unwrap();
            assert!(!is_blocked_ip(ip), "expected {raw} to be allowed");
        }
    }

    #[test]
    fn filter_public_addrs_rejects_mixed_public_and_private() {
        let addrs: Vec<SocketAddr> = vec!["157.240.1.35:443".parse().unwrap(), "10.0.0.2:443".parse().unwrap()];
        assert!(filter_public_addrs(addrs.into_iter()).is_err());

        let ok_addrs: Vec<SocketAddr> = vec!["157.240.1.35:443".parse().unwrap()];
        assert_eq!(filter_public_addrs(ok_addrs.into_iter()).unwrap().len(), 1);
    }

    #[test]
    fn meta_media_host_allowlist_accepts_meta_and_graph_base_host() {
        let graph = "https://graph.facebook.com/v21.0";
        for ok in [
            "https://lookaside.fbsbx.com/whatsapp_business/attachments/?mid=1",
            "https://edge.fbsbx.com/media/1",
            "https://scontent.xx.fbcdn.net/v/t62/1.png",
            "https://media.facebook.com/1",
        ] {
            assert!(validate_meta_media_download_url(ok, graph).is_ok(), "expected ok: {ok}");
        }
        assert!(validate_meta_media_download_url("https://evil.example.com/steal", graph).is_err());
        assert!(validate_meta_media_download_url("https://fbsbx.com.evil.net/steal", graph).is_err());
        assert!(
            validate_meta_media_download_url("https://mock.graph.test/media/1", "https://mock.graph.test/v21.0")
                .is_ok()
        );
    }
}
