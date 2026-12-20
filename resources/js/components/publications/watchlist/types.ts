// Shared types and helpers for the DJEN name/term watchlist page (#217).

export interface WatchlistRow {
    id: number;
    kind: string;
    contact_id: number | null;
    contact_name: string | null;
    term: string;
    purpose_note: string | null;
    active: boolean;
    pending_hits_count: number;
    created_at: string;
}

export interface WatchlistHit {
    id: number;
    watchlist_id: number;
    watchlist_kind: string;
    contact_id: number | null;
    contact_name: string | null;
    legal_case_id: number | null;
    case_title: string | null;
    source: string;
    source_id: string;
    tribunal: string | null;
    case_number: string | null;
    availability_date: string;
    matched_term: string;
    excerpt: string;
    source_url: string | null;
    status: string;
    homonym_warning: boolean;
    homonym_confirmed: boolean;
    reviewed_by_name: string | null;
    reviewed_at: string | null;
    expires_at: string;
    revision: number;
}

export interface ContactOption {
    id: number;
    name: string;
    contact_type: string;
}

export interface CaseOption {
    id: number;
    title: string;
    case_number: string | null;
}

export interface StatusCount {
    key: string;
    count: number;
}

/** Only absolute http(s) URLs become links; anything else (javascript:, data:, relative) is dropped. */
export function safeExternalUrl(url: string | null | undefined): string | null {
    if (!url || !/^https?:\/\//i.test(url)) return null;
    try {
        const parsed = new URL(url);
        return parsed.protocol === 'http:' || parsed.protocol === 'https:' ? parsed.href : null;
    } catch {
        return null;
    }
}

/** Formats an RFC 3339 timestamp as `dd/MM/yyyy` in America/Sao_Paulo. */
export function formatTimestampDateBR(value: string | null | undefined): string {
    if (!value) return '—';
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return value;
    return new Intl.DateTimeFormat('pt-BR', {
        timeZone: 'America/Sao_Paulo',
    }).format(date);
}

const GENERIC_MESSAGES = new Set([
    'Unprocessable Entity',
    'Unprocessable Content',
    'Conflict',
    'Not Found',
    'Forbidden',
    'Server Error',
]);

function messageFrom(data: unknown): unknown {
    if (typeof data === 'string') {
        try {
            return messageFrom(JSON.parse(data));
        } catch {
            return null;
        }
    }
    if (typeof data !== 'object' || data === null) return null;
    const record = data as {
        message?: unknown;
        props?: { error?: { message?: unknown } };
    };
    return record.props?.error?.message ?? record.message ?? null;
}

/** The server's pt-BR message from an `abort_with` response (Inertia Error page or JSON), else the fallback. */
export function httpErrorMessage(response: { status: number; data?: unknown }, fallback: string): string {
    if (response.status >= 500) return fallback;
    const message = messageFrom(response.data);
    if (typeof message !== 'string' || message.trim() === '' || GENERIC_MESSAGES.has(message)) return fallback;
    return message;
}

/** First message among the given error keys, then any other error. */
export function firstError(errors: Record<string, string | undefined>, skip: string[] = []): string | undefined {
    return Object.entries(errors).find(([key, message]) => message && !skip.includes(key))?.[1];
}
