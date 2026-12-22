/** pt-BR copy and formatters for the Public API screen (/adm/api, #221). */

export const publicApiText = {
    pageTitle: 'API & Webhooks',
    navLabel: 'API & Webhooks',
    intro: 'Gerencie tokens de acesso pessoal para a API pública e, se você administra o escritório, webhooks de saída assinados.',
    reveal: {
        tokenTitle: 'Novo token de acesso pessoal',
        webhookTitle: 'Novo segredo de assinatura do webhook',
        warning: 'Este segredo só é exibido uma única vez. Copie e guarde em local seguro.',
        copy: 'Copiar',
        hide: 'Ocultar',
        copied: 'Copiado!',
        copyFailed: 'Não foi possível copiar automaticamente. Selecione o texto e copie manualmente.',
        tokenLabel: 'Token de acesso pessoal',
        webhookLabel: 'Segredo de assinatura',
    },
    tokens: {
        title: 'Tokens de acesso pessoal',
        description:
            'Use o token no cabeçalho Authorization: Bearer. Cada token herda apenas as permissões do seu perfil.',
        createTitle: 'Criar token',
        name: 'Nome do token',
        nameHint: 'Ex.: Integração BI do escritório.',
        nameRequired: 'Informe um nome para o token.',
        scopes: 'Escopos',
        scopesHint: 'Selecione ao menos um escopo.',
        noScopes: 'Seu perfil não possui permissões que possam ser concedidas a um token.',
        scopesRequired: 'Selecione ao menos um escopo para o token.',
        expires: 'Validade (dias)',
        expiresHint: 'Entre 1 e 365 dias. Padrão: 90.',
        expiresInvalid: 'A validade do token deve ficar entre 1 e 365 dias.',
        submit: 'Criar token',
        submitting: 'Criando token',
        empty: 'Nenhum token criado até agora.',
        columns: ['Nome', 'Prefixo', 'Escopos', 'Status', 'Datas', 'Ações'],
        created: 'Criado em',
        lastUsed: 'Último uso',
        expiresAt: 'Expira em',
        never: 'Nunca',
        yours: 'Seu token',
        otherMember: 'Outro membro',
        rotate: 'Rotacionar',
        revoke: 'Revogar',
        rotateTitle: 'Rotacionar token?',
        rotateBody:
            'Um novo token será gerado e o token atual será revogado imediatamente. Integrações que usam o token atual deixarão de funcionar até serem atualizadas.',
        revokeTitle: 'Revogar token?',
        revokeBody: 'O token será revogado imediatamente e não poderá ser reativado. Esta ação não pode ser desfeita.',
    },
    tokenStatus: { active: 'Ativo', expired: 'Expirado', revoked: 'Revogado' },
    mcp: {
        title: 'Servidor MCP (Model Context Protocol)',
        description:
            'Permite que clientes de IA externos consultem dados do escritório pelas ferramentas de leitura do assistente.',
        statusOn: 'Ativo',
        statusOff: 'Desativado',
        endpoint: 'Endpoint',
        endpointValue: (path: string) => `POST ${path}`,
        scope: 'Escopo exigido no token de acesso pessoal',
        tools: 'Ferramentas disponíveis',
        toolCount: (count: number) => `${count} ferramentas somente leitura`,
        enabledBy: 'Ativado por',
        enabledAt: 'Ativado em',
        lgpdTitle: 'Atenção à LGPD: os dados saem do ActaZ',
        lgpdRisk: (scope: string) =>
            `Com o servidor ativo, clientes de IA externos (por exemplo, Claude Desktop ou Cursor) podem consultar dados do escritório usando tokens de acesso pessoal com o escopo ${scope}. Esses clientes enviam o resultado das consultas ao próprio provedor de IA, fora do filtro de dados pessoais (redação de PII) do ActaZ.`,
        safeguardsTitle: 'Salvaguardas',
        safeguards: [
            'Somente leitura: nada é criado, alterado ou excluído.',
            'Valem as permissões atuais de quem é dono do token.',
            'Processos em segredo de justiça (art. 189 do CPC) nunca são expostos.',
            'Credenciais, certificados, usuários e configurações de segurança nunca são expostos.',
            'O registro de auditoria guarda apenas identificadores, nunca o conteúdo consultado.',
        ],
        acknowledge:
            'Declaro ciência de que o escritório, como controlador dos dados (LGPD), é responsável pelos dados enviados a clientes de IA externos.',
        enable: 'Ativar servidor MCP',
        enabling: 'Ativando servidor MCP',
        disable: 'Desativar servidor MCP',
        disabling: 'Desativando servidor MCP',
        disableTitle: 'Desativar o servidor MCP?',
        disableBody:
            'Os clientes de IA externos perdem o acesso imediatamente. Os tokens não são revogados e você pode ativar o servidor novamente.',
        adminOnly: 'Somente administradores do escritório podem ativar ou desativar o servidor MCP.',
    },
    webhooks: {
        title: 'Webhooks de saída',
        description:
            'Enviamos eventos assinados (HMAC-SHA256) para URLs HTTPS. Valide a assinatura com o segredo exibido na criação.',
        createTitle: 'Criar webhook',
        name: 'Nome do webhook',
        nameRequired: 'Informe um nome para o webhook.',
        url: 'URL HTTPS',
        urlHint: 'Somente endereços públicos com https://.',
        urlInvalid: 'Informe uma URL que comece com https://.',
        events: 'Eventos',
        eventsHint: 'Selecione ao menos um evento.',
        eventsRequired: 'Selecione ao menos um evento para o webhook.',
        noEvents: 'Nenhum evento disponível no momento.',
        active: 'Webhook ativo',
        activeHint: 'Webhooks inativos não recebem novas entregas.',
        submit: 'Criar webhook',
        submitting: 'Criando webhook',
        empty: 'Nenhum webhook cadastrado.',
        statusActive: 'Ativo',
        statusInactive: 'Inativo',
        grace: 'Assinatura dupla até',
        edit: 'Editar',
        editTitle: 'Editar webhook',
        save: 'Salvar alterações',
        saving: 'Salvando',
        rotate: 'Rotacionar segredo',
        rotateTitle: 'Rotacionar segredo de assinatura?',
        rotateBody:
            'Um novo segredo será gerado. Durante 24 horas as entregas levarão duas assinaturas (segredo novo e anterior), para que você atualize o receptor sem perder eventos.',
        remove: 'Excluir',
        removeTitle: 'Excluir webhook?',
        removeBody: 'O webhook será excluído. Esta ação não pode ser desfeita.',
        eventsLabel: 'Eventos assinados',
    },
    deliveries: {
        title: 'Entregas recentes',
        caption: 'Entregas recentes de webhooks',
        empty: 'Nenhuma entrega registrada.',
        columns: ['Evento', 'Entrega', 'Webhook', 'Status', 'Tentativas', 'HTTP', 'Último erro', 'Data', 'Ações'],
        redeliver: 'Reenviar',
        redeliverLabel: (event: string) => `Reenviar entrega do evento ${event}`,
        unknownWebhook: 'Webhook removido',
    },
    deliveryStatus: { pending: 'Pendente', delivered: 'Entregue', failed: 'Falhou' } as Record<string, string>,
    cancel: 'Cancelar',
    confirm: 'Confirmar',
    processing: 'Processando',
} as const;

export const MAX_EXPIRY_DAYS = 365;
export const DEFAULT_EXPIRY_DAYS = 90;

const EPOCH_FORMAT = new Intl.DateTimeFormat('pt-BR', {
    timeZone: 'America/Sao_Paulo',
    day: '2-digit',
    month: '2-digit',
    year: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
});

/** Formats Unix epoch seconds (as the server sends them) as dd/MM/yyyy HH:mm in America/Sao_Paulo. */
export function formatEpochBR(seconds: number | null | undefined): string {
    if (seconds === null || seconds === undefined || !Number.isFinite(seconds)) {
        return '—';
    }
    return EPOCH_FORMAT.format(new Date(seconds * 1000)).replace(',', '');
}

/** True when the epoch-seconds timestamp is in the future. */
export function isFutureEpoch(seconds: number | null | undefined, nowMs: number = Date.now()): boolean {
    return typeof seconds === 'number' && seconds * 1000 > nowMs;
}

/** Shortens long identifiers (delivery ids) for dense tables; the full value goes in `title`. */
export function shortId(value: string, size = 8): string {
    return value.length > size ? `${value.slice(0, size)}…` : value;
}

/** Collapses whitespace and caps error text so a hostile receiver cannot flood the table. */
export function sanitizeError(value: string | null | undefined, max = 140): string {
    if (!value) {
        return '—';
    }
    const flat = value.replace(/\s+/g, ' ').trim();
    return flat.length > max ? `${flat.slice(0, max)}…` : flat;
}
