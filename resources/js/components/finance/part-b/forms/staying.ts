import { router } from '@inertiajs/react';

/**
 * Visit options for a save on a list the person has narrowed down. The server answers a save with the
 * plain list; with these only its verdict is used, and the address on screen (its filters, period and
 * page) is read again, so nothing the person chose is lost. `readAgain` replaces that reading.
 */
export function staying(onSaved?: () => void, readAgain: () => void = () => router.reload()) {
    return {
        only: ['status', 'flash'],
        preserveUrl: true,
        preserveScroll: true,
        preserveState: true,
        onSuccess: () => {
            onSaved?.();
            readAgain();
        },
    };
}
