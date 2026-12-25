use std::net::Ipv6Addr;
use std::str::FromStr;

use laravel::config::Section;
use laravel::config::app::Environment;
use laravel::http::MiddlewareConfig;

/// The one value of `DURABLE_FILES_ON_LOCAL_DISK` that accepts files on a local disk.
const ACCEPTED: &str = "accepted";

/// A trusted network with a shorter prefix covers a large part of all addresses, so it is a mistake. The largest private
/// IPv4 network, `10.0.0.0/8`, still passes. An IPv6 `/16` is already far more than the network of any proxy.
const SHORTEST_PREFIX_V4: u8 = 8;
const SHORTEST_PREFIX_V6: u8 = 16;

/// True where the rules of production apply: everywhere except `local`, `testing` and `staging`. A misspelled name, such
/// as `prod` or `Production`, must not turn a check off.
pub fn counts_as_production(environment: &Environment) -> bool {
    !matches!(
        environment,
        Environment::Local | Environment::Testing | Environment::Staging
    )
}

/// What the server that runs ActaZ looks like (#486, ADR 0090).
#[derive(Clone, Section)]
pub struct Deployment {
    #[env("TRUSTED_PROXIES")]
    trusted_proxies: Option<TrustedProxies>,
    #[env("DURABLE_FILES_ON_LOCAL_DISK")]
    durable_files_on_local_disk: Option<String>,
    /// Offer only classical key exchange to other servers. `main` applies it before this section exists
    /// (`tls_key_exchange`, ADR 0093); here it stops the start on a wrong value.
    #[env("TLS_CLASSICAL_KEY_EXCHANGE", default = false)]
    pub tls_classical_key_exchange: bool,
}

impl Deployment {
    /// The proxies whose `X-Forwarded-*` headers count. Empty when nobody is trusted.
    pub fn trusted_proxies(&self) -> &[String] {
        self.trusted_proxies.as_ref().map_or(&[], |proxies| &proxies.0)
    }

    /// The first entry that stands for everybody or for a large part of the internet: `*`, an IPv4 network larger than
    /// `/8` or an IPv6 network larger than `/16`. So `0.0.0.0/1,128.0.0.0/1` does not pass either.
    pub fn too_wide_proxy(&self) -> Option<&str> {
        let too_wide = |proxy: &&String| {
            let shortest = if proxy.contains(':') {
                SHORTEST_PREFIX_V6
            } else {
                SHORTEST_PREFIX_V4
            };
            let prefix = proxy.split_once('/').and_then(|(_, prefix)| prefix.parse::<u8>().ok());
            *proxy == "*" || prefix.is_some_and(|prefix| prefix < shortest)
        };
        self.trusted_proxies().iter().find(too_wide).map(String::as_str)
    }

    /// True when the operator states that the local disk is kept and backed up.
    pub fn accepts_durable_files_on_local_disk(&self) -> bool {
        self.durable_files_on_local_disk.as_deref().map(str::trim) == Some(ACCEPTED)
    }
}

/// A comma-separated list of IP addresses and networks. A wrong entry stops the start of the program.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TrustedProxies(Vec<String>);

impl FromStr for TrustedProxies {
    type Err = String;

    fn from_str(list: &str) -> Result<Self, Self::Err> {
        let proxies = list.split(',').map(str::trim).filter(|proxy| !proxy.is_empty());
        let proxies: Vec<String> = proxies.map(str::to_owned).collect();
        if let Some(error) = proxies.iter().find_map(|proxy| mapped_ipv4(proxy)) {
            return Err(error);
        }
        // The parser of the framework decides, so a list that passes here cannot fail when the server uses it.
        MiddlewareConfig::default()
            .try_trust_proxies(&proxies)
            .map_err(|error| error.to_string())?;
        Ok(Self(proxies))
    }
}

/// The error for an IPv4 address in its IPv6 form. laravel-rust compares the plain IPv4 address of the sender, so such an
/// entry would never match.
fn mapped_ipv4(proxy: &str) -> Option<String> {
    let (address, prefix) = proxy.split_once('/').unwrap_or((proxy, "128"));
    let plain = address.parse::<Ipv6Addr>().ok()?.to_ipv4_mapped()?;
    let network = match prefix.parse::<u8>().ok().and_then(|prefix| prefix.checked_sub(96)) {
        Some(prefix) if prefix < 32 => format!("{plain}/{prefix}"),
        _ => plain.to_string(),
    };
    Some(format!("`{proxy}` is an IPv4 address in IPv6 form; write `{network}`"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trusting(list: &str) -> Deployment {
        Deployment {
            trusted_proxies: Some(list.parse().expect("valid list")),
            ..Deployment::default()
        }
    }

    #[test]
    fn nobody_is_trusted_by_default() {
        assert!(Deployment::default().trusted_proxies().is_empty());
        assert!(trusting(" , ").trusted_proxies().is_empty());
        assert_eq!(Deployment::default().too_wide_proxy(), None);
    }

    #[test]
    fn addresses_and_networks_are_read_with_spaces_around_them() {
        let deployment = trusting("127.0.0.1, 10.0.0.0/8 ,::1,2001:db8::/32");
        assert_eq!(
            deployment.trusted_proxies(),
            ["127.0.0.1", "10.0.0.0/8", "::1", "2001:db8::/32"]
        );
        assert_eq!(deployment.too_wide_proxy(), None);
    }

    #[test]
    fn a_wrong_entry_is_named() {
        for wrong in ["proxy.internal", "10.0.0.0/33", "10.0.0", "127.0.0.1;10.0.0.1"] {
            let error = format!("127.0.0.1,{wrong}").parse::<TrustedProxies>().expect_err(wrong);
            assert!(error.contains(wrong), "{error}");
        }
    }

    #[test]
    fn a_network_that_is_a_large_part_of_the_internet_is_found() {
        for wide in [
            "*",
            "0.0.0.0/0",
            "::/0",
            "10.1.2.3/7",
            "128.0.0.0/1",
            "2000::/3",
            "2400::/15",
        ] {
            assert_eq!(trusting(&format!("127.0.0.1,{wide}")).too_wide_proxy(), Some(wide));
        }
        assert!(trusting("0.0.0.0/1,128.0.0.0/1").too_wide_proxy().is_some());
        let narrow = "10.0.0.0/8,192.168.0.10/32,::1/128,2400::/16,2606:4700::/32";
        assert_eq!(trusting(narrow).too_wide_proxy(), None);
    }

    #[test]
    fn an_ipv4_address_in_ipv6_form_is_refused_with_the_right_way_to_write_it() {
        for (wrong, right) in [
            ("::ffff:10.0.0.1", "`10.0.0.1`"),
            ("::ffff:a00:1/128", "`10.0.0.1`"),
            ("::ffff:10.0.0.0/104", "`10.0.0.0/8`"),
            ("::FFFF:10.0.0.0/64", "`10.0.0.0`"),
        ] {
            let error = wrong.parse::<TrustedProxies>().expect_err(wrong);
            assert!(error.contains(wrong) && error.contains(right), "{error}");
        }
    }

    #[test]
    fn only_three_names_leave_the_rules_of_production() {
        let counts = |name: &str| counts_as_production(&name.parse().expect("never fails"));
        for name in ["production", "prod", "Production", "Local", "stagging", ""] {
            assert!(counts(name), "{name}");
        }
        for name in ["local", "testing", "staging"] {
            assert!(!counts(name), "{name}");
        }
    }

    #[test]
    fn only_the_exact_word_accepts_local_files() {
        let with = |value: &str| Deployment {
            durable_files_on_local_disk: Some(value.to_owned()),
            ..Deployment::default()
        };
        assert!(with("accepted").accepts_durable_files_on_local_disk());
        for value in ["", "true", "1", "yes", "Accepted"] {
            assert!(!with(value).accepts_durable_files_on_local_disk(), "{value}");
        }
        assert!(!Deployment::default().accepts_durable_files_on_local_disk());
    }
}
