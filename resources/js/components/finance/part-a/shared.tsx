/** Shared building blocks for the Finance (part A) screens (#209 · B4a). Tokens only, no raw palette. */
import type { ReactNode } from 'react';

import { buttonClasses, Card, cn, TableHead, TableHeaderCell } from '../../ui';

/** Secondary navigation/action link styled as a button. */
export const linkButton = buttonClasses('secondary', 'md');
/** Native checkbox/radio styled with the theme accent (the `Input` primitive is for text controls). */
export const checkboxClass = 'mt-0.5 size-5 shrink-0 accent-primary';
/** Row header cell (`<th scope="row">`) matching `TableCell` spacing. */
export const rowHeaderClass = 'px-4 py-3 text-left align-top font-medium';

type PageHeaderProps = {
    eyebrow?: ReactNode;
    title: ReactNode;
    children?: ReactNode;
    nav?: ReactNode;
    navLabel?: string;
};

/** Page heading: eyebrow, serif title, description and an optional navigation group. */
export function PageHeader({ eyebrow, title, children, nav, navLabel }: PageHeaderProps) {
    return (
        <header className="flex flex-wrap items-end justify-between gap-3">
            <div className="space-y-1">
                {eyebrow && <p className="text-sm text-foreground-muted">{eyebrow}</p>}
                <h1 className="font-serif text-3xl leading-tight text-foreground">{title}</h1>
                {children}
            </div>
            {nav && (
                <nav aria-label={navLabel} className="flex flex-wrap gap-2">
                    {nav}
                </nav>
            )}
        </header>
    );
}

/** Top-level KPI summary card (glass is allowed here, §4). */
export function KpiCard({
    label,
    value,
    as: Heading = 'h2',
}: {
    label: ReactNode;
    value: ReactNode;
    as?: 'h2' | 'h3';
}) {
    return (
        <Card as="article" surface="glass" className="p-5">
            <Heading className="text-sm font-medium text-foreground-muted">{label}</Heading>
            <p className="mt-2 font-serif text-2xl text-foreground tabular-nums">{value}</p>
        </Card>
    );
}

type NoticeTone = 'warning' | 'success' | 'danger' | 'info';
const NOTICE_TONES: Record<NoticeTone, string> = {
    warning: 'border-warning bg-warning-subtle text-warning-emphasis',
    success: 'border-success bg-success-subtle text-success-emphasis',
    danger: 'border-danger bg-danger-subtle text-danger-emphasis',
    info: 'border-info bg-info-subtle text-info-emphasis',
};

/** Solid inline notice (banner, flash message, legal note). */
export function Notice({
    tone,
    role,
    className,
    children,
}: {
    tone: NoticeTone;
    role?: 'status' | 'note' | 'alert';
    className?: string;
    children: ReactNode;
}) {
    return (
        <div role={role} className={cn('rounded-card border p-4 text-sm', NOTICE_TONES[tone], className)}>
            {children}
        </div>
    );
}

/** Inline validation message. */
export function FieldError({ message, className }: { message?: string | null; className?: string }) {
    if (!message) return null;
    return (
        <p role="alert" className={cn('text-sm font-medium text-danger', className)}>
            {message}
        </p>
    );
}

type FinanceTableProps = {
    /** Accessible name of the scroll region. */
    label: string;
    caption?: ReactNode;
    captionHidden?: boolean;
    /** Minimum table width (e.g. `min-w-[760px]`) so narrow screens scroll instead of squashing. */
    minWidth?: string;
    className?: string;
    children: ReactNode;
};

/**
 * Solid, horizontally scrolling finance table. Same look as the `Table` primitive, but keeps a
 * region label that differs from the caption (existing pt-BR copy). Use the `Table*` primitives inside.
 */
export function FinanceTable({
    label,
    caption,
    captionHidden = true,
    minWidth,
    className,
    children,
}: FinanceTableProps) {
    return (
        <div
            role="region"
            aria-label={label}
            tabIndex={0}
            data-surface="solid"
            className={cn(
                'ax-focus-ring relative max-w-full overflow-x-auto rounded-card border border-border bg-surface shadow-elev-1',
                className,
            )}
        >
            <table className={cn('w-full border-collapse text-left text-sm text-foreground', minWidth)}>
                {caption && (
                    <caption
                        className={cn('px-4 py-3 text-left text-sm text-foreground-muted', captionHidden && 'sr-only')}
                    >
                        {caption}
                    </caption>
                )}
                {children}
            </table>
        </div>
    );
}

/** `<thead>` with one column header per label. */
export function HeadRow({ labels }: { labels: ReactNode[] }) {
    return (
        <TableHead>
            <tr>
                {labels.map((label, index) => (
                    <TableHeaderCell key={index}>{label}</TableHeaderCell>
                ))}
            </tr>
        </TableHead>
    );
}

/** Section heading in the editorial serif (`size` instead of a text-* class: `cn` does not dedupe). */
export function SectionTitle({
    id,
    size = 'xl',
    className,
    children,
}: {
    id?: string;
    size?: 'lg' | 'xl';
    className?: string;
    children: ReactNode;
}) {
    return (
        <h2 id={id} className={cn('font-serif text-foreground', size === 'lg' ? 'text-lg' : 'text-xl', className)}>
            {children}
        </h2>
    );
}

/** Empty/quiet helper text under a table. */
export function MutedText({ className, children }: { className?: string; children: ReactNode }) {
    return <p className={cn('text-sm text-foreground-muted', className)}>{children}</p>;
}
