import { supervisionText } from '../i18n/crm';
import { Head, Link, router, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';
import { checklistText, crm, followUpText, funnelText, reportText, retentionText } from '../i18n/crm';
import { ptBR } from '../i18n/pt-BR';
import { siteIdentityText } from '../i18n/siteIdentity';
import { financeText } from '../i18n/finance';
import { invoicingText } from '../i18n/invoicing';
import { collectionText } from '../i18n/finance-collection';
import { whatsappText } from '../i18n/whatsapp';
import { vaultPtBR } from '../i18n/vault';
import { documentTemplatesPtBR } from '../i18n/document-templates';
import { signaturesPtBR } from '../i18n/signatures';
import { impostosPtBR } from '../i18n/impostos';
import { memoryPtBR } from '../i18n/memory';
import { connectorsPtBR } from '../i18n/connectors';

interface NavSection {
    title: string;
    /** `permission`: show the link only to users whose profile has it (the server still checks every request). */
    items: {
        label: string;
        href: string;
        permission?: string;
        requiresFollowUpEligibility?: boolean;
        administratorOnly?: boolean;
    }[];
}

const NAV_SECTIONS: NavSection[] = [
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
            { label: whatsappText.admTitle, href: '/adm/whatsapp', administratorOnly: true },
            { label: 'Relatórios', href: '/erp/relatorios', permission: 'relatorios.ver' },
        ],
    },
];

type SiteIdentityChecklist = { missing: Array<keyof typeof siteIdentityText.missing> };
const siteIdentityPath = '/adm/site-identity';

interface ErpLayoutProps {
    firmName?: string;
    title: string;
    children: ReactNode;
    compact?: boolean;
}

export default function ErpLayout({ firmName = 'ActaZ', title, children, compact = false }: ErpLayoutProps) {
    const page = usePage<{
        supervisor_name?: string;
        auth?: {
            user?: { name: string; email: string };
            permissions?: string[];
            can_receive_follow_ups?: boolean;
            is_administrator?: boolean;
        };
        siteIdentity?: SiteIdentityChecklist | null;
    }>();
    const siteIdentity = page.props.siteIdentity;
    const user = page.props.auth?.user;
    const permissions = page.props.auth?.permissions ?? [];

    return (
        <div className="min-h-screen bg-slate-50 text-slate-900 flex">
            <Head>
                <meta name="robots" content="noindex, nofollow" />
            </Head>
            <aside
                className={`w-72 shrink-0 bg-slate-900 text-slate-100 flex-col border-r border-slate-800 print:hidden ${compact ? 'hidden md:flex' : 'flex'}`}
            >
                <div className="px-5 py-4 border-b border-slate-800">
                    <Link href="/erp" className="text-lg font-semibold tracking-tight text-white">
                        {ptBR.appName}
                    </Link>
                    <p className="text-xs text-slate-400 mt-1 truncate">{firmName}</p>
                </div>

                <nav aria-label="Navegação principal" className="flex-1 overflow-y-auto px-3 py-4 space-y-6">
                    {NAV_SECTIONS.map((section) => {
                        const visibleItems = section.items.filter(
                            (item) =>
                                (!item.permission || permissions.includes(item.permission)) &&
                                (!item.administratorOnly || page.props.auth?.is_administrator) &&
                                (!item.requiresFollowUpEligibility || page.props.auth?.can_receive_follow_ups),
                        );
                        const hasSiteIdentity = section.title === ptBR.areas.adm && siteIdentity;
                        if (visibleItems.length === 0 && !hasSiteIdentity) return null;
                        return (
                            <div key={section.title}>
                                <h2 className="px-3 text-xs font-semibold uppercase tracking-wider text-slate-400 mb-2">
                                    {section.title}
                                </h2>
                                <ul className="space-y-1">
                                    {visibleItems.map((item) => (
                                        <li key={item.href}>
                                            <Link
                                                href={item.href}
                                                className="block rounded-md px-3 py-1.5 text-sm text-slate-200 hover:bg-slate-800 hover:text-white transition-colors"
                                            >
                                                {item.label}
                                            </Link>
                                        </li>
                                    ))}
                                    {hasSiteIdentity && (
                                        <li>
                                            <Link
                                                href={siteIdentityPath}
                                                className="block rounded-md px-3 py-1.5 text-sm text-slate-200 hover:bg-slate-800 hover:text-white transition-colors"
                                            >
                                                {siteIdentityText.settings}
                                            </Link>
                                        </li>
                                    )}
                                </ul>
                            </div>
                        );
                    })}
                </nav>

                <div className="px-5 py-4 border-t border-slate-800 flex items-center justify-between gap-2 print:hidden">
                    <div className="min-w-0">
                        <p className="text-sm font-medium text-white truncate">{user?.name ?? 'Usuário'}</p>
                        <p className="text-xs text-slate-400 truncate">{user?.email ?? ''}</p>
                    </div>
                    <button
                        type="button"
                        onClick={() => router.post('/logout')}
                        className="text-xs px-2.5 py-1.5 rounded bg-slate-800 hover:bg-slate-700 text-slate-200"
                    >
                        {ptBR.auth.logout}
                    </button>
                </div>
            </aside>

            <main className="flex-1 min-w-0">
                <header className="bg-white border-b border-slate-200 px-8 py-5">
                    <h1 className="text-xl font-semibold text-slate-900">{title}</h1>
                    {compact && (
                        <Link href="/erp" className="text-sm underline md:hidden">
                            {ptBR.appName}
                        </Link>
                    )}
                </header>
                <div className={compact ? 'p-4 md:p-8' : 'p-8'}>
                    {siteIdentity && siteIdentity.missing.length > 0 && (
                        <section
                            aria-labelledby="site-intake-status"
                            className="mb-4 max-w-2xl rounded-lg border border-amber-300 bg-amber-50 p-4 text-sm text-amber-950"
                        >
                            <h2 id="site-intake-status" className="font-semibold">
                                {siteIdentityText.missingTitle}
                            </h2>
                            <ul className="my-2 list-disc pl-5">
                                {siteIdentity.missing.map((field) => (
                                    <li key={field}>{siteIdentityText.missing[field]}</li>
                                ))}
                            </ul>
                            {page.url !== siteIdentityPath && (
                                <Link href={siteIdentityPath} className="underline">
                                    {siteIdentityText.configure}
                                </Link>
                            )}
                        </section>
                    )}
                    {page.props.supervisor_name && (
                        <p className="mb-4 rounded-lg border border-blue-300 bg-blue-50 p-4 font-medium text-blue-950">
                            {supervisionText.notice(page.props.supervisor_name)}
                        </p>
                    )}
                    {children}
                </div>
            </main>
        </div>
    );
}
