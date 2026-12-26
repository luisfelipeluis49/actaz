import { usePage } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef } from 'react';

import FlashToast from '../law/cases/FlashToast';
import { cn, Notice as BaseNotice, type NoticeProps, type NoticeTone, Section, Stat } from '../ui';
import { buttonBase } from '../ui/Button';

/** Shared building blocks for the ADM screens (#209). */

/** `Notice` that informs unless told otherwise. `role`: "alert" for errors, "status" for results. */
export function Notice({ tone = 'info', ...rest }: NoticeProps) {
    return <BaseNotice tone={tone} {...rest} />;
}

/** Inline text link (Inertia `<Link>` or `<a>`). */
export const textLink =
    'ax-focus-ring rounded-control font-medium text-foreground underline underline-offset-2 hover:text-foreground-muted';

/** Native checkbox/radio sized for touch and themed with the primary color. */
export const checkClass = 'ax-focus-ring size-4 shrink-0 rounded border-border-strong accent-primary';

export const labelClass = 'text-sm font-medium text-foreground';
export const mutedText = 'text-sm text-foreground-muted';
export const errorText = 'text-sm font-medium text-danger';

const SMALL = 'h-8 gap-1.5 px-3 text-sm';

/** Outlined destructive button (Remover, Cancelar convite…). */
export const dangerOutline = cn(
    buttonBase,
    SMALL,
    'border border-danger bg-surface text-danger hover:bg-danger-subtle',
);

/** Outlined cautionary button (Suspender, Flexibilizar…). */
export const warningOutline = cn(
    buttonBase,
    SMALL,
    'border border-warning bg-surface text-warning hover:bg-warning-subtle',
);

/** Top-level counter. The number takes a tone only when it is bad or good news. */
export function KpiCard({ label, value, tone = 'neutral' }: { label: ReactNode; value: ReactNode; tone?: NoticeTone }) {
    return <Stat label={label} value={value} tone={tone === 'info' ? 'neutral' : tone} />;
}

/** The default container for an ADM form or list. */
export const SectionCard = Section;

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
