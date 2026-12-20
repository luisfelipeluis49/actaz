import { Link, usePage } from '@inertiajs/react';
import type { HTMLAttributes, ReactNode } from 'react';

import { Card, cn } from '../ui';

/** Shared solid building blocks for the Law screens (prazos, publicações, Domicílio, vencimentos). */

export type NoticeTone = 'success' | 'warning' | 'danger' | 'info' | 'neutral';

const NOTICE_TONES: Record<NoticeTone, string> = {
    success: 'border-success bg-success-subtle text-success-emphasis',
    warning: 'border-warning bg-warning-subtle text-warning-emphasis',
    danger: 'border-danger bg-danger-subtle text-danger-emphasis',
    info: 'border-info bg-info-subtle text-info-emphasis',
    neutral: 'border-border bg-surface text-foreground',
};

/** Inline banner on a solid tinted surface. The text carries the meaning; the tone only reinforces it. */
export function Notice({ tone, className, ...rest }: HTMLAttributes<HTMLDivElement> & { tone: NoticeTone }) {
    return <div {...rest} className={cn('rounded-card border px-4 py-3 text-sm', NOTICE_TONES[tone], className)} />;
}

/** The flash `status` from the server, announced politely. Renders nothing without one. */
export function FlashStatus({ className = 'mb-4' }: { className?: string }) {
    const { status } = usePage<{ status?: string }>().props;
    if (typeof status !== 'string' || status === '') {
        return null;
    }
    return (
        <Notice tone="success" role="status" className={className}>
            {status}
        </Notice>
    );
}

/** Text link styling for links inside content (tables, cards, banners). */
export const linkClass = 'ax-focus-ring rounded-sm font-medium text-primary underline-offset-2 hover:underline';

export function BackLink({ href, children }: { href: string; children: ReactNode }) {
    return (
        <p className="mb-4 text-sm">
            <Link href={href} className={linkClass}>
                {children}
            </Link>
        </p>
    );
}

/** A solid card section titled by an `h2`, linked with `aria-labelledby`. */
export function SectionCard({
    id,
    title,
    description,
    className,
    children,
}: {
    id: string;
    title: ReactNode;
    description?: ReactNode;
    className?: string;
    children?: ReactNode;
}) {
    return (
        <Card as="section" aria-labelledby={id} className={cn('p-6', className)}>
            <h2 id={id} className={cn('font-serif text-xl text-foreground', description ? 'mb-1' : 'mb-4')}>
                {title}
            </h2>
            {description && <div className="mb-4 text-sm text-foreground-muted">{description}</div>}
            {children}
        </Card>
    );
}

/** One term/value pair in a definition list. */
export function Detail({ term, wide, children }: { term: string; wide?: boolean; children: ReactNode }) {
    return (
        <div className={wide ? 'sm:col-span-2' : undefined}>
            <dt className="text-xs font-medium tracking-wider text-foreground-muted uppercase">{term}</dt>
            <dd className="mt-0.5 text-sm text-foreground">{children}</dd>
        </div>
    );
}

/** Dashed empty state on a solid surface. */
export function EmptyState({ children }: { children: ReactNode }) {
    return (
        <div className="rounded-card border border-dashed border-border-strong bg-surface px-6 py-12 text-center text-sm text-foreground-muted">
            {children}
        </div>
    );
}

/** Error text under a control that is not wrapped in a FormField (radio groups, checkboxes). */
export function InlineError({ id, error, role }: { id: string; error?: string; role?: 'alert' }) {
    return error ? (
        <p id={id} role={role} className="mt-1 text-sm font-medium text-danger">
            {error}
        </p>
    ) : null;
}

/** Native radio/checkbox with the design-system accent and focus ring. */
export const choiceClass = 'ax-focus-ring size-4 shrink-0 accent-primary';
