use laravel::time::civil;

pub fn format_date_br(date: civil::Date) -> String {
    format!("{:02}/{:02}/{:04}", date.day(), date.month(), date.year())
}

pub fn msg_unauthorized_pt_br() -> &'static str {
    "Você não tem permissão para realizar esta ação."
}

pub fn msg_profile_updated_pt_br() -> &'static str {
    "Perfil de acesso atualizado com sucesso."
}

pub fn msg_invalid_credentials_pt_br() -> &'static str {
    "E-mail ou senha inválidos."
}

pub const SITE_INTAKE_UNAVAILABLE_PT_BR: &str = "O atendimento on-line está indisponível no momento.";
pub const SITE_CHATBOT_NOT_CONFIGURED_PT_BR: &str =
    "O assistente não está configurado. Fale com a nossa equipe pelo botão \"Prefiro falar com a equipe\".";
pub const SITE_IDENTITY_SAVED_PT_BR: &str = "Identificação pública salva.";
pub const SITE_IDENTITY_NAME_LENGTH_PT_BR: &str = "Use no máximo 160 caracteres no nome.";
pub const SITE_IDENTITY_OAB_LENGTH_PT_BR: &str = "Use no máximo 300 caracteres para as inscrições.";
pub const SITE_IDENTITY_OAB_FORMAT_PT_BR: &str =
    "Informe uma inscrição válida por linha, com UF e número. Exemplo: SP 12345.";
pub const SITE_IDENTITY_OAB_LIMIT_PT_BR: &str = "Informe até 10 inscrições.";
pub const SITE_IDENTITY_EMAIL_PT_BR: &str = "Informe um e-mail válido com até 254 caracteres.";
pub const SITE_IDENTITY_PHONE_PT_BR: &str = "Informe um telefone válido com DDD.";
pub const SITE_IDENTITY_ASSISTANT_ACTION_PT_BR: &str = "Escolha ativar ou desativar o assistente.";
pub const SITE_IDENTITY_ASSISTANT_TRANSFER_REQUIRED_PT_BR: &str =
    "Preencha e salve o mecanismo e os países de destino antes de ativar o assistente.";
pub const SITE_IDENTITY_ASSISTANT_TRANSFER_STALE_PT_BR: &str = "Os dados de transferência internacional foram alterados por outro usuário. Recarregue a página e confirme novamente.";
pub const SITE_IDENTITY_TRANSFER_MECHANISM_PT_BR: &str = "Selecione um mecanismo de transferência válido.";
pub const SITE_IDENTITY_TRANSFER_DESTINATION_LENGTH_PT_BR: &str =
    "Use no máximo 300 caracteres para os países de destino.";
pub const SITE_IDENTITY_ASSISTANT_DISABLE_BEFORE_TRANSFER_CHANGE_PT_BR: &str =
    "Desative o assistente antes de alterar os dados de transferência internacional.";

pub const SITE_IDENTITY_REVOCATION_REQUIRED_PT_BR: &str =
    "Mantenha um e-mail ou telefone para pedidos de revogação de consentimento.";
pub const SITE_IDENTITY_ERP_AI_ACTION_PT_BR: &str = "Escolha ativar ou desativar a IA no ERP.";
pub const SITE_IDENTITY_ERP_AI_TRANSFER_REQUIRED_PT_BR: &str =
    "Preencha e salve o mecanismo e os países de destino antes de ativar a IA no ERP.";
pub const SITE_IDENTITY_ERP_AI_TRANSFER_STALE_PT_BR: &str = "Os dados de transferência internacional foram alterados por outro usuário antes de confirmar a IA no ERP. Recarregue a página e confirme novamente.";
pub const SITE_IDENTITY_ERP_AI_DISABLE_BEFORE_TRANSFER_CHANGE_PT_BR: &str =
    "Desative a IA no ERP e o assistente do site antes de alterar os dados de transferência internacional.";
pub const SITE_IDENTITY_MICROSOFT_ACTION_PT_BR: &str = "Escolha ativar ou desativar o conector Microsoft 365.";
pub const SITE_IDENTITY_MICROSOFT_STALE_PT_BR: &str = "As configurações do conector Microsoft 365 foram alteradas por outro usuário. Recarregue a página e tente novamente.";
