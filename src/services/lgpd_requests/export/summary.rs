use std::fmt::Write as _;

use super::filings::write_court_filings;
use super::personal::write_personal_records;
use super::types::ExportPackage;
use crate::services::lgpd_requests::zip;
use crate::services::nfse::ClientDetails;

/// pt-BR label of a client polo for the export text.
fn polo_label(polo: &str) -> &'static str {
    match polo {
        "ativo" => "polo ativo",
        "passivo" => "polo passivo",
        "terceiro" => "terceiro",
        _ => "outro",
    }
}

/// pt-BR label of a case outcome for the export text.
fn outcome_label(outcome: &str) -> &'static str {
    match outcome {
        "procedente" => "procedente",
        "parcialmente_procedente" => "parcialmente procedente",
        "improcedente" => "improcedente",
        "acordo" => "acordo",
        "desistencia" => "desistência",
        "extinto_sem_merito" => "extinto sem resolução do mérito",
        _ => "outro",
    }
}

pub fn render_readable_summary(pkg: &ExportPackage) -> String {
    let mut out = String::new();
    write_header(&mut out, pkg);
    write_contact(&mut out, pkg);
    write_consents(&mut out, pkg);
    write_counts(&mut out, pkg);
    write_legal_cases(&mut out, pkg);
    write_obligations(&mut out, pkg);
    write_signatures(&mut out, pkg);
    write_movements(&mut out, pkg);
    write_watchlist_hits(&mut out, pkg);
    write_tax_notes(&mut out, pkg);
    write_personal_records(&mut out, &pkg.personal);
    write_court_filings(&mut out, &pkg.court_filings);
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Observação: Processos em segredo de justiça, credenciais de tribunais, notas internas privilegiadas e dados de terceiros não integram este arquivo."
    );
    let _ = writeln!(out, "{}", pkg.restricted_records_notice);

    out
}

fn write_header(out: &mut String, pkg: &ExportPackage) {
    let _ = writeln!(out, "RELATÓRIO DE DADOS PESSOAIS (LGPD — Art. 18)");
    let _ = writeln!(out, "Controlador: {}", pkg.firm_name);
    let _ = writeln!(out, "Gerado em (epoch UTC): {}", pkg.generated_at);
    let _ = writeln!(out);
}

fn write_contact(out: &mut String, pkg: &ExportPackage) {
    let Some(c) = &pkg.contact else {
        return;
    };
    let _ = writeln!(out, "1. DADOS CADASTRAIS");
    let _ = writeln!(out, "Nome: {}", c.name);
    if let Some(email) = &c.email {
        let _ = writeln!(out, "E-mail: {email}");
    }
    if let Some(phone) = &c.phone {
        let _ = writeln!(out, "Telefone: {phone}");
    }
    if c.is_company {
        let _ = writeln!(out, "Pessoa jurídica: sim");
    }
    if let Some(person) = &c.contact_person {
        let _ = writeln!(out, "Pessoa de contato: {person}");
    }
    if let Some(document) = &pkg.personal.payer_document {
        let kind = document.kind.to_uppercase();
        let _ = writeln!(out, "{kind}: {}", document.number);
    }
    if let Some(number) = &pkg.personal.document_to_review {
        let _ = writeln!(out, "CPF ou CNPJ antigo, a conferir: {number}");
    }
    let _ = writeln!(out, "Categoria: {} | Origem: {}", c.contact_type, c.source);
    if let Some(subject) = &c.subject {
        let _ = writeln!(out, "Assunto inicial: {subject}");
    }
    let _ = writeln!(out);
}

fn write_consents(out: &mut String, pkg: &ExportPackage) {
    let _ = writeln!(out, "2. CONSENTIMENTOS REGISTRADOS: {}", pkg.consents.len());
    for consent in &pkg.consents {
        let _ = writeln!(
            out,
            "- Finalidade: {} | Status: {} | Canal: {}",
            consent.purpose, consent.status, consent.channel
        );
    }
    let _ = writeln!(out);
}

fn write_counts(out: &mut String, pkg: &ExportPackage) {
    let _ = writeln!(out, "3. INTERAÇÕES: {}", pkg.interactions.len());
    let _ = writeln!(out, "4. OPORTUNIDADES: {}", pkg.opportunities.len());
    let _ = writeln!(out, "5. PROPOSTAS: {}", pkg.proposals.len());
    let _ = writeln!(out, "6. CONVERSAS NO WHATSAPP: {}", pkg.whatsapp.len());
    let _ = writeln!(out, "7. ENTRADAS DE CAPTURA: {}", pkg.channel_capture.len());
    let _ = writeln!(
        out,
        "8. PORTAL DO CLIENTE: {} registros de auditoria, {} documentos liberados, {} faturas liberadas",
        pkg.portal.audit_logs.len(),
        pkg.portal.documents.len(),
        pkg.portal.invoices.len()
    );
    let _ = writeln!(out, "9. DOCUMENTOS EXIGIDOS: {}", pkg.document_requirements.len());
    let _ = writeln!(
        out,
        "10. DOCUMENTOS NO COFRE (METADADOS): {}",
        pkg.vault_documents.len()
    );
}

fn write_legal_cases(out: &mut String, pkg: &ExportPackage) {
    let _ = writeln!(out, "11. PROCESSOS INCLUÍDOS NESTA CÓPIA: {}", pkg.legal_cases.len());
    for lc in &pkg.legal_cases {
        let number = lc.case_number.as_deref().unwrap_or("sem número CNJ");
        let polo = lc
            .client_polo
            .as_deref()
            .map_or_else(String::new, |value| format!(" — polo: {}", polo_label(value)));
        let outcome = lc
            .outcome
            .as_deref()
            .map_or_else(String::new, |value| format!(" — desfecho: {}", outcome_label(value)));
        let _ = writeln!(out, "- {} ({number}) — status: {}{polo}{outcome}", lc.title, lc.status);
    }
}

fn write_obligations(out: &mut String, pkg: &ExportPackage) {
    let _ = writeln!(out, "12. VENCIMENTOS E OBRIGAÇÕES: {}", pkg.obligations.len());
    for ob in &pkg.obligations {
        let _ = writeln!(out, "- {} — vence em {} — status: {}", ob.title, ob.due_on, ob.status);
    }
}

fn write_signatures(out: &mut String, pkg: &ExportPackage) {
    let _ = writeln!(out, "13. ASSINATURAS ELETRÔNICAS: {}", pkg.signatures.len());
    for sig in &pkg.signatures {
        let signed = sig.signed_at.as_deref().unwrap_or("não assinado");
        let _ = writeln!(
            out,
            "- status do pedido: {} — signatário: {} — assinado em: {signed}",
            sig.request_status, sig.signer_status
        );
    }
}

fn write_movements(out: &mut String, pkg: &ExportPackage) {
    let _ = writeln!(
        out,
        "14. ANDAMENTOS DE PROCESSOS MONITORADOS: {}",
        pkg.process_movements.len()
    );
    for movement in &pkg.process_movements {
        let _ = writeln!(out, "- {} — {}", movement.occurred_at, movement.description);
    }
}

fn write_watchlist_hits(out: &mut String, pkg: &ExportPackage) {
    let _ = writeln!(
        out,
        "15. PUBLICAÇÕES MONITORADAS VINCULADAS: {}",
        pkg.watchlist_hits.len()
    );
    for hit in &pkg.watchlist_hits {
        let tribunal = hit.tribunal.as_deref().unwrap_or("tribunal não informado");
        let _ = writeln!(
            out,
            "- {} ({tribunal}) — termo: {}",
            hit.availability_date, hit.matched_term
        );
    }
}

/// The electronic tax notes and the answers kept for them about the client.
fn write_tax_notes(out: &mut String, pkg: &ExportPackage) {
    let count = pkg.nfse_documents.len();
    let _ = writeln!(out, "16. NOTAS FISCAIS ELETRÔNICAS (NFS-e): {count}");
    for doc in &pkg.nfse_documents {
        if let Some(reason) = doc.ending_reason.as_deref() {
            let _ = writeln!(out, "    Motivo do encerramento ou cancelamento: {reason}");
        }
    }
    if let Some(details) = &pkg.nfse_client_details {
        write_client_answers(out, details);
    }
}

fn write_client_answers(out: &mut String, details: &ClientDetails) {
    let yes_no = |answer: bool| if answer { "sim" } else { "não" };
    if let Some(address) = &details.address {
        let _ = writeln!(out, "    Endereço para nota fiscal: {}", address.one_line());
    }
    if let Some(answer) = details.personal_use {
        let _ = writeln!(out, "    Serviço para uso pessoal: {}", yes_no(answer));
    }
    if let Some(level) = details.public_body_level.as_deref() {
        let _ = writeln!(out, "    Órgão público: {}", public_body_label(level));
    }
    if let Some(answer) = details.federal_state_company {
        let _ = writeln!(out, "    Empresa estatal federal: {}", yes_no(answer));
    }
    if let Some(answer) = details.csll_agreement {
        let _ = writeln!(out, "    Convênio com a União para reter a CSLL: {}", yes_no(answer));
    }
}

/// pt-BR label of the level of a public-law body (`tpEnteGov`, `0` when the client is none).
fn public_body_label(level: &str) -> &'static str {
    match level {
        "0" => "não",
        "1" => "sim, da União",
        "2" => "sim, estadual",
        "3" => "sim, do Distrito Federal",
        "4" => "sim, municipal",
        _ => "outro",
    }
}

pub fn build_export_zip(pkg: &ExportPackage) -> laravel::Result<Vec<u8>> {
    let json_bytes = serde_json::to_vec_pretty(pkg).map_err(|_| laravel::abort(500))?;
    let summary_text = render_readable_summary(pkg);
    zip::build_zip(&[
        ("dados-titular.json", &json_bytes),
        ("resumo-titular.txt", summary_text.as_bytes()),
    ])
    .map_err(|_| laravel::abort(500))
}
