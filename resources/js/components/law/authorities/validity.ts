import { legalAuthoritiesText as text } from '../../../i18n/legalAuthorities';
import type { BadgeTone } from '../../ui';

export type ValidityKey = 'vigente' | 'cancelada' | 'superada' | 'unverified';

export interface ResolvedValidity {
    key: ValidityKey;
    label: string;
    tone: BadgeTone;
}

/**
 * The validity shown to the user. "Vigente" requires both the `vigente` status AND a recorded
 * verification time; anything else that is not cancelled/superseded reads "Não verificado".
 */
export function resolveValidity(
    status: string | null | undefined,
    checkedAt: string | null | undefined,
): ResolvedValidity {
    if (status === 'vigente' && Boolean(checkedAt)) {
        return { key: 'vigente', label: text.validity.vigente, tone: 'success' };
    }
    if (status === 'cancelada') {
        return { key: 'cancelada', label: text.validity.cancelada, tone: 'danger' };
    }
    if (status === 'superada') {
        return { key: 'superada', label: text.validity.superada, tone: 'danger' };
    }
    return {
        key: 'unverified',
        label: text.validity.unverified,
        tone: 'warning',
    };
}

/** Tone for a historical status recorded by a refresh (revision history), labelled by the server. */
export function statusTone(status: string): BadgeTone {
    if (status === 'vigente') return 'success';
    if (status === 'cancelada' || status === 'superada') return 'danger';
    return 'warning';
}

/** The warning to show for an authority: the server's text, or a fallback when validity is unconfirmed. */
export function validityWarningFor(
    status: string | null | undefined,
    checkedAt: string | null | undefined,
    warning: string | null | undefined,
): string | null {
    if (warning) return warning;
    return resolveValidity(status, checkedAt).key === 'vigente' ? null : text.unverifiedFallbackWarning;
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
