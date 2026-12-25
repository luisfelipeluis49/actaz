import { checklistText, crm, followUpText, funnelText, reportText, retentionText } from '../../i18n/crm';
import { ptBR } from '../../i18n/pt-BR';
import { siteIdentityText } from '../../i18n/siteIdentity';
import { financeText } from '../../i18n/finance';
import { frequentText } from '../../i18n/frequentParties';
import { invoicingText } from '../../i18n/invoicing';
import { collectionText } from '../../i18n/finance-collection';
import { whatsappText } from '../../i18n/whatsapp';
import { vaultPtBR } from '../../i18n/vault';
import { documentTemplatesPtBR } from '../../i18n/document-templates';
import { signaturesPtBR } from '../../i18n/signatures';
import { impostosPtBR, TAX_SETTINGS } from '../../i18n/impostos';
import { CLOSING_PAGE, closingText } from '../../i18n/month-closing';
import { memoryPtBR } from '../../i18n/memory';
import { connectorsPtBR } from '../../i18n/connectors';
import { publicApiText } from '../../i18n/publicApi';
import { filingText } from '../../i18n/filingPackages';
import { credentialsText } from '../../i18n/filingCredentials';
import { legalAuthoritiesText } from '../../i18n/legalAuthorities';
import { legislationText } from '../../i18n/legislation';

/** Names of the stroke icons drawn in NavIcons.tsx. */
export type NavIconName =
    | 'home'
    | 'calendar'
    | 'inbox'
    | 'briefcase'
    | 'clock'
    | 'gavel'
    | 'newspaper'
    | 'mail'
    | 'pause'
    | 'timer'
    | 'building'
    | 'folder'
    | 'sparkles'
    | 'book'
    | 'scroll'
    | 'layers'
    | 'calculator'
    | 'chart'
    | 'funnel'
    | 'users'
    | 'repeat'
    | 'download'
    | 'message'
    | 'checklist'
    | 'settings'
    | 'wallet'
    | 'receipt'
    | 'landmark'
    | 'shield'
    | 'lock'
    | 'plug'
    | 'globe'
    | 'user'
    | 'more'
    | 'chevron'
    | 'logout'
    | 'key'
    | 'send'
    | 'pen'
    | 'file'
    | 'cloud'
    | 'eye'
    | 'alert'
    | 'bot'
    | 'scale'
    | 'panel';

/** ERP navigation: the single source for the sidebar, the mobile drawer and the command menu. */
export interface NavSection {
    id: string;
    /** Group name in the command menu; empty for the headerless top block. */
    title: string;
    /** Module name on the sidebar rail and as the panel heading. */
    label: string;
    /** Rail icon. */
    icon: NavIconName;
    items: NavItem[];
}

/** A link (`href`) or a group (`children`, rendered as a labelled list in the module panel). */
export interface NavItem {
    label: string;
    href?: string;
    icon?: NavIconName;
    children?: NavItem[];
    /**
     * `permission`: show the link only to users whose profile has it, or one of them (the server still checks every
     * request). `tests/nav_access.rs` compares this with what the server allows each profile.
     */
    permission?: string | string[];
    requiresFollowUpEligibility?: boolean;
    administratorOnly?: boolean;
}

const MAIN: NavSection = {
    id: 'principal',
    label: 'Início',
    icon: 'home',
    title: '',
    items: [
        { label: 'Início', href: '/erp', icon: 'home' },
        {
            label: 'Agenda',
            icon: 'calendar',
            children: [
                { label: ptBR.areas.law, href: '/erp/juridico/agenda' },
                { label: 'CRM', href: '/erp/crm/agenda' },
                { label: 'Administrativo', href: '/erp/adm/agenda' },
            ],
        },
        { label: 'Caixa de entrada', href: '/erp/notificacoes', icon: 'inbox' },
    ],
};

const LAW: NavSection = {
    id: 'juridico',
    label: ptBR.areas.law,
    icon: 'scale',
    title: ptBR.areas.law,
    items: [
        { label: 'Processos', href: '/erp/juridico/processos', icon: 'briefcase' },
        { label: 'Prazos', href: '/erp/juridico/prazos', icon: 'clock' },
        { label: 'Audiências & Perícias', href: '/erp/juridico/audiencias-pericias', icon: 'gavel' },
        {
            label: 'Publicações',
            href: '/erp/juridico/publicacoes',
            icon: 'newspaper',
            permission: 'law.publications.view',
        },
        {
            label: 'Domicílio Eletrônico',
            href: '/erp/juridico/domicilio',
            icon: 'mail',
            permission: 'law.domicilio.view',
        },
        {
            label: 'Processos parados',
            href: '/erp/juridico/processos-parados',
            icon: 'pause',
            permission: 'law.cases.view',
        },
        { label: 'Horas', href: '/erp/horas', icon: 'timer', permission: 'timesheet.log' },
        {
            label: 'Tribunais',
            icon: 'building',
            children: [
                { label: filingText.navLabel, href: '/erp/juridico/peticionamento', permission: 'law.cases.view' },
                { label: credentialsText.navLabel, href: '/erp/juridico/certificados', permission: 'law.cases.view' },
                { label: 'Credenciais de tribunais', href: '/erp/juridico/cofre', permission: 'law.credentials.view' },
                { label: 'Calendário forense', href: '/erp/juridico/calendario', permission: 'law.calendar.view' },
                {
                    label: 'Monitoramento Público',
                    href: '/erp/juridico/monitoramento',
                    permission: 'monitoramento.gerir',
                },
            ],
        },
        {
            label: 'Documentos',
            icon: 'folder',
            children: [
                { label: vaultPtBR.pageTitle, href: '/erp/juridico/documentos', permission: 'law.vault.view' },
                { label: documentTemplatesPtBR.pageTitle, href: '/erp/juridico/modelos', permission: 'modelos.usar' },
                // Every member may open it; the rows are the documents they may see.
                { label: signaturesPtBR.pageTitle, href: '/erp/juridico/assinaturas' },
                {
                    label: connectorsPtBR.pageTitle,
                    href: '/erp/juridico/arquivos-externos',
                    permission: 'conectores.usar',
                },
            ],
        },
    ],
};

const AI: NavSection = {
    id: 'ia',
    label: 'IA jurídica',
    icon: 'sparkles',
    title: 'IA jurídica',
    items: [
        { label: 'Assistente', href: '/erp/juridico/agentes', icon: 'sparkles', permission: 'agentes.usar' },
        {
            label: legalAuthoritiesText.navLabel,
            href: '/erp/juridico/autoridades',
            icon: 'book',
            permission: 'law.cases.view',
        },
        {
            label: legislationText.navLabel,
            href: '/erp/juridico/legislacao',
            icon: 'scroll',
            permission: 'law.cases.view',
        },
        { label: memoryPtBR.pageTitle, href: '/erp/juridico/memoria', icon: 'layers', permission: 'law.memory.view' },
        {
            label: 'Calculadoras Jurídicas',
            href: '/erp/juridico/calculadoras',
            icon: 'calculator',
            permission: 'calculadoras.usar',
        },
        {
            label: 'Analytics & Jurimetria',
            href: '/erp/juridico/jurimetria',
            icon: 'chart',
            permission: 'jurimetria.ver',
        },
    ],
};

const CLIENTS: NavSection = {
    id: 'clientes',
    label: 'Clientes',
    icon: 'users',
    title: 'Clientes',
    items: [
        { label: funnelText.title, href: '/erp/crm/funil', icon: 'funnel', permission: 'crm.contacts.view' },
        { label: crm.contacts, href: '/erp/crm/contacts', icon: 'users', permission: 'crm.contacts.view' },
        {
            label: followUpText.title,
            href: '/erp/crm/follow-ups',
            icon: 'repeat',
            permission: 'crm.contacts.view',
            requiresFollowUpEligibility: true,
        },
        { label: 'Entradas', href: '/erp/crm/captura', icon: 'download', permission: 'crm.contacts.view' },
        { label: whatsappText.inboxTitle, href: '/erp/crm/whatsapp', icon: 'message', permission: 'whatsapp.gerir' },
        { label: crm.triage, href: '/erp/crm/triagem', icon: 'checklist', permission: 'crm.contacts.manage' },
        {
            label: 'Gestão do CRM',
            icon: 'settings',
            children: [
                { label: checklistText.templates, href: '/erp/crm/checklist-templates', administratorOnly: true },
                { label: retentionText.records, href: '/erp/crm/registros-de-conflito', administratorOnly: true },
                // The seeded profiles with this permission are those that may clear a conflict.
                { label: frequentText.title, href: '/erp/crm/partes-frequentes', permission: 'crm.funnel.manage' },
                { label: reportText.title, href: '/erp/crm/relatorios', administratorOnly: true },
            ],
        },
    ],
};

const FINANCE: NavSection = {
    id: 'financeiro',
    label: financeText.title,
    icon: 'wallet',
    title: financeText.title,
    items: [
        { label: 'Visão geral', href: '/erp/financeiro', icon: 'wallet', permission: 'finance.view' },
        {
            label: 'Contas a pagar e receber',
            href: '/erp/financeiro/titulos',
            icon: 'file',
            permission: 'finance.view',
        },
        {
            label: 'Despesas de processos',
            href: '/erp/financeiro/despesas',
            icon: 'receipt',
            permission: 'finance.view',
        },
        {
            label: 'Faturamento',
            icon: 'receipt',
            children: [
                { label: invoicingText.title, href: '/erp/financeiro/faturamento', permission: 'finance.view' },
                { label: 'Faturamento por processo', href: '/erp/juridico/faturamento', permission: 'finance.view' },
                {
                    label: 'Honorários de sucumbência',
                    href: '/erp/financeiro/honorarios-sucumbencia',
                    permission: 'finance.view',
                },
                { label: collectionText.aging, href: '/erp/financeiro/inadimplencia', permission: 'finance.view' },
            ],
        },
        {
            label: 'Caixa',
            icon: 'landmark',
            children: [
                { label: collectionText.cashFlow, href: '/erp/financeiro/fluxo-de-caixa', permission: 'finance.view' },
                { label: 'Conciliação bancária', href: '/erp/financeiro/conciliacao', permission: 'finance.view' },
                { label: 'Orçamento e realizado', href: '/erp/financeiro/orcamento', permission: 'finance.view' },
                {
                    label: 'Valores de terceiros',
                    href: '/erp/financeiro/valores-de-terceiros',
                    permission: 'finance.view',
                },
                { label: 'Finanças', href: '/erp/adm/financas', permission: 'finance.view' },
            ],
        },
        {
            label: 'Contabilidade',
            icon: 'book',
            children: [
                {
                    label: 'Livros e relatórios',
                    href: '/erp/financeiro/livros-e-relatorios',
                    permission: 'finance.view',
                },
                { label: closingText.title, href: CLOSING_PAGE, permission: 'finance.view' },
                { label: 'Exportação contábil', href: '/erp/financeiro/exportacao', administratorOnly: true },
                { label: impostosPtBR.pageTitle, href: '/erp/adm/impostos', permission: 'impostos.ver' },
                {
                    label: impostosPtBR.configTitle,
                    href: TAX_SETTINGS,
                    permission: ['impostos.gerir', 'finance.manage'],
                },
                { label: collectionText.indices, href: '/erp/financeiro/indices', permission: 'finance.view' },
                { label: 'Retenção documental', href: '/erp/financeiro/retencao', permission: 'finance.view' },
            ],
        },
        { label: 'Relatórios', href: '/erp/relatorios', icon: 'chart', permission: 'relatorios.ver' },
    ],
};

const ADMIN: NavSection = {
    id: 'administracao',
    label: 'Administração',
    icon: 'settings',
    title: 'Administração',
    items: [
        {
            label: 'Usuários & Perfis',
            href: '/adm/users',
            icon: 'users',
            permission: ['adm.users.manage', 'equipe.gerir'],
        },
        {
            label: 'LGPD',
            icon: 'shield',
            children: [
                { label: 'Solicitações LGPD', href: '/adm/lgpd', permission: 'lgpd.gerir' },
                { label: 'Governança LGPD', href: '/adm/lgpd/governanca', permission: 'lgpd.gerir' },
                { label: 'Incidentes de segurança', href: '/adm/incidentes', permission: 'lgpd.gerir' },
            ],
        },
        {
            label: 'Segurança',
            icon: 'lock',
            children: [
                { label: 'Política de segurança', href: '/adm/seguranca', administratorOnly: true },
                { label: 'Postura de segurança', href: '/adm/seguranca/postura', administratorOnly: true },
                { label: 'Acesso emergencial', href: '/adm/acesso-emergencial' },
            ],
        },
        {
            label: 'Integrações',
            icon: 'plug',
            children: [
                // Any active member manages their own tokens; the page shows webhooks only to administrators (#221).
                { label: publicApiText.navLabel, href: '/adm/api' },
                { label: whatsappText.admTitle, href: '/adm/whatsapp', administratorOnly: true },
            ],
        },
    ],
};

export const NAV_SECTIONS: NavSection[] = [MAIN, LAW, AI, CLIENTS, FINANCE, ADMIN];

/** The personal account page, reached from the sidebar account menu (not a section link). */
export const ACCOUNT_PATH = '/seguranca/2fa';

export type SiteIdentityChecklist = {
    missing: Array<keyof typeof siteIdentityText.missing>;
    /** Off, nobody waits for the forms of the website, so nothing is missing yet. */
    website_enabled?: boolean;
};
export const SITE_IDENTITY_PATH = '/adm/site-identity';

export type NavAuth = {
    permissions?: string[];
    can_receive_follow_ups?: boolean;
    is_administrator?: boolean;
};

/** The same rule the server enforces: a link is shown only when the user may open it. */
export function canSeeNavItem(item: NavItem, auth: NavAuth | undefined): boolean {
    const permissions = auth?.permissions ?? [];
    const needed = item.permission ? [item.permission].flat() : [];
    return (
        (needed.length === 0 || needed.some((permission) => permissions.includes(permission))) &&
        (!item.administratorOnly || Boolean(auth?.is_administrator)) &&
        (!item.requiresFollowUpEligibility || Boolean(auth?.can_receive_follow_ups))
    );
}

/** The "Novo" menu: the new-record forms, each with the permission that the server asks for to save it. */
export const QUICK_LINKS = [
    { label: 'Processo', href: '/erp/juridico/processos/novo', permission: 'law.cases.manage' },
    { label: 'Contato', href: '/erp/crm/triagem', permission: 'crm.contacts.manage' },
];

export function availableQuickLinks(auth: NavAuth | undefined) {
    return QUICK_LINKS.filter((link) => canSeeNavItem(link, auth));
}

/** Keeps the links the user may open; a group survives only with at least one visible child. */
function filterItems(items: NavItem[], auth: NavAuth | undefined): NavItem[] {
    return items.flatMap((item) => {
        if (!item.children) return canSeeNavItem(item, auth) ? [item] : [];
        const children = filterItems(item.children, auth);
        return children.length > 0 ? [{ ...item, children }] : [];
    });
}

/**
 * Sections with only the links this user may open. The site-identity settings link is added to
 * Administração when the server shares the checklist; sections left empty are dropped.
 */
export function visibleNavSections(
    auth: NavAuth | undefined,
    siteIdentity: SiteIdentityChecklist | null | undefined,
): NavSection[] {
    return NAV_SECTIONS.map((section) => {
        const items = filterItems(section.items, auth);
        if (section.id === 'administracao' && siteIdentity) {
            items.push({ label: siteIdentityText.settings, href: SITE_IDENTITY_PATH, icon: 'globe' });
        }
        return { ...section, items };
    }).filter((section) => section.items.length > 0);
}

export type NavLink = NavItem & { href: string; group: string | undefined };

/** Every link of the items (groups flattened), with the group it sits in. */
export function flattenNavItems(items: NavItem[], group?: string): NavLink[] {
    return items.flatMap((item) => {
        if (item.children) return flattenNavItems(item.children, item.label);
        return item.href ? [{ ...item, href: item.href, group }] : [];
    });
}
