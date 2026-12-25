//! Isolated PJe MNI 2.2.2 homologation (test) probe runner (#457).
//!
//! Structural isolation invariants:
//! - Accepts ONLY `(court_code, instance, credential_id)` — never a `legal_case_id`,
//!   `filing_package_id`, `deadline_id`, or `vault_document_id`.
//! - Synthesizes 100% invented PDF bytes and a synthetic CNJ number; never reads any real case
//!   or Vault document and never writes to `filing_packages`, `deadlines`, `filing_proofs`, or
//!   `legal_cases`.
//! - Gated behind `PJE_MNI_HOMOLOGATION_ENABLED` (separate from `PJE_MNI_ENABLED`) and
//!   `PJE_MNI_HOMOLOGATION_ENDPOINTS` (separate from `PJE_MNI_ENDPOINTS`, all off by default).
//! - At most `MAX_PROBES_PER_FIRM_COURT_DAY` and `MAX_PROBES_PER_COURT_DAY` leave in one day.

use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::models::deadline_workflow::invalid;
use crate::models::filing_credential::KIND_A1_PFX;
use crate::models::{FilingCredential, FilingCredentialPolicy, Firm, User, record_activity};
use crate::services::court_filing::credentials::{self, SecretBytes};
use crate::services::court_filing::mni_address_book::MniAddressBook;
use crate::services::court_filing::mni_cert::{
    IcpBrasilA1CertificateProvider, MniCertificateProvider, a1_certificate_failure_message,
};
use crate::services::court_filing::mni_endpoints::CourtInstance;
use crate::services::court_filing::mni_homologation_quota::reserve_homologation_probe;
use crate::services::court_filing::mni_last_check::ensure_own_certificate;
use crate::services::court_filing::mni_schema::{
    MniDocumentPayload, OwnedMniManifestacaoRequest, build_entregar_manifestacao_soap_async, format_mni_datetime,
    tpu_document_code,
};
use crate::services::court_filing::mni_send::{
    MniClientAuth, MniResponse, MniTransport, MniTransportError, map_transport_error,
};
use crate::services::court_filing::mni_transport::LiveMniTransport;

const SYNTHETIC_HOMOLOGATION_PDF: &[u8] = b"%PDF-1.4\n% ActaZ Homologation Synthetic Test Document (no real case data)\n1 0 obj\n<< /Type /Catalog >>\nendobj\ntrailer\n<< /Root 1 0 R >>\n%%EOF\n";

#[derive(Clone, Debug)]
pub struct HomologationProbeInput {
    pub court_code: String,
    pub instance: CourtInstance,
    pub credential_id: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct HomologationProbeOutcome {
    pub environment: &'static str,
    pub court_code: String,
    pub instance: &'static str,
    pub accepted: bool,
    pub protocol_number: Option<String>,
    pub error_code: Option<String>,
}

/// Executes a synthetic homologation probe against a verified homologation court endpoint.
/// Production entries are never reachable here and real case/package/deadline tables are never touched.
pub async fn run_homologation_probe(
    firm: &Firm,
    actor: &User,
    input: HomologationProbeInput,
) -> laravel::Result<HomologationProbeOutcome> {
    let cert_provider = IcpBrasilA1CertificateProvider;
    let transport = LiveMniTransport::for_homologation(std::sync::Arc::new(cert_provider));
    run_homologation_probe_on(firm, actor, input, &MniAddressBook::LIVE, &cert_provider, &transport).await
}

/// The same probe on an explicit address book. Only the test list of the book is ever asked for an address.
pub async fn run_homologation_probe_on(
    firm: &Firm,
    actor: &User,
    input: HomologationProbeInput,
    addresses: &MniAddressBook,
    cert_provider: &dyn MniCertificateProvider,
    transport: &dyn MniTransport,
) -> laravel::Result<HomologationProbeOutcome> {
    if !addresses.homologation_enabled() {
        return Err(invalid(
            "homologation",
            "O ambiente de homologação PJe MNI está desabilitado neste servidor.",
        ));
    }
    let endpoint = addresses
        .homologation_url(&input.court_code, input.instance)
        .ok_or_else(|| {
            invalid(
                "court_code",
                "Este tribunal não possui endpoint de homologação verificado para a instância selecionada.",
            )
        })?;
    run_homologation_probe_with_transport(firm, actor, input, endpoint, cert_provider, transport).await
}

/// Offline-testable homologation probe using an explicit endpoint, certificate provider, and transport.
/// Still enforces administrator + firm A1 opt-in + personal A1 credential and sends ONLY synthetic data.
pub async fn run_homologation_probe_with_transport(
    firm: &Firm,
    actor: &User,
    mut input: HomologationProbeInput,
    endpoint: &str,
    cert_provider: &dyn MniCertificateProvider,
    transport: &dyn MniTransport,
) -> laravel::Result<HomologationProbeOutcome> {
    input.court_code = input.court_code.trim().to_string();
    let credential = usable_probe_credential(firm.id, actor, input.credential_id).await?;
    let (pfx, pin) = credentials::decrypt_a1_material(&credential)?;
    let (soap_xml, holder_cpf) =
        build_synthetic_homologation_soap(&input.court_code, &pfx, &pin, cert_provider).await?;
    ensure_own_certificate(firm.id, actor.id, holder_cpf.as_deref())
        .await
        .map_err(|refused| invalid("credential_id", &preparation_problem(refused.code)))?;
    let log = ProbeLog {
        firm_id: firm.id,
        actor_id: actor.id,
        credential_id: credential.id,
        input: &input,
    };
    let prepared = match transport.prepare(endpoint, MniClientAuth::A1Pfx { pfx, pin }).await {
        Ok(prepared) => prepared,
        Err(err) => return log.outcome(Err(err)).await,
    };
    reserve_homologation_probe(firm.id, actor.id, credential.id, &input.court_code).await?;
    log.started().await?;
    // The last question before the request leaves: a revoked certificate or a withdrawn opt-in stops it.
    if let Err(refused) = usable_probe_credential(firm.id, actor, credential.id).await {
        log.stopped_before_send().await?;
        return Err(refused);
    }
    let res = prepared.send(&soap_xml).await;
    drop(soap_xml);
    log.outcome(res).await
}

/// Reads the firm again, so an opt-in withdrawn after the page was opened counts.
async fn usable_probe_credential(firm_id: i64, actor: &User, credential_id: i64) -> laravel::Result<FilingCredential> {
    let firm = Firm::find(firm_id).await?.ok_or_else(|| laravel::abort(404))?;
    enforce_homologation_access(&firm, actor).await?;
    let credential = credentials::resolve_active_for_actor(firm.id, actor.id, Some(credential_id)).await?;
    if credential.kind != KIND_A1_PFX {
        return Err(invalid(
            "credential_id",
            "O teste de homologação requer um certificado A1 pessoal (e-CPF) ativo.",
        ));
    }
    Ok(credential)
}

async fn enforce_homologation_access(firm: &Firm, actor: &User) -> laravel::Result<()> {
    if !FilingCredentialPolicy::manage_a1_opt_in(actor, firm).await {
        return Err(laravel::abort_with(
            403,
            "Somente administradores do escritório podem executar testes no ambiente de homologação.",
        ));
    }
    if !firm.court_filing_a1_custody_enabled {
        return Err(invalid(
            "a1_custody",
            "Habilite a custódia de certificado A1 para testar no ambiente de homologação.",
        ));
    }
    Ok(())
}

fn preparation_problem(code: &str) -> String {
    a1_certificate_failure_message(code).map_or_else(
        || format!("Falha ao preparar certificado A1 ({code}). Nada foi enviado ao tribunal."),
        ToOwned::to_owned,
    )
}

async fn build_synthetic_homologation_soap(
    court_code: &str,
    pfx: &SecretBytes,
    pin: &SecretBytes,
    cert_provider: &dyn MniCertificateProvider,
) -> laravel::Result<(SecretBytes, Option<String>)> {
    let data_envio = format_mni_datetime(laravel::now().timestamp());
    let batch = cert_provider
        .sign_documents(pfx, pin, &[SYNTHETIC_HOMOLOGATION_PDF], &data_envio)
        .await
        .map_err(|code| invalid("credential_id", &preparation_problem(code)))?;
    let doc = MniDocumentPayload {
        id_documento: "1".to_string(),
        id_documento_vinculado: None,
        tipo_documento: tpu_document_code("petition"),
        mimetype: "application/pdf".to_string(),
        nivel_sigilo: 0,
        hash_sha256: hex::encode(Sha256::digest(SYNTHETIC_HOMOLOGATION_PDF)),
        descricao: "Documento sintetico de homologacao ActaZ".to_string(),
        bytes: SecretBytes::new(SYNTHETIC_HOMOLOGATION_PDF.to_vec()),
        signature: batch.signatures.into_iter().next(),
    };
    let cnj = synthetic_homologation_cnj(court_code);
    let holder_cpf = batch.manifestante_id.clone();
    let soap = build_entregar_manifestacao_soap_async(OwnedMniManifestacaoRequest {
        id_manifestante: batch.manifestante_id,
        senha_manifestante: None,
        numero_processo: cnj,
        data_envio,
        documents: vec![doc],
    })
    .await
    .map_err(|code| invalid("homologation", &format!("Falha ao montar envelope MNI ({code}).")))?;
    Ok((soap, holder_cpf))
}

/// Builds a 20-digit synthetic CNJ number strictly for homologation probes (`0000000DD2026JTR0000`).
pub fn synthetic_homologation_cnj(court_code: &str) -> String {
    let mut parts = court_code.trim().split('.');
    let j = parts
        .next()
        .filter(|s| s.len() == 1 && s.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or("5");
    let tr = parts
        .next()
        .filter(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or("02");
    let base = format!("00000002026{j}{tr}000000");
    let rem = base.bytes().fold(0u64, |acc, b| (acc * 10 + u64::from(b - b'0')) % 97);
    let dd = 98 - rem;
    format!("0000000{dd:02}2026{j}{tr}0000")
}

struct ProbeLog<'a> {
    firm_id: i64,
    actor_id: i64,
    credential_id: i64,
    input: &'a HomologationProbeInput,
}

impl ProbeLog<'_> {
    /// Written before the send, so a closed page or a crash never hides that the certificate was used.
    async fn started(&self) -> laravel::Result<()> {
        let details = json!({
            "environment": "homologation",
            "court_code": self.input.court_code,
            "instance": self.input.instance.as_str(),
        });
        self.write("court_filing.homologation_probe_started", details).await
    }

    async fn stopped_before_send(&self) -> laravel::Result<()> {
        let details = json!({
            "environment": "homologation",
            "court_code": self.input.court_code,
            "instance": self.input.instance.as_str(),
            "accepted": false,
            "error_code": "stopped_before_send",
        });
        self.write("court_filing.homologation_probe", details).await
    }

    async fn outcome(&self, res: Result<MniResponse, MniTransportError>) -> laravel::Result<HomologationProbeOutcome> {
        let outcome = build_homologation_outcome(self.input, res);
        let details = json!({
            "environment": "homologation",
            "court_code": outcome.court_code,
            "instance": outcome.instance,
            "accepted": outcome.accepted,
            "error_code": outcome.error_code,
        });
        self.write("court_filing.homologation_probe", details).await?;
        Ok(outcome)
    }

    async fn write(&self, action: &str, details: serde_json::Value) -> laravel::Result<()> {
        record_activity(
            Some(self.firm_id),
            Some(self.actor_id),
            action,
            Some("filing_credential"),
            Some(self.credential_id),
            details,
        )
        .await?;
        Ok(())
    }
}

fn build_homologation_outcome(
    input: &HomologationProbeInput,
    res: Result<MniResponse, MniTransportError>,
) -> HomologationProbeOutcome {
    let (accepted, protocol_number, error_code) = match res {
        Ok(resp) => (true, Some(resp.protocol_number), None),
        Err(err) => {
            let mapped = map_transport_error(err);
            (false, mapped.protocol_number, Some(mapped.code.to_string()))
        }
    };
    HomologationProbeOutcome {
        environment: "homologation",
        court_code: input.court_code.clone(),
        instance: input.instance.as_str(),
        accepted,
        protocol_number,
        error_code,
    }
}
