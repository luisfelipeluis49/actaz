//! Certificates, court filing and NFS-e. The same modules as in `tests/main.rs`: `cargo test --test filing <file>::`.

#[allow(dead_code, unused_imports, reason = "each area uses part of the shared helpers")]
#[path = "../common/mod.rs"]
mod common;

#[path = "../assisted_filing/mod.rs"]
mod assisted_filing;
#[path = "../certificates/mod.rs"]
mod certificates;
#[path = "../court_credentials.rs"]
mod court_credentials;
#[path = "../court_filing_automation/mod.rs"]
mod court_filing_automation;
#[path = "../nfse_issuance/mod.rs"]
mod nfse_issuance;
