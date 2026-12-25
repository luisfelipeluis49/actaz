import type { BadgeTone } from '../components/ui';

/** One in-app notification as shared by the backend (#101). Timestamps are RFC 3339 text. */
export type InAppNotification = {
    id: number;
    firm_id: number;
    user_id: number;
    kind: string;
    title: string;
    body: string | null;
    link_url: string | null;
    read_at: string | number | null;
    created_at: string | number;
};

export const notificationKindLabels: Record<string, string> = {
    publication_review: 'Revisão de publicação',
    stagnation_alert: 'Processo parado',
    deadline_assigned: 'Prazo atribuído',
    work_handed_over: 'Trabalho transferido',
    hidden_work_left: 'Trabalho sem responsável',
    deadline_needs_assignee: 'Prazo sem responsável',
    deadline_changed: 'Prazo alterado',
    deadline_cancelled: 'Prazo cancelado',
    deadline_portal_kept: 'Ciência no portal',
    deadline_filed: 'Prazo protocolado',
    deadline_returned: 'Prazo devolvido',
    deadline_soft_reminder: 'Prazo interno',
    deadline_fatal_reminder: 'Prazo fatal',
    calendar_proposal: 'Calendário forense',
    hearing_reminder: 'Audiência',
    examination_reminder: 'Perícia',
    client_upload: 'Documento do cliente',
    lgpd_request: 'Pedido LGPD',
    website_contact: 'Contato do site',
    whatsapp_waiting: 'WhatsApp aguarda resposta',
};

const KIND_TONES: Record<string, BadgeTone> = {
    deadline_fatal_reminder: 'danger',
    deadline_returned: 'warning',
    deadline_needs_assignee: 'warning',
    stagnation_alert: 'warning',
    deadline_soft_reminder: 'info',
    hearing_reminder: 'gold',
    examination_reminder: 'gold',
    whatsapp_waiting: 'warning',
};

export function notificationKindLabel(kind: string): string {
    return notificationKindLabels[kind] ?? 'Aviso';
}

export function notificationKindTone(kind: string): BadgeTone {
    return KIND_TONES[kind] ?? 'neutral';
}

/** Mail-outbox categories (src/services/mail_outbox). */
export const outboxCategoryLabels: Record<string, string> = {
    notification: 'Notificação',
    notification_digest: 'Resumo diário',
    portal_login: 'Acesso ao portal',
    portal_document_request: 'Solicitação de documento',
    portal_invitation: 'Convite para o portal',
    scheduled_report: 'Relatório agendado',
    password_reset: 'Redefinição de senha',
    password_changed: 'Aviso de senha alterada',
};

export const outboxStatusLabels: Record<string, { label: string; tone: BadgeTone }> = {
    failed: { label: 'Falhou', tone: 'danger' },
    pending: { label: 'Nova tentativa', tone: 'warning' },
    processing: { label: 'Enviando', tone: 'info' },
    sent: { label: 'Enviado', tone: 'success' },
};

export function outboxStatus(status: string): { label: string; tone: BadgeTone } {
    return outboxStatusLabels[status] ?? { label: status, tone: 'neutral' };
}

/** "Notificações", "Notificações (1 não lida)" or "Notificações (3 não lidas)". */
export function unreadLabel(count: number): string {
    if (count <= 0) return 'Notificações';
    return `Notificações (${count} ${count === 1 ? 'não lida' : 'não lidas'})`;
}

/** "1 não lida", "3 não lidas" or "Nenhuma não lida". */
export function unreadCountText(count: number): string {
    if (count <= 0) return 'Nenhuma não lida';
    return count === 1 ? '1 não lida' : `${count} não lidas`;
}

/** Badge text with a cap so the bell never grows: 1…99, then "99+". */
export function badgeCount(count: number): string {
    return count > 99 ? '99+' : String(count);
}

const ALLOWED_LINK_PREFIX = /^\/(erp|adm)(\/|\?|#|$)/;
const ENCODED_CTRL = /%0[9aAdD]/;

function hasUnsafeLinkChar(url: string): boolean {
    if (ENCODED_CTRL.test(url)) return true;
    for (let i = 0; i < url.length; i += 1) {
        const code = url.charCodeAt(i);
        if (code <= 0x20 || code === 0x7f || code === 0x5c) return true;
    }
    return false;
}

/** Only same-origin ERP/ADM app paths become links: "/erp/…" yes; control chars, "//host", "javascript:", "https://…" no. */
export function safeLink(url: string | null | undefined): string | null {
    if (!url || !url.startsWith('/') || url.startsWith('//') || hasUnsafeLinkChar(url)) return null;
    try {
        const parsed = new URL(url, 'http://actaz.local');
        if (parsed.origin !== 'http://actaz.local' || !ALLOWED_LINK_PREFIX.test(parsed.pathname)) return null;
    } catch {
        return null;
    }
    return url;
}

/** Accepts RFC 3339 text or epoch seconds/milliseconds. */
export function toDate(value: string | number | null | undefined): Date | null {
    if (value === null || value === undefined || value === '') return null;
    const date = typeof value === 'number' ? new Date(value < 1e12 ? value * 1000 : value) : new Date(value);
    return Number.isNaN(date.getTime()) ? null : date;
}

const DATE_TIME = new Intl.DateTimeFormat('pt-BR', {
    timeZone: 'America/Sao_Paulo',
    day: '2-digit',
    month: '2-digit',
    year: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
});

/** "19/12/2026 14:41" in America/Sao_Paulo. */
export function formatDateTimeBR(value: string | number | null | undefined): string {
    const date = toDate(value);
    return date ? DATE_TIME.format(date).replace(',', '') : '—';
}

/** "agora", "há 5 min", "há 3 h", "há 2 dias"; older than a week falls back to the full date. */
export function relativeTimeBR(value: string | number | null | undefined, now: Date = new Date()): string {
    const date = toDate(value);
    if (!date) return '—';
    const minutes = Math.floor((now.getTime() - date.getTime()) / 60000);
    if (minutes < 1) return 'agora';
    if (minutes < 60) return `há ${minutes} min`;
    const hours = Math.floor(minutes / 60);
    if (hours < 24) return `há ${hours} h`;
    const days = Math.floor(hours / 24);
    if (days < 7) return days === 1 ? 'há 1 dia' : `há ${days} dias`;
    return formatDateTimeBR(value);
}

export const markReadUrl = (id: number) => `/erp/notificacoes/${id}/ler`;
export const MARK_ALL_URL = '/erp/notificacoes/ler-todas';
export const PREFERENCES_URL = '/erp/notificacoes/preferencias';
export const INBOX_URL = '/erp/notificacoes';
