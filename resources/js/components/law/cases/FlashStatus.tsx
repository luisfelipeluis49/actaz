import { usePage } from '@inertiajs/react';

/** The flash `status` message after a redirect, as a polite live region on a success surface. */
export default function FlashStatus() {
    const { status } = usePage<{ status?: string }>().props;
    if (typeof status !== 'string' || status === '') {
        return null;
    }
    return (
        <div
            role="status"
            className="mb-4 rounded-card border border-border bg-success-subtle px-4 py-3 text-sm text-success-emphasis"
        >
            {status}
        </div>
    );
}
