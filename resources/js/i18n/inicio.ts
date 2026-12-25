import type { AgendaSpan, HomeAgendaItem, HomeDeadline, Today } from '../components/dashboard/types';

/** Noon, so that no time zone moves a civil date to the day before. */
const civil = (day: string) => new Date(`${day}T12:00:00`);
const format = (day: string, options: Intl.DateTimeFormatOptions) =>
    new Intl.DateTimeFormat('pt-BR', options).format(civil(day));

/** "Segunda-feira, 21 de dezembro" */
export function longDay(day: string): string {
    const text = format(day, { weekday: 'long', day: 'numeric', month: 'long' });
    return text.charAt(0).toUpperCase() + text.slice(1);
}

/** "23/12" */
export const dayMonth = (day: string) => format(day, { day: '2-digit', month: '2-digit' });

/** "qua., 23/12" */
export const weekdayAndDate = (day: string) => `${format(day, { weekday: 'short' })}, ${dayMonth(day)}`;

/** "Q": the letter under a day's bar. */
export const weekdayLetter = (day: string) => format(day, { weekday: 'narrow' });

/** "R$ 184,3 mil": enough for a tile; the finance screens have the cents. Below a thousand it has them too. */
export const shortMoney = (cents: number) =>
    new Intl.NumberFormat('pt-BR', {
        style: 'currency',
        currency: 'BRL',
        ...(Math.abs(cents) >= 100_000 && { notation: 'compact', maximumFractionDigits: 1 }),
    }).format(cents / 100);

/** "31h20" */
export const hours = (minutes: number) => `${Math.floor(minutes / 60)}h${String(minutes % 60).padStart(2, '0')}`;

/** "14h50", or "8h" on the hour: small enough to stand over a bar. */
export const shortHours = (minutes: number) => hours(minutes).replace(/h00$/, 'h');

const plural = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

export const greeting = ({ period, first_name }: Pick<Today, 'period' | 'first_name'>) => {
    const words = { manha: 'Bom dia', tarde: 'Boa tarde', noite: 'Boa noite' }[period];
    return first_name ? `${words}, ${first_name}` : words;
};

export const dateLine = ({ date, recess }: Pick<Today, 'date' | 'recess'>) =>
    recess ? `${longDay(date)} · prazos processuais suspensos até 20 de janeiro (CPC, art. 220)` : longDay(date);

/** What the badge of a deadline says, counted in calendar days. */
export function deadlineBadge({ state, days_left, internal_date }: HomeDeadline, today: string): string {
    if (state === 'overdue') return days_left === -1 ? 'Venceu ontem' : `Venceu há ${-days_left} dias`;
    if (state === 'fatal') return 'Vence hoje';
    if (state === 'warning') return days_left === 1 ? 'Fatal amanhã' : `Fatal em ${days_left} dias`;
    if (internal_date < today) return 'Interno vencido';
    if (internal_date === today) return 'Interno hoje';
    return 'No prazo';
}

const SPANS: Record<AgendaSpan, { label: string; title: string; empty: string }> = {
    hoje: { label: 'Hoje', title: 'Agenda de hoje', empty: 'Nada na sua agenda hoje.' },
    semana: { label: 'Semana', title: 'Agenda dos próximos 7 dias', empty: 'Nada na sua agenda nos próximos 7 dias.' },
    mes: { label: 'Mês', title: 'Agenda dos próximos 30 dias', empty: 'Nada na sua agenda nos próximos 30 dias.' },
};

/** The number of the tile leaves the late money out, so the hint says how much that is. */
function receivablesHint(count: number, lateCents: number): string {
    if (lateCents > 0) return `Além de ${shortMoney(lateCents)} em atraso`;
    return count === 0 ? 'Nada a vencer nem em atraso' : `Em ${plural(count, 'título', 'títulos')}, nada em atraso`;
}

export const inicioText = {
    kpis: {
        label: 'Indicadores',
        fatal: 'Prazos fatais · 7 dias',
        overdue: (count: number) => `Além de ${plural(count, 'já vencido', 'já vencidos')}`,
        nextFatal: (day: string) => `O próximo é em ${dayMonth(day)}`,
        noDeadlines: 'Nenhum prazo em aberto',
        deadlines: (count: number) => plural(count, 'prazo', 'prazos'),
        publications: 'Intimações não lidas',
        recentPublications: (count: number) =>
            count === 0 ? 'Nenhuma nos últimos 7 dias' : `${count} nos últimos 7 dias`,
        allRead: 'Tudo lido',
        publicationsOf: (count: number) => plural(count, 'intimação', 'intimações'),
        hours: 'Horas na semana',
        hoursToday: (minutes: number) => (minutes === 0 ? 'Nada lançado hoje' : `${hours(minutes)} hoje`),
        receivables: 'A receber · 30 dias',
        late: (cents: number) => `${shortMoney(cents)} em atraso`,
        due: (count: number) => `${plural(count, 'título', 'títulos')} a vencer`,
        receivablesHint,
        reviews: 'Prazos para revisar',
        reviewsHint: 'A publicação de origem mudou',
        stalled: 'Processos parados',
        stalledHint: 'Sem movimentação além do limite',
    },
    deadlines: {
        title: 'Próximos prazos',
        all: 'Ver todos',
        empty: 'Nenhum prazo em aberto.',
        create: 'Novo prazo',
        sealed: 'Segredo de justiça',
        needsAssignee: 'Precisa de responsável',
        waiting: (count: number) =>
            count === 1
                ? '1 prazo em aberto precisa de responsável'
                : `${count} prazos em aberto precisam de responsável`,
    },
    publications: {
        title: 'Intimações',
        all: 'Ver todas',
        empty: 'Nenhuma intimação para triar.',
        unknownKind: 'Publicação',
        unread: 'Não lida',
        available: 'Disponibilizada em',
    },
    assistant: {
        title: 'Assistente jurídico',
        intro: 'Resume intimações, explica decisões e prepara minutas. Toda resposta cita a fonte, e nada sai do escritório sem a sua aprovação.',
        field: 'Pedido ao assistente',
        placeholder: 'Resuma as intimações de hoje…',
        send: 'Enviar ao assistente',
        suggestions: ['O que vence esta semana?', 'Resuma as intimações novas'],
    },
    agenda: {
        spans: SPANS,
        spanLabel: 'Período da agenda',
        all: 'Minha agenda',
        done: 'Concluído',
        until: (time: string) => `até ${time}`,
        /** The titles of the other kinds already say what they are. */
        kinds: { task: 'Tarefa', appointment: 'Compromisso' } as Partial<Record<HomeAgendaItem['kind'], string>>,
        more: (count: number) => `Mais ${count} na agenda`,
    },
    reviews: {
        title: 'Prazos para revisar',
        intro: 'A publicação de origem destes prazos sob sua responsabilidade foi cancelada ou alterada.',
        all: 'Ver em Prazos',
        kinds: { cancelled: 'Publicação cancelada', changed: 'Publicação alterada' },
    },
    firstSteps: {
        title: 'Primeiros passos',
        progress: (done: number, total: number) => `${done} de ${total} concluídos`,
        hide: 'Ocultar',
        done: 'Concluído',
        steps: {
            team: {
                title: 'Convide a equipe',
                body: 'Cada pessoa entra com o próprio acesso e vê só o que o perfil permite.',
                href: '/adm/users',
            },
            oab: {
                title: 'Cadastre os números da OAB',
                body: 'Sem a inscrição, as intimações dos advogados não são encontradas no DJEN.',
                href: '/adm/users',
            },
            client: {
                title: 'Cadastre o primeiro cliente',
                body: 'Comece pela triagem: ela registra o contato e o consentimento.',
                href: '/erp/crm/triagem',
            },
            case: {
                title: 'Cadastre o primeiro processo',
                body: 'Prazos, documentos e publicações ficam ligados a ele.',
                href: '/erp/juridico/processos/novo',
            },
            rates: {
                title: 'Defina valores por hora',
                body: 'As horas lançadas passam a ter valor para o faturamento.',
                href: '/erp/horas/tarifas',
            },
            two_factor: {
                title: 'Ative a verificação em duas etapas',
                body: 'Guarde os códigos de recuperação fora do computador: sem eles, perder o celular bloqueia a conta.',
                href: '/seguranca/2fa',
            },
        },
    },
    nothing: {
        title: 'Ainda não há nada para mostrar aqui',
        body: 'Seu perfil não tem acesso aos módulos que aparecem nesta página. Fale com quem administra o sistema no escritório.',
    },
};
