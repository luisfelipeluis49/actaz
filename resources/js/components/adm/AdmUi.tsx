import { usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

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

/** A section `<h2>` outside a Card (e.g. above a table). */
export const sectionTitle = 'mb-3 text-[1.0625rem] font-semibold text-foreground';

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

/** Label above a value in a definition grid. */
export function Term({ label, children }: { label: ReactNode; children: ReactNode }) {
    return (
        <div>
            <dt className="text-xs text-foreground-muted">{label}</dt>
            <dd className="mt-0.5 text-sm text-foreground">{children}</dd>
        </div>
    );
}

/** Top-level counter. The number takes a tone only when it is bad or good news. */
export function KpiCard({ label, value, tone = 'neutral' }: { label: ReactNode; value: ReactNode; tone?: NoticeTone }) {
    return <Stat label={label} value={value} tone={tone === 'info' ? 'neutral' : tone} />;
}

/** The default container for an ADM form or list. */
export const SectionCard = Section;

/**
 * The page's flash `status` (success) and validation errors (alert). `errors`: show "all" joined,
 * only the "first", or "none".
 */
export function PageFlash({
    errors: mode = 'all',
    className = 'mb-4',
}: {
    errors?: 'all' | 'first' | 'none';
    className?: string;
}) {
    const { status, errors } = usePage<{ status?: string; errors?: Record<string, string> }>().props;
    const messages = mode === 'none' ? [] : Object.values(errors ?? {});
    const error = mode === 'first' ? messages[0] : messages.join(' ');
    return (
        <>
            {typeof status === 'string' && status && (
                <Notice tone="success" role="status" className={className}>
                    {status}
                </Notice>
            )}
            {error && (
                <Notice tone="danger" role="alert" className={className}>
                    {error}
                </Notice>
            )}
        </>
    );
}
