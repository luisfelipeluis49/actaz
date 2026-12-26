import { usePage } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef } from 'react';

import FlashToast from './FlashToast';
import { cn, Notice } from './ui';

/** Errors that belong to no field, at the top of the page. A new answer brings them into view. */
export function PageError({ children, className }: { children: ReactNode; className?: string }) {
    const { errors } = usePage<{ errors?: Record<string, string> }>().props;
    const alert = useRef<HTMLDivElement>(null);
    // `errors` is a new object after each answer, so the same mistake made twice comes into view twice.
    useEffect(() => {
        if (children) alert.current?.scrollIntoView({ block: 'nearest' });
    }, [errors, children]);
    if (!children) return null;
    return (
        <div ref={alert} className={cn('scroll-mt-24', className)}>
            <Notice tone="danger" role="alert">
                {children}
            </Notice>
        </div>
    );
}

/**
 * What the server says about a save: the `status` as a toast, where the person is looking, and the validation errors
 * as an alert. `errors`: show "all" joined, only the "first", or "none" when each field shows its own.
 */
export function PageFlash({
    errors: mode = 'all',
    className = 'mb-4',
}: {
    errors?: 'all' | 'first' | 'none';
    className?: string;
}) {
    const { errors } = usePage<{ errors?: Record<string, string> }>().props;
    const messages = mode === 'none' ? [] : Object.values(errors ?? {});
    return (
        <>
            <FlashToast />
            <PageError className={className}>{mode === 'first' ? messages[0] : messages.join(' ')}</PageError>
        </>
    );
}
