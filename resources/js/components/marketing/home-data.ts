/**
 * Copy and fictitious demo data of the home page (canvas Main.dc.html). Names, CNJ numbers,
 * dates and amounts are synthetic; the illustrations are labelled "dados fictícios".
 */
import type { PillTone } from './blocks';
import type { TabDef } from './tabs';

export type Deadline = { act: string; cnj: string; who: string; due: string; status: string; tone: PillTone };

export const HERO_DEADLINES: Deadline[] = [
    {
        act: 'Contestação',
        cnj: '0001234-56.2027.8.26.0100',
        who: 'MS',
        due: '30/03/2027',
        status: 'Em elaboração',
        tone: 'info',
    },
    {
        act: 'Réplica',
        cnj: '1009876-10.2026.8.26.0002',
        who: 'RP',
        due: '24/03/2027',
        status: 'Dupla checagem',
        tone: 'warn',
    },
    {
        act: 'Recurso ordinário',
        cnj: '1000987-22.2026.5.02.0011',
        who: 'AL',
        due: '22/03/2027',
        status: 'Fatal',
        tone: 'fatal',
    },
    {
        act: 'Perícia contábil',
        cnj: '5004321-10.2026.4.03.6100',
        who: 'MS',
        due: '19/03/2027',
        status: 'Agendada',
        tone: 'gold',
    },
    {
        act: 'Embargos de declaração',
        cnj: '0012345-67.2026.8.19.0001',
        who: 'CT',
        due: '16/03/2027',
        status: 'Protocolado',
        tone: 'ok',
    },
];

export const SIDEBAR_ITEMS = [
    'Painel',
    'Prazos',
    'Publicações',
    'Processos',
    'Agenda',
    'CRM',
    'Financeiro',
    'Cofre',
    'Agentes de IA',
];

export const HOME_TABS: TabDef[] = [
    {
        id: 'prazos',
        label: 'Prazos',
        text: 'Dias úteis com o calendário de cada tribunal. Nenhuma data é calculada por IA.',
    },
    { id: 'crm', label: 'CRM jurídico', text: 'Do primeiro contato pelo WhatsApp ao contrato assinado.' },
    { id: 'fin', label: 'Financeiro', text: 'Honorários, boleto e PIX com baixa automática e conciliação.' },
    { id: 'ia', label: 'Agentes de IA', text: 'Planos revisáveis, fontes citadas e aprovação humana.' },
];

export type CalendarCell = {
    day: number;
    count: string;
    kind: 'weekday' | 'weekend' | 'intimacao' | 'holiday' | 'due';
};

/** March 2027 starts on a Monday; the intimação is on the 8th and the 15th business day is the 30th. */
export function buildCalendar(): CalendarCell[] {
    const counted = [9, 10, 11, 12, 15, 16, 17, 18, 19, 22, 23, 24, 25, 29, 30];
    return Array.from({ length: 31 }, (_, index) => {
        const day = index + 1;
        const position = counted.indexOf(day);
        const count = position >= 0 ? `${position + 1}º` : '';
        if (day === 8) return { day, count, kind: 'intimacao' };
        if (day === 26) return { day, count, kind: 'holiday' };
        if (day === 30) return { day, count, kind: 'due' };
        return { day, count, kind: index % 7 >= 5 ? 'weekend' : 'weekday' };
    });
}

export const CALENDAR_LEGEND = [
    { swatch: 'intimacao', text: 'Intimação em 08/03' },
    { swatch: 'holiday', text: '26/03, Sexta-feira Santa: não conta' },
    { swatch: 'due', text: 'Vence em 30/03, 15º dia útil' },
] as const;

export const KANBAN = [
    {
        name: 'Novo contato',
        n: 6,
        cards: [
            { t: 'Revisional bancária', who: 'Carla M.', ch: 'WhatsApp', v: 'R$ 4.500' },
            { t: 'Guarda compartilhada', who: 'Paulo R.', ch: 'Site', v: 'A definir' },
        ],
    },
    {
        name: 'Qualificação',
        n: 4,
        cards: [
            { t: 'Rescisão indireta', who: 'Joana T.', ch: 'Chatbot', v: 'R$ 3.200' },
            { t: 'Usucapião', who: 'Família Lopes', ch: 'Indicação', v: 'R$ 9.000' },
        ],
    },
    {
        name: 'Proposta',
        n: 3,
        cards: [{ t: 'Inventário extrajudicial', who: 'Espólio de A. Souza', ch: 'Site', v: 'R$ 12.000' }],
    },
    {
        name: 'Contrato',
        n: 2,
        cards: [{ t: 'Consultoria trabalhista', who: 'Silva & Filhos Ltda.', ch: 'Portal', v: 'R$ 2.800/mês' }],
    },
];

export const CASH_BARS = [
    { m: 'out', received: 58, paid: 40 },
    { m: 'nov', received: 66, paid: 44 },
    { m: 'dez', received: 52, paid: 47 },
    { m: 'jan', received: 71, paid: 42 },
    { m: 'fev', received: 78, paid: 45 },
    { m: 'mar', received: 88, paid: 49 },
];

export const TITLES: { t: string; v: string; s: string; tone: PillTone }[] = [
    { t: 'Honorários contratuais, Silva & Filhos', v: 'R$ 4.800,00', s: 'Pago via PIX', tone: 'ok' },
    { t: 'Parcela 3 de 6, Espólio de A. Souza', v: 'R$ 2.000,00', s: 'Boleto emitido', tone: 'info' },
    { t: 'Reembolso de custas, Carla M.', v: 'R$ 312,40', s: 'Em aberto', tone: 'warn' },
];

export const AGENT_PLAN = [
    'Comparar cada cláusula com a biblioteca do escritório',
    'Apontar divergências de multa, foro e reajuste',
    'Salvar uma minuta no cofre como rascunho',
];

export const FLOW: { when: string; t: string; d: string; who: string; tone: PillTone; dot: string }[] = [
    {
        when: '08/03, 06h',
        t: 'Captura no DJEN',
        d: 'A intimação chega à fila de triagem do escritório.',
        who: 'Automático',
        tone: 'info',
        dot: 'bg-(--mk-link)',
    },
    {
        when: '08/03, 09h',
        t: 'Triagem',
        d: 'A controladoria confere o processo e define o ato.',
        who: 'Pessoa',
        tone: 'ink',
        dot: 'bg-(--mk-noite)',
    },
    {
        when: '08/03, 09h',
        t: 'Prazo calculado',
        d: '15 dias úteis com o calendário do TJSP: 30/03.',
        who: 'Regra fixa',
        tone: 'ink',
        dot: 'bg-(--mk-noite)',
    },
    {
        when: '12/03',
        t: 'Minuta com fontes',
        d: 'O agente propõe um plano e uma minuta citada.',
        who: 'IA, com aprovação',
        tone: 'gold',
        dot: 'bg-(--mk-lime)',
    },
    {
        when: '26/03',
        t: 'Dupla checagem',
        d: 'Uma segunda pessoa confere a peça e os anexos.',
        who: 'Pessoa',
        tone: 'ink',
        dot: 'bg-(--mk-noite)',
    },
    {
        when: '29/03',
        t: 'Protocolo e comprovante',
        d: 'Protocolo no PJe confirmado; o recibo vai para o cofre.',
        who: 'Pessoa',
        tone: 'ok',
        dot: 'bg-[#3f6212]',
    },
];

export const SECURITY_CARDS = [
    {
        t: 'Isolamento por escritório',
        d: 'Toda consulta é filtrada pelo escritório, com testes automatizados.',
        icon: 'M3 21h18M5 21V8l7-5 7 5v13M9 21v-6h6v6',
    },
    {
        t: 'Segredo de justiça',
        d: 'Dados criptografados, acesso restrito e registrado; nunca vão para a IA.',
        icon: 'M6 11V8a6 6 0 0 1 12 0v3M5 11h14v10H5zM12 15v2',
    },
    {
        t: 'Redação antes da IA',
        d: 'Identificadores pessoais são filtrados antes de qualquer envio.',
        icon: 'M4 6h16M4 12h10M4 18h7M17 15l4 4M21 15l-4 4',
    },
    {
        t: 'Registro de atividades',
        d: 'Ações relevantes ficam em um log somente de inclusão.',
        icon: 'M8 4h11v16H8zM5 7v13h11M11 9h5M11 13h5',
    },
];

export const PHOTO_CARDS = [
    {
        photo: 'gavel',
        alt: 'Martelo de juiz de madeira sobre fundo escuro',
        width: 1000,
        height: 553,
        kicker: 'Para o contencioso',
        title: 'Publicações, prazos e audiências sob controle',
        text: 'Captura do DJEN e dos DJEs, prazos em dias úteis e dupla checagem com comprovante de protocolo.',
    },
    {
        photo: 'meeting',
        alt: 'Equipe reunida em sala de reuniões com notebooks',
        width: 1000,
        height: 667,
        kicker: 'Para sócios e gestão',
        title: 'Do primeiro contato ao honorário recebido',
        text: 'CRM com funil e propostas, cobrança por boleto e PIX, conciliação, relatórios e jurimetria.',
    },
];
