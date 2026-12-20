/** pt-BR copy for the specialised legal workflows launcher and run labels (#218). */
export const legalWorkflowsText = {
    sectionTitle: 'Fluxos jurídicos especializados',
    sectionHint:
        'Escolha um fluxo para orientar os agentes ou mantenha a consulta livre. Todo resultado é uma minuta para revisão do advogado responsável.',
    freeFormLabel: 'Consulta livre',
    freeFormDescription: 'Pergunta aberta aos agentes, sem roteiro especializado.',
    versionPrefix: 'v. ',
    planApprovalBadge: 'Aprovação de plano obrigatória',
    pendingReviewBadge: 'Aguardando revisão jurídica',
    requiresCaseHint: 'Requer processo vinculado',
    rolloutNoticeTitle: 'Fluxos em revisão jurídica',
    rolloutNoticeBody:
        'Os fluxos especializados aguardam a revisão de um advogado antes da liberação (LEGAL_WORKFLOWS_ENABLED=false). A consulta livre continua disponível normalmente.',
    draftNoticeLabel: 'Minuta para revisão do advogado',
    workflowBadgeLabel: 'Fluxo',
} as const;

export const PENDING_ATTORNEY_REVIEW = 'pending_attorney_review';
