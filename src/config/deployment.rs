use std::str::FromStr;

use laravel::config::Section;
use laravel::http::MiddlewareConfig;

/// The one value of `DURABLE_FILES_ON_LOCAL_DISK` that accepts files on a local disk.
const ACCEPTED: &str = "accepted";

/// What the server that runs ActaZ looks like (#486, ADR 0090).
#[derive(Clone, Section)]
pub struct Deployment {
    #[env("TRUSTED_PROXIES")]
    trusted_proxies: Option<TrustedProxies>,
    #[env("DURABLE_FILES_ON_LOCAL_DISK")]
    durable_files_on_local_disk: Option<String>,
}

impl Deployment {
    /// The proxies whose `X-Forwarded-*` headers count. Empty when nobody is trusted.
    pub fn trusted_proxies(&self) -> &[String] {
        self.trusted_proxies.as_ref().map_or(&[], |proxies| &proxies.0)
    }

    /// True when a listed proxy stands for every address: `*`, `0.0.0.0/0` or `::/0`.
    pub fn trusts_everyone(&self) -> bool {
        self.trusted_proxies().iter().any(|proxy| {
            let prefix = proxy.split_once('/').map(|(_, prefix)| prefix.parse::<u8>());
            proxy == "*" || prefix == Some(Ok(0))
        })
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
        // The parser of the framework decides, so a list that passes here cannot fail when the server uses it.
        MiddlewareConfig::default()
            .try_trust_proxies(&proxies)
            .map_err(|error| error.to_string())?;
        Ok(Self(proxies))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trusting(list: &str) -> Deployment {
        Deployment {
            trusted_proxies: Some(list.parse().expect("valid list")),
            durable_files_on_local_disk: None,
        }
    }

    #[test]
    fn nobody_is_trusted_by_default() {
        assert!(Deployment::default().trusted_proxies().is_empty());
        assert!(trusting(" , ").trusted_proxies().is_empty());
        assert!(!Deployment::default().trusts_everyone());
    }

    #[test]
    fn addresses_and_networks_are_read_with_spaces_around_them() {
        let deployment = trusting("127.0.0.1, 10.0.0.0/8 ,::1,2001:db8::/32");
        assert_eq!(
            deployment.trusted_proxies(),
            ["127.0.0.1", "10.0.0.0/8", "::1", "2001:db8::/32"]
        );
        assert!(!deployment.trusts_everyone());
    }

    #[test]
    fn a_wrong_entry_is_named() {
        for wrong in ["proxy.internal", "10.0.0.0/33", "10.0.0", "127.0.0.1;10.0.0.1"] {
            let error = format!("127.0.0.1,{wrong}").parse::<TrustedProxies>().expect_err(wrong);
            assert!(error.contains(wrong), "{error}");
        }
    }

    #[test]
    fn every_way_to_trust_everyone_is_seen() {
        for everyone in ["*", "0.0.0.0/0", "::/0", "127.0.0.1,10.1.2.3/0"] {
            assert!(trusting(everyone).trusts_everyone(), "{everyone}");
        }
        assert!(!trusting("10.0.0.0/8,192.168.0.10/32,::1/128").trusts_everyone());
    }

    #[test]
    fn only_the_exact_word_accepts_local_files() {
        let with = |value: &str| Deployment {
            trusted_proxies: None,
            durable_files_on_local_disk: Some(value.to_owned()),
        };
        assert!(with("accepted").accepts_durable_files_on_local_disk());
        for value in ["", "true", "1", "yes", "Accepted"] {
            assert!(!with(value).accepts_durable_files_on_local_disk(), "{value}");
        }
        assert!(!Deployment::default().accepts_durable_files_on_local_disk());
    }
}
