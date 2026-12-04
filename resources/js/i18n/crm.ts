import consentText from '../../consent/2026-12-04.v1.json';

export const crm = {
    contacts: 'Clientes e leads',
    newLead: 'Novo lead',
    triage: 'Triagem inicial',
    back: 'Voltar para clientes e leads',
    search: 'Buscar por nome, e-mail ou telefone',
    filter: 'Filtrar',
    all: 'Todos',
    noContacts: 'Nenhum contato encontrado.',
    type: 'Tipo',
    status: 'Situação',
    source: 'Origem',
    name: 'Nome',
    email: 'E-mail',
    phone: 'Telefone',
    subject: 'Assunto',
    description: 'Descrição da solicitação',
    channel: 'Canal da autorização',
    selectChannel: 'Selecione um canal',
    phoneChannel: 'Telefone',
    inPerson: 'Presencial',
    save: 'Cadastrar lead',
    saving: 'Cadastrando…',
    privacyAcknowledgment: 'Li o aviso de privacidade.',
    privacyNotice: 'Ler o aviso de privacidade',
    opensInNewTab: '(abre em nova aba)',
    sensitiveNotice:
        'Evite incluir dados sensíveis desnecessários, como informações de saúde, biometria ou antecedentes criminais. Inclua esses dados somente se forem indispensáveis e você autorizar o tratamento.',
    staffSensitiveNotice:
        'Evite registrar dados sensíveis desnecessários, como informações de saúde, biometria ou antecedentes criminais. Leia ou apresente cada autorização à pessoa e registre somente as que ela conceder.',
    consents: 'Autorizações',
    noConsents: 'Nenhuma autorização registrada.',
    consentActive: 'Ativa',
    consentRevoked: 'Revogada',
    revoke: 'Revogar autorização',
    revokeConfirm: 'Registre a revogação somente após confirmar a identidade da pessoa e a finalidade solicitada.',
    revokeSensitiveConfirm:
        'O assunto e a descrição são mantidos para clientes e contatos vinculados a processos. Nos demais casos, esses dados são apagados.',
};

export const contactTypes: Record<string, string> = { lead: 'Lead', client: 'Cliente' };
export const contactStatuses: Record<string, string> = {
    new: 'Novo',
    active: 'Ativo',
    inactive: 'Inativo',
    lost: 'Perdido',
    converted: 'Convertido',
};
export const contactSources: Record<string, string> = {
    manual: 'Cadastro manual',
    website_form: 'Formulário do site',
    website_chatbot: 'Assistente do site',
    whatsapp: 'WhatsApp',
    client_portal: 'Portal do cliente',
};

export const consentPurposeLabels = {
    service_sensitive_data: 'Dados sensíveis nesta solicitação',
    newsletter: 'Informações e novidades por e-mail',
};
export type ConsentPurpose = keyof typeof consentPurposeLabels;
export { consentText };

export const websiteIntakeOptions = {
    privacy_acknowledged: false,
    service_sensitive_data: false,
    newsletter: false,
    consent_text_version: consentText.version,
};
