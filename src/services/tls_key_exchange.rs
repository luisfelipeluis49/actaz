//! Which key exchange ActaZ offers to other servers (#491, ADR 0093).
//!
//! aws-lc-rs offers the post-quantum X25519MLKEM768 first. It makes the first message of a connection about 1.2 kB
//! longer, and some old servers and firewalls drop it instead of answering with an older group. `reqwest` takes the
//! provider of the process, so the switch counts for all connections together, not for one server. Only the S3 and SQS
//! clients bring a provider of their own and do not follow it.

use laravel::config::Env;
use rustls::crypto::{CryptoProvider, aws_lc_rs};

/// `true` offers the classical groups only. `Deployment` reads the same variable, so a wrong value stops the start.
pub const CLASSICAL_KEY_EXCHANGE: &str = "TLS_CLASSICAL_KEY_EXCHANGE";

/// The provider of aws-lc-rs, without the post-quantum group if `classical_only`.
///
/// The order is written down here, because the default of rustls changes: 0.23.49 moved P-384 before X25519. The first
/// message carries a key share for the post-quantum group and for the first classical one, so X25519 stays first.
pub fn provider(classical_only: bool) -> CryptoProvider {
    use aws_lc_rs::kx_group::{SECP256R1, SECP384R1, X25519, X25519MLKEM768};

    let mut provider = aws_lc_rs::default_provider();
    provider.kx_groups = vec![X25519, SECP256R1, SECP384R1];
    if !classical_only {
        provider.kx_groups.insert(0, X25519MLKEM768);
    }
    provider
}

/// Sets the provider of this process. Call it before the application exists: the framework sets its own provider only
/// when there is none, and a client that was built earlier keeps the provider of that time.
pub fn install() {
    let classical_only = Env::from_process().get(CLASSICAL_KEY_EXCHANGE).unwrap_or(false);
    // An error means that a provider is already there. Only `main` calls this, as its first step.
    let _ = provider(classical_only).install_default();
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::sync::Arc;

    use rustls::pki_types::{PrivatePkcs8KeyDer, ServerName};
    use rustls::server::Acceptor;
    use rustls::version::TLS12;
    use rustls::{ClientConfig, ClientConnection, NamedGroup, RootCertStore, ServerConfig, ServerConnection};

    use super::provider;

    const CLASSICAL: [NamedGroup; 3] = [NamedGroup::X25519, NamedGroup::secp256r1, NamedGroup::secp384r1];

    fn client(classical_only: bool, roots: RootCertStore) -> ClientConnection {
        let config = ClientConfig::builder_with_provider(Arc::new(provider(classical_only)))
            .with_safe_default_protocol_versions()
            .expect("protocol versions")
            .with_root_certificates(roots)
            .with_no_client_auth();
        let name = ServerName::try_from("localhost").expect("name");
        ClientConnection::new(Arc::new(config), name).expect("client")
    }

    /// The groups in the first message of a connection, as the other server reads them.
    fn offered_groups(classical_only: bool) -> Vec<NamedGroup> {
        let mut hello = Vec::new();
        let mut client = client(classical_only, RootCertStore::empty());
        client.write_tls(&mut hello).expect("write");
        let mut acceptor = Acceptor::default();
        acceptor.read_tls(&mut Cursor::new(hello)).expect("read");
        let accepted = acceptor.accept().map_err(|(error, _)| error).expect("hello");
        accepted
            .expect("whole hello")
            .client_hello()
            .named_groups()
            .expect("groups")
            .to_vec()
    }

    #[test]
    fn the_post_quantum_group_is_offered_before_the_classical_ones() {
        let mut expected = vec![NamedGroup::X25519MLKEM768];
        expected.extend(CLASSICAL);
        assert_eq!(offered_groups(false), expected);
    }

    #[test]
    fn the_switch_offers_the_classical_groups_only() {
        assert_eq!(offered_groups(true), CLASSICAL);
    }

    /// Accepts TLS 1.2 with P-256 only, as many old servers do.
    fn old_server() -> (ServerConnection, RootCertStore) {
        let own = rcgen::generate_simple_self_signed(["localhost".to_owned()]).expect("certificate");
        let mut roots = RootCertStore::empty();
        roots.add(own.cert.der().clone()).expect("root");
        let mut old = provider(true);
        old.kx_groups.retain(|group| group.name() == NamedGroup::secp256r1);
        let key = PrivatePkcs8KeyDer::from(own.signing_key.serialize_der());
        let config = ServerConfig::builder_with_provider(Arc::new(old))
            .with_protocol_versions(&[&TLS12])
            .expect("TLS 1.2")
            .with_no_client_auth()
            .with_single_cert(vec![own.cert.der().clone()], key.into())
            .expect("server config");
        (ServerConnection::new(Arc::new(config)).expect("server"), roots)
    }

    #[test]
    fn an_old_server_is_reached_with_and_without_the_switch() {
        for classical_only in [false, true] {
            let (mut server, roots) = old_server();
            let mut client = client(classical_only, roots);
            while client.is_handshaking() || server.is_handshaking() {
                exchange(&mut client, &mut server);
            }
            let group = client.negotiated_key_exchange_group().expect("group");
            assert_eq!(group.name(), NamedGroup::secp256r1);
        }
    }

    fn exchange(client: &mut ClientConnection, server: &mut ServerConnection) {
        let (mut sent, mut answer) = (Vec::new(), Vec::new());
        client.write_tls(&mut sent).expect("client write");
        server.read_tls(&mut Cursor::new(sent)).expect("server read");
        server.process_new_packets().expect("server state");
        server.write_tls(&mut answer).expect("server write");
        client.read_tls(&mut Cursor::new(answer)).expect("client read");
        client.process_new_packets().expect("client state");
    }
}
