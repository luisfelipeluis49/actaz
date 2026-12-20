import { checklistText, crm, followUpText, funnelText, reportText, retentionText } from '../../i18n/crm';
import { ptBR } from '../../i18n/pt-BR';
import { siteIdentityText } from '../../i18n/siteIdentity';
import { financeText } from '../../i18n/finance';
import { invoicingText } from '../../i18n/invoicing';
import { collectionText } from '../../i18n/finance-collection';
import { whatsappText } from '../../i18n/whatsapp';
import { vaultPtBR } from '../../i18n/vault';
import { documentTemplatesPtBR } from '../../i18n/document-templates';
import { signaturesPtBR } from '../../i18n/signatures';
import { impostosPtBR } from '../../i18n/impostos';
import { memoryPtBR } from '../../i18n/memory';
import { connectorsPtBR } from '../../i18n/connectors';
import { publicApiText } from '../../i18n/publicApi';
import { filingText } from '../../i18n/filingPackages';
import { credentialsText } from '../../i18n/filingCredentials';
import { legalAuthoritiesText } from '../../i18n/legalAuthorities';
import { legislationText } from '../../i18n/legislation';

/** ERP navigation: the single source for the sidebar, the mobile drawer and the command menu. */
export interface NavSection {
    title: string;
    /** `permission`: show the link only to users whose profile has it (the server still checks every request). */
    items: NavItem[];
}

export interface NavItem {
    label: string;
    href: string;
    permission?: string;
    requiresFollowUpEligibility?: boolean;
    administratorOnly?: boolean;
}

export const NAV_SECTIONS: NavSection[] = [
    {
        title: financeText.title,
        items: [
            { label: financeText.title, href: '/erp/financeiro', permission: 'finance.view' },
            { label: 'Valores de terceiros', href: '/erp/financeiro/valores-de-terceiros', permission: 'finance.view' },
            { label: invoicingText.title, href: '/erp/financeiro/faturamento', permission: 'finance.view' },
            {
                label: 'Honorários de sucumbência',
                href: '/erp/financeiro/honorarios-sucumbencia',
                permission: 'finance.view',
            },
            { label: collectionText.cashFlow, href: '/erp/financeiro/fluxo-de-caixa', permission: 'finance.view' },
            { label: collectionText.aging, href: '/erp/financeiro/inadimplencia', permission: 'finance.view' },
            { label: collectionText.indices, href: '/erp/financeiro/indices', permission: 'finance.view' },
            { label: 'Livros e relatórios', href: '/erp/financeiro/livros-e-relatorios', permission: 'finance.view' },
            { label: 'Orçamento e realizado', href: '/erp/financeiro/orcamento', permission: 'finance.view' },
            { label: 'Retenção documental', href: '/erp/financeiro/retencao', permission: 'finance.view' },
            { label: 'Exportação contábil', href: '/erp/financeiro/exportacao', administratorOnly: true },
        ],
    },
    {
        title: ptBR.areas.crm,
        items: [
            { label: 'Agenda & Tarefas', href: '/erp/crm/agenda' },
            {
                label: funnelText.title,
                href: '/erp/crm/funil',
                permission: 'crm.contacts.view',
            },
            {
                label: crm.contacts,
                href: '/erp/crm/contacts',
                permission: 'crm.contacts.view',
            },
            {
                label: followUpText.title,
                href: '/erp/crm/follow-ups',
                permission: 'crm.contacts.view',
                requiresFollowUpEligibility: true,
            },
            { label: 'Entradas', href: '/erp/crm/captura', permission: 'crm.contacts.view' },
            { label: whatsappText.inboxTitle, href: '/erp/crm/whatsapp', permission: 'whatsapp.gerir' },
            {
                label: crm.triage,
                href: '/erp/crm/triagem',
                permission: 'crm.contacts.manage',
            },
            { label: checklistText.templates, href: '/erp/crm/checklist-templates', administratorOnly: true },
            { label: retentionText.records, href: '/erp/crm/registros-de-conflito', administratorOnly: true },
            { label: reportText.title, href: '/erp/crm/relatorios', administratorOnly: true },
        ],
    },
    {
        title: ptBR.areas.law,
        items: [
            { label: 'Agenda & Tarefas', href: '/erp/juridico/agenda' },
            { label: 'Processos & Prazos', href: '/erp/juridico/processos' },
            { label: 'Horas', href: '/erp/horas', permission: 'timesheet.log' },
            { label: 'Prazos', href: '/erp/juridico/prazos' },
            {
                label: 'Processos parados',
                href: '/erp/juridico/processos-parados',
                permission: 'law.cases.view',
            },
            {
                label: filingText.navLabel,
                href: '/erp/juridico/peticionamento',
                permission: 'law.cases.view',
            },
            {
                label: credentialsText.navLabel,
                href: '/erp/juridico/certificados',
                permission: 'law.cases.view',
            },
            {
                label: 'Calendário forense',
                href: '/erp/juridico/calendario',
                permission: 'law.calendar.view',
            },
            {
                label: 'Audiências & Perícias',
                href: '/erp/juridico/audiencias-pericias',
            },
            {
                label: 'Publicações',
                href: '/erp/juridico/publicacoes',
                permission: 'law.publications.view',
            },
            {
                label: 'Domicílio Eletrônico',
                href: '/erp/juridico/domicilio',
                permission: 'law.domicilio.view',
            },
            { label: vaultPtBR.pageTitle, href: '/erp/juridico/documentos', permission: 'law.vault.view' },
            { label: documentTemplatesPtBR.pageTitle, href: '/erp/juridico/modelos', permission: 'modelos.usar' },
            { label: signaturesPtBR.pageTitle, href: '/erp/juridico/assinaturas', permission: 'assinaturas.gerir' },
            { label: connectorsPtBR.pageTitle, href: '/erp/juridico/arquivos-externos', permission: 'conectores.usar' },
            { label: 'Finanças & Faturamento', href: '/erp/juridico/faturamento' },
            { label: 'Assistente', href: '/erp/juridico/agentes', permission: 'agentes.usar' },
            { label: memoryPtBR.pageTitle, href: '/erp/juridico/memoria', permission: 'law.memory.view' },
            {
                label: legalAuthoritiesText.navLabel,
                href: '/erp/juridico/autoridades',
                permission: 'law.cases.view',
            },
            {
                label: legislationText.navLabel,
                href: '/erp/juridico/legislacao',
                permission: 'law.cases.view',
            },
            {
                label: 'Credenciais de tribunais',
                href: '/erp/juridico/cofre',
                permission: 'law.credentials.view',
            },
            { label: 'Calculadoras Jurídicas', href: '/erp/juridico/calculadoras', permission: 'calculadoras.usar' },
            { label: 'Monitoramento Público', href: '/erp/juridico/monitoramento', permission: 'monitoramento.gerir' },
            { label: 'Analytics & Jurimetria', href: '/erp/juridico/jurimetria', permission: 'jurimetria.ver' },
        ],
    },
    {
        title: ptBR.areas.adm,
        items: [
            { label: 'Agenda & Tarefas', href: '/erp/adm/agenda' },
            { label: 'Finanças', href: '/erp/adm/financas' },
            { label: impostosPtBR.pageTitle, href: '/erp/adm/impostos', permission: 'impostos.ver' },
            { label: 'Usuários & Perfis', href: '/adm/users' },
            { label: 'Solicitações LGPD', href: '/adm/lgpd', permission: 'lgpd.gerir' },
            { label: 'Governança LGPD', href: '/adm/lgpd/governanca', permission: 'lgpd.gerir' },
            { label: 'Incidentes de segurança', href: '/adm/incidentes', permission: 'lgpd.gerir' },
            { label: 'Política de segurança', href: '/adm/seguranca', administratorOnly: true },
            { label: 'Postura de segurança', href: '/adm/seguranca/postura', administratorOnly: true },
            { label: 'Acesso emergencial', href: '/adm/acesso-emergencial' },
            { label: 'Minha conta (2FA)', href: '/seguranca/2fa' },
            // Any active member manages their own tokens; the page shows webhooks only to administrators (#221).
            { label: publicApiText.navLabel, href: '/adm/api' },
            { label: whatsappText.admTitle, href: '/adm/whatsapp', administratorOnly: true },
            { label: 'Relatórios', href: '/erp/relatorios', permission: 'relatorios.ver' },
        ],
    },
];

export type SiteIdentityChecklist = { missing: Array<keyof typeof siteIdentityText.missing> };
export const SITE_IDENTITY_PATH = '/adm/site-identity';

export type NavAuth = {
    permissions?: string[];
    can_receive_follow_ups?: boolean;
    is_administrator?: boolean;
};

/** The same rule the server enforces: a link is shown only when the user may open it. */
export function canSeeNavItem(item: NavItem, auth: NavAuth | undefined): boolean {
    const permissions = auth?.permissions ?? [];
    return (
        (!item.permission || permissions.includes(item.permission)) &&
        (!item.administratorOnly || Boolean(auth?.is_administrator)) &&
        (!item.requiresFollowUpEligibility || Boolean(auth?.can_receive_follow_ups))
    );
}

/**
 * Sections with only the links this user may open. The site-identity settings link is added to
 * ADM when the server shares the checklist; sections left empty are dropped.
 */
export function visibleNavSections(
    auth: NavAuth | undefined,
    siteIdentity: SiteIdentityChecklist | null | undefined,
): NavSection[] {
    return NAV_SECTIONS.map((section) => {
        const items = section.items.filter((item) => canSeeNavItem(item, auth));
        if (section.title === ptBR.areas.adm && siteIdentity) {
            items.push({ label: siteIdentityText.settings, href: SITE_IDENTITY_PATH });
        }
        return { ...section, items };
    }).filter((section) => section.items.length > 0);
}
