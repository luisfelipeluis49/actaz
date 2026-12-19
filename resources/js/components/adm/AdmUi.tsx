import { usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Card, CardContent, CardDescription, CardHeader, CardTitle, cn } from '../ui';
import { buttonBase } from '../ui/Button';

/** Shared building blocks for the ADM screens (#209). Solid surfaces, except `KpiCard`. */

export type NoticeTone = 'success' | 'danger' | 'warning' | 'info' | 'neutral';

const NOTICE_TONES: Record<NoticeTone, string> = {
    success: 'bg-success-subtle text-success-emphasis',
    danger: 'bg-danger-subtle text-danger-emphasis',
    warning: 'bg-warning-subtle text-warning-emphasis',
    info: 'bg-info-subtle text-info-emphasis',
    neutral: 'bg-neutral-subtle text-neutral-emphasis',
};

/** Flash message or inline banner. `role`: "alert" for errors, "status" for confirmations, "note" for disclaimers. */
export function Notice({
    tone = 'info',
    role,
    className,
    children,
}: {
    tone?: NoticeTone;
    role?: 'alert' | 'status' | 'note';
    className?: string;
    children: ReactNode;
}) {
    return (
        <div
            role={role}
            className={cn('rounded-card border border-border px-4 py-3 text-sm', NOTICE_TONES[tone], className)}
        >
            {children}
        </div>
    );
}

/** Inline text link (Inertia `<Link>` or `<a>`). */
export const textLink =
    'ax-focus-ring rounded-control font-medium text-foreground underline underline-offset-2 hover:text-foreground-muted';

/** Native checkbox/radio sized for touch and themed with the primary color. */
export const checkClass = 'ax-focus-ring size-4 shrink-0 rounded border-border-strong accent-primary';

/** A section `<h2>` outside a Card (e.g. above a table). */
export const sectionTitle = 'mb-3 font-serif text-xl text-foreground';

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

/** Small uppercase label above a value in a definition grid. */
export function Term({ label, children }: { label: ReactNode; children: ReactNode }) {
    return (
        <div>
            <dt className="text-xs font-semibold tracking-wide text-foreground-muted uppercase">{label}</dt>
            <dd className="mt-0.5 text-sm text-foreground">{children}</dd>
        </div>
    );
}

const KPI_ACCENTS: Record<NoticeTone, string> = {
    success: 'bg-success',
    danger: 'bg-danger',
    warning: 'bg-warning',
    info: 'bg-info',
    neutral: 'bg-border-strong',
};

/** Top-level KPI counter: the only ADM content allowed on glass (design-system §4). */
export function KpiCard({ label, value, tone = 'neutral' }: { label: ReactNode; value: ReactNode; tone?: NoticeTone }) {
    return (
        <Card surface="glass" className="p-4">
            <span aria-hidden="true" className={cn('mb-2 block h-1 w-8 rounded-pill', KPI_ACCENTS[tone])} />
            <p className="text-xs font-semibold tracking-wide text-foreground uppercase">{label}</p>
            <p className="mt-1 font-serif text-3xl text-foreground tabular-nums">{value}</p>
        </Card>
    );
}

/** Solid card with an `<h2>` title: the default container for an ADM form or list section. */
export function SectionCard({
    title,
    description,
    actions,
    className,
    children,
}: {
    title: ReactNode;
    description?: ReactNode;
    actions?: ReactNode;
    className?: string;
    children: ReactNode;
}) {
    return (
        <Card as="section" className={className}>
            <CardHeader className="flex-row flex-wrap items-start justify-between gap-2">
                <div className="flex flex-col gap-1">
                    <CardTitle as="h2">{title}</CardTitle>
                    {description && <CardDescription>{description}</CardDescription>}
                </div>
                {actions}
            </CardHeader>
            <CardContent>{children}</CardContent>
        </Card>
    );
}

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
