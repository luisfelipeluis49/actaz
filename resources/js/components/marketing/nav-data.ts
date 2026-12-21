/**
 * Navigation of the marketing site (canvas Header.dc.html / Footer.dc.html). Every `href` is a
 * real route or an anchor that exists on that page: tests/marketing-site.test.mjs verifies it.
 */
export type NavLinkItem = { label: string; description: string; href: string; isNew?: boolean };
export type NavColumn = { heading: string; links: NavLinkItem[] };
export type NavItem = { id: string; label: string; href?: string; columns?: NavColumn[] };

const P = '/produtos';
const S = '/solucoes';

const link = (label: string, description: string, href: string, isNew?: boolean): NavLinkItem => ({
    label,
    description,
    href,
    ...(isNew ? { isNew } : {}),
});

const PRODUTOS: NavColumn[] = [
    {
        heading: 'Plataforma',
        links: [
            link('Visão geral', 'Tudo o que o ActaZ reúne', P),
            link('Agentes de IA', 'Planos revisáveis e fontes citadas', `${P}#agentes`),
            link('Cofre', 'Documentos criptografados e versionados', `${P}#cofre`),
            link('Memória do escritório', 'Busca nos seus próprios documentos', `${P}#agentes`),
            link('Peticionamento assistido', 'PJe com confirmação a cada ato', `${P}#peticionamento`, true),
        ],
    },
    {
        heading: 'Módulos',
        links: [
            link('Jurídico', 'Prazos, publicações e processos', `${P}#juridico`),
            link('CRM jurídico', 'Do primeiro contato ao contrato', `${P}#crm`),
            link('Financeiro', 'Honorários, boleto, PIX e conciliação', `${P}#financeiro`),
            link('Administrativo', 'Acessos, LGPD e auditoria', '/seguranca'),
            link('Portal do cliente', 'Andamentos em linguagem simples', `${P}#portal`),
        ],
    },
    {
        heading: 'Conectar',
        links: [
            link('WhatsApp', 'Atendimento com assistente de IA', `${P}#integracoes`),
            link('Assinatura eletrônica', 'ICP-Brasil e assinatura hospedada', `${P}#integracoes`),
            link('Andamentos processuais', 'Movimentações dos seus processos', `${P}#integracoes`),
            link('Microsoft 365 e DMS', 'Arquivos externos para os agentes', `${P}#integracoes`),
        ],
    },
];

const SOLUCOES: NavColumn[] = [
    {
        heading: 'Por porte',
        links: [
            link('Advocacia autônoma', 'Prazos e clientes sem planilhas', `${S}#porte`),
            link('Escritórios em crescimento', 'CRM, equipe e financeiro integrados', `${S}#porte`),
            link('Escritórios estruturados', 'Permissões, auditoria e relatórios', `${S}#porte`),
        ],
    },
    {
        heading: 'Por área de atuação',
        links: [
            link('Contencioso cível', 'Publicações, prazos e audiências', `${S}#areas`),
            link('Trabalhista', 'Cálculos e prazos da Justiça do Trabalho', `${S}#areas`),
            link('Tributário', 'Legislação federal versionada', `${S}#areas`),
            link('Contratos e empresarial', 'Cláusulas, modelos e assinatura', `${S}#areas`),
        ],
    },
    {
        heading: 'Por equipe',
        links: [
            link('Sócios e gestão', 'Relatórios e jurimetria', `${S}#equipes`),
            link('Controladoria jurídica', 'Triagem, prazos e dupla checagem', `${S}#equipes`),
            link('Financeiro', 'Cobrança, conciliação e impostos', `${S}#equipes`),
            link('Atendimento', 'Funil, propostas e follow-ups', `${S}#equipes`),
        ],
    },
];

const RECURSOS: NavColumn[] = [
    {
        heading: 'Aprender',
        links: [
            link('Artigos e guias', 'LGPD, prazos e sigilo na prática (em breve)', '/recursos#artigos'),
            link('Segurança e LGPD', 'Como os dados são protegidos hoje', '/seguranca'),
        ],
    },
    {
        heading: 'Suporte',
        links: [
            link('Fale com a equipe', 'Dúvidas sobre o sistema', '/contato'),
            link('Solicitar demonstração', 'Apresentação com dados fictícios', '/contato'),
        ],
    },
];

const EMPRESA: NavColumn[] = [
    {
        heading: 'ActaZ',
        links: [
            link('Sobre', 'Por que construímos o ActaZ', '/empresa'),
            link('Carreiras', 'Trabalhe conosco', '/empresa#carreiras'),
            link('Imprensa', 'Contato para a imprensa', '/empresa#imprensa'),
            link('Contato', 'Fale com a nossa equipe', '/contato'),
        ],
    },
];

export const NAV_ITEMS: NavItem[] = [
    { id: 'produtos', label: 'Produtos', columns: PRODUTOS },
    { id: 'solucoes', label: 'Soluções', columns: SOLUCOES },
    { id: 'clientes', label: 'Clientes', href: '/clientes' },
    { id: 'seguranca', label: 'Segurança', href: '/seguranca' },
    { id: 'recursos', label: 'Recursos', columns: RECURSOS },
    { id: 'empresa', label: 'Empresa', columns: EMPRESA },
];

export type FooterGroup = { heading: string; links: { label: string; href: string }[] };

export const FOOTER_GROUPS: FooterGroup[] = [
    {
        heading: 'Produtos',
        links: [
            { label: 'Visão geral', href: P },
            { label: 'Agentes de IA', href: `${P}#agentes` },
            { label: 'Cofre', href: `${P}#cofre` },
            { label: 'Peticionamento', href: `${P}#peticionamento` },
            { label: 'Portal do cliente', href: `${P}#portal` },
        ],
    },
    {
        heading: 'Soluções',
        links: [
            { label: 'Contencioso', href: `${S}#areas` },
            { label: 'Trabalhista', href: `${S}#areas` },
            { label: 'Contratos', href: `${S}#areas` },
            { label: 'Gestão do escritório', href: `${S}#equipes` },
        ],
    },
    {
        heading: 'Empresa',
        links: [
            { label: 'Clientes', href: '/clientes' },
            { label: 'Segurança', href: '/seguranca' },
            { label: 'Sobre', href: '/empresa' },
            { label: 'Carreiras', href: '/empresa#carreiras' },
            { label: 'Contato', href: '/contato' },
        ],
    },
    {
        heading: 'Recursos',
        links: [
            { label: 'Blog', href: '/recursos#artigos' },
            { label: 'Central de ajuda', href: '/recursos#ajuda' },
            { label: 'Privacidade', href: '/seguranca' },
        ],
    },
];

/** True when the top-level menu entry `itemId` owns the page at `url` (Contato has no entry). */
export function isActiveItem(itemId: string, url: string): boolean {
    const path = url.split(/[?#]/)[0] || '/';
    return path === `/${itemId}` || path.startsWith(`/${itemId}/`);
}
