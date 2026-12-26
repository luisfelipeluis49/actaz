/** Shared building blocks for the Finance (part A) screens (#209 · B4a). Tokens only, no raw palette. */
import type { ReactNode } from 'react';

import { cn, Stat, TableHead, TableHeaderCell } from '../../ui';

export { Notice } from '../../ui';

/** Native checkbox/radio styled with the theme accent (the `Input` primitive is for text controls). */
export const checkboxClass = 'mt-0.5 size-5 shrink-0 accent-primary';
/** The label around a checkbox: a box as high as a finger needs. */
export const optionClass =
    'flex min-h-11 items-center gap-3 rounded-control border border-border bg-surface p-3 text-sm';
/** Row header cell (`<th scope="row">`) matching `TableCell` spacing. */
export const rowHeaderClass = 'px-4 py-3 text-left align-top font-medium';

/** Top-level number of a finance screen. */
export function KpiCard({ as = 'h2', ...rest }: { label: ReactNode; value: ReactNode; as?: 'h2' | 'h3' }) {
    return <Stat as={as} {...rest} />;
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
