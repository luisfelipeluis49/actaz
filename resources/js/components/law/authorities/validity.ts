import { legalAuthoritiesText as text } from '../../../i18n/legalAuthorities';
import type { BadgeTone } from '../../ui';

export type ValidityKey = 'vigente' | 'cancelada' | 'superada' | 'revogada' | 'parcialmente_revogada' | 'unverified';

export interface ResolvedValidity {
    key: ValidityKey;
    label: string;
    tone: BadgeTone;
}

/** Statuses that mean the authority or norm no longer applies (or only partly applies). */
const STATUS_BADGES = new Map<string, ResolvedValidity>([
    ['cancelada', { key: 'cancelada', label: text.validity.cancelada, tone: 'danger' }],
    ['superada', { key: 'superada', label: text.validity.superada, tone: 'danger' }],
    ['revogada', { key: 'revogada', label: text.validity.revogada, tone: 'danger' }],
    [
        'parcialmente_revogada',
        { key: 'parcialmente_revogada', label: text.validity.parcialmenteRevogada, tone: 'warning' },
    ],
]);

/**
 * The validity shown to the user. "Vigente" requires both the `vigente` status AND a recorded
 * verification time; anything else that is not cancelled/superseded/revoked reads "Não verificado".
 */
export function resolveValidity(
    status: string | null | undefined,
    checkedAt: string | null | undefined,
): ResolvedValidity {
    if (status === 'vigente' && Boolean(checkedAt)) {
        return { key: 'vigente', label: text.validity.vigente, tone: 'success' };
    }
    const known = status ? STATUS_BADGES.get(status) : undefined;
    if (known) return known;
    return {
        key: 'unverified',
        label: text.validity.unverified,
        tone: 'warning',
    };
}

/** Badge for STF/STJ authorities and federal norms (#216); same rules as `resolveValidity`. */
export const validityBadgeFor = resolveValidity;

/** Tone for a historical status recorded by a refresh (revision history), labelled by the server. */
export function statusTone(status: string): BadgeTone {
    if (status === 'vigente') return 'success';
    if (status === 'cancelada' || status === 'superada' || status === 'revogada') return 'danger';
    return 'warning';
}

/** The warning to show for an authority: the server's text, or a fallback when validity is unconfirmed. */
export function validityWarningFor(
    status: string | null | undefined,
    checkedAt: string | null | undefined,
    warning: string | null | undefined,
    fallback: string = text.unverifiedFallbackWarning,
): string | null {
    if (warning) return warning;
    return resolveValidity(status, checkedAt).key === 'vigente' ? null : fallback;
}

/** Only absolute `https://` URLs with a host are linked; everything else (javascript:, http:, relative) is dropped. */
export function safeHttpsUrl(url: string | null | undefined): string | null {
    if (!url) return null;
    // Whitespace and control characters are rejected outright (never trimmed): browsers strip them silently.
    // eslint-disable-next-line no-control-regex
    if (/[\u0000-\u0020\u007f-\u009f]/.test(url)) return null;
    if (!url.toLowerCase().startsWith('https://')) return null;
    try {
        const parsed = new URL(url);
        if (parsed.protocol !== 'https:' || parsed.hostname === '') return null;
        // Userinfo would let `https://trusted.example@evil.test` pass for a trusted host.
        if (parsed.username !== '' || parsed.password !== '') return null;
        return parsed.href;
    } catch {
        return null;
    }
}

/** First characters of a SHA-256 hex digest, for compact display. */
export function shortHash(hash: string | null | undefined, size = 12): string {
    if (!hash) return '—';
    return hash.length > size ? `${hash.slice(0, size)}…` : hash;
}

/** A trimmed one-paragraph preview of an enunciado. */
export function previewText(value: string, max = 280): string {
    const flat = value.replace(/\s+/g, ' ').trim();
    return flat.length > max ? `${flat.slice(0, max - 1).trimEnd()}…` : flat;
}
