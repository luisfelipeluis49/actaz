export const CSRF_MISMATCH_MESSAGE: string;

export function errorMessage(
    error: { status: number; message: string },
    texts: Record<number | 'fallback', string>,
): string;
