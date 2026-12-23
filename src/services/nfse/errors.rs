//! Plain pt-BR rejection mapping and actionable fix guidance for Sefin Nacional error codes (#439, ADR 0086).

/// Human-friendly Portuguese explanation + concrete fix step for a provider rejection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlainRejection {
    pub code: String,
    pub message: String,
    pub guidance: String,
}

/// Returns true for provider error codes meaning the deterministic DPS/RPS identifier already exists
/// at the tax authority — MUST transition to `incerta` and look up, NEVER allocate a new number (B1).
pub fn is_duplicate_rejection_code(code: &str) -> bool {
    let trimmed = code.trim();
    trimmed.eq_ignore_ascii_case("E0014")
}

/// Maps a provider error code and raw message to plain Brazilian Portuguese guidance.
pub fn explain_rejection(code: &str, raw_message: &str) -> PlainRejection {
    let trimmed = code.trim();
    let (message, guidance) = lookup_known_code(trimmed).unwrap_or_else(|| {
        let fallback = if raw_message.trim().is_empty() {
            "A autoridade fiscal rejeitou a emissão da NFS-e."
        } else {
            raw_message.trim()
        };
        (
            fallback,
            "Confira as configurações fiscais do escritório, o CPF/CNPJ do cliente e a mensagem retornada antes de tentar nova emissão.",
        )
    });
    PlainRejection {
        code: if trimmed.is_empty() {
            "REJEICAO".to_owned()
        } else {
            trimmed.to_owned()
        },
        message: message.to_owned(),
        guidance: guidance.to_owned(),
    }
}

fn lookup_known_code(code: &str) -> Option<(&'static str, &'static str)> {
    lookup_tax_and_schema_code(code).or_else(|| lookup_auth_and_routing_code(code))
}

fn lookup_tax_and_schema_code(code: &str) -> Option<(&'static str, &'static str)> {
    match code {
        "E0014" => Some((
            "Já existe uma NFS-e ou DPS registrada com este número na autoridade fiscal.",
            "Consulte o resultado pelo identificador original para recuperar a nota; não gere novo número antes de confirmar.",
        )),
        "E0175" => Some((
            "Regime especial incompatível com a apuração pelo Simples Nacional.",
            "Ajuste o Regime Especial para 'Nenhum' nas configurações de NFS-e quando os tributos forem apurados integralmente no DAS.",
        )),
        "E0588" => Some((
            "Retenção de ISS não permitida para o regime especial informado.",
            "Para Sociedade de Profissionais (ISS fixo), mantenha o ISS fixo marcado para que a retenção fique em 0%.",
        )),
        "E0604" => Some((
            "Alíquota de ISS não deve ser informada para prestador com regime especial.",
            "Zere a alíquota de ISS ou confirme o enquadramento de Sociedade de Profissionais com seu contador.",
        )),
        "E0712" | "E0713" => Some((
            "Indicador de totais aproximados de tributos incompatível com o regime do escritório.",
            "Atualize a versão do layout ou confira o enquadramento do Simples Nacional com o suporte técnico.",
        )),
        "E0720" | "E0724" => Some((
            "Inconsistência nos campos de retenção de PIS/COFINS/CSLL (NT 007).",
            "Confira os valores de CSRF retidos na fatura antes de tentar novamente.",
        )),
        "E0958" | "E0959" => Some((
            "A classificação tributária de IBS/CBS (CST / cClassTrib) foi recusada.",
            "Confirme com seu contador os códigos cIndOp, CST e cClassTrib nas configurações de NFS-e (os 3 primeiros dígitos do cClassTrib devem coincidir com o CST).",
        )),
        _ => None,
    }
}

fn lookup_auth_and_routing_code(code: &str) -> Option<(&'static str, &'static str)> {
    match code {
        "E0714" | "E1630" => Some((
            "A assinatura digital do XML foi recusada pela Sefin Nacional.",
            "Verifique se o certificado e-CNPJ A1 ativo pertence ao mesmo CNPJ do escritório e tente novamente.",
        )),
        "E0822" => Some((
            "O prazo do município para cancelar esta NFS-e terminou. A nota continua válida.",
            "Peça no portal da NFS-e o cancelamento por análise fiscal (evento e101103) e confirme com a prefeitura se ela exige também um pedido próprio. Só cancele a fatura depois que a prefeitura aceitar. Quando o município não define um prazo, o limite do sistema é de 730 dias.",
        )),
        "E1200" | "E1632" | "E1634" | "E2210" | "E2211" | "E2213" => Some((
            "O certificado digital e-CNPJ A1 foi recusado pela autoridade fiscal.",
            "Revogue o certificado atual e cadastre um e-CNPJ A1 ICP-Brasil válido, dentro da vigência e não revogado.",
        )),
        "E1225" | "E1228" | "E1229" | "E1235" => Some((
            "A estrutura do XML da DPS não passou na validação do schema oficial.",
            "Revise os códigos de serviço, código IBGE do município e CPF/CNPJ do tomador; se persistir, contate o suporte técnico.",
        )),
        "E1270" | "E1272" => Some((
            "O município emissor informado não está ativo no convênio do Sistema Nacional NFS-e para esta competência.",
            "Confirme o código IBGE do município emissor e verifique se o escritório (Lucro Presumido/Real) deve emitir no sistema próprio da prefeitura.",
        )),
        _ => None,
    }
}
