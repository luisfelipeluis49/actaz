/**
 * Reads `#<token>.<address as base64url>`, the part of a reset link that a browser never sends (#519, ADR 0062).
 * Returns `null` for anything else.
 */
export function readResetLink(hash) {
    const [token, address, ...rest] = hash.replace(/^#/, '').split('.');
    if (!token || !address || rest.length > 0) return null;
    try {
        const bytes = Uint8Array.from(atob(address.replaceAll('-', '+').replaceAll('_', '/')), (c) => c.charCodeAt(0));
        return { token, email: new TextDecoder('utf-8', { fatal: true }).decode(bytes) };
    } catch {
        return null;
    }
}
