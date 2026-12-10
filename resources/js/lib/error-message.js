/** laravel-rust 0.3 answers a CSRF failure with a 403 carrying this exact message (and `X-CSRF-Error: token-mismatch`). */
export const CSRF_MISMATCH_MESSAGE = 'CSRF token mismatch.';

/**
 * Picks the text of the Inertia error page: a CSRF 403 shows the session-expired text, any other 403 keeps the
 * server's message so a policy denial can explain itself, and other statuses use the pt-BR text.
 */
export function errorMessage({ status, message }, texts) {
    if (status === 403 && message === CSRF_MISMATCH_MESSAGE) return texts[419];
    if (status === 403) return message;
    return texts[status] ?? texts.fallback;
}
