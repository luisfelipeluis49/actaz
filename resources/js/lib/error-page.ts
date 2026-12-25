/** What the error page says and where it leads back to. */

/** laravel-rust answers a CSRF failure with a 403 carrying this exact message. */
export const CSRF_MISMATCH_MESSAGE = 'CSRF token mismatch.';

/** The framework's own words for a refusal. Any other message of these statuses was written by us, in Portuguese. */
const FRAMEWORK_MESSAGES = new Set([
    'This action is unauthorized.',
    'Forbidden',
    'Invalid signature.',
    'Conflict',
    'Unprocessable Content',
    'Unprocessable Entity',
    'The given data was invalid.',
    'Service Unavailable',
    'Server Error',
]);

/** The statuses whose message the server writes for the person. */
const WITH_REASON = new Set([403, 409, 422, 503]);

export type ErrorWords = { title: string; detail: string };
export type ErrorTexts = Record<number | 'fallback', ErrorWords>;
export type ServerError = { status: number; message: string };

export function statusOf({ status, message }: ServerError): number {
    return status === 403 && message === CSRF_MISMATCH_MESSAGE ? 419 : status;
}

export function errorWords(error: ServerError, texts: ErrorTexts): ErrorWords & { reason: string | null } {
    const status = statusOf(error);
    const ours = WITH_REASON.has(status) && error.message !== '' && !FRAMEWORK_MESSAGES.has(error.message);
    return { ...(texts[status] ?? texts.fallback), reason: ours ? error.message : null };
}

export type Area = 'erp' | 'portal' | 'login' | 'site';

/** Which part of the product the address belongs to, so that the way back stays inside it. */
export function areaOf(url: string): Area {
    const path = url.split(/[?#]/)[0];
    const under = (prefix: string) => path === prefix || path.startsWith(`${prefix}/`);
    if (under('/portal')) return 'portal';
    if (under('/erp') || under('/adm') || path.startsWith('/seguranca/')) return 'erp';
    return ['/login', '/convites', '/logout'].some(under) ? 'login' : 'site';
}
