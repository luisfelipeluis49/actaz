import { type HTMLAttributes, type ReactNode, type TdHTMLAttributes, type ThHTMLAttributes, useRef } from 'react';

import { useLively } from '../motion/rows';
import { cn } from './cn';

export type TableProps = HTMLAttributes<HTMLTableElement> & {
    /** Visible or screen-reader caption naming the table (required: tables need a name). */
    caption: ReactNode;
    captionHidden?: boolean;
    /** Keeps the header row visible while the wrapper scrolls vertically (give it a max height). */
    stickyHeader?: boolean;
    /** Classes for the scroll wrapper, e.g. `max-h-[60vh]` with `stickyHeader`. */
    wrapperClassName?: string;
};

/**
 * Data table. ALWAYS a solid surface: no glass prop exists, by design (dense data must stay
 * legible). The wrapper scrolls horizontally on narrow screens and is a focusable, labelled
 * region so keyboard users can scroll it.
 */
export function Table({
    caption,
    captionHidden = false,
    stickyHeader = false,
    wrapperClassName,
    className,
    children,
    ...rest
}: TableProps) {
    return (
        <div
            role="region"
            aria-label={typeof caption === 'string' ? caption : undefined}
            tabIndex={0}
            data-surface="solid"
            data-sticky-header={stickyHeader || undefined}
            className={cn(
                'ax-focus-ring group/table relative w-full overflow-auto rounded-card border border-border bg-surface shadow-elev-1',
                wrapperClassName,
            )}
        >
            <table {...rest} className={cn('w-full border-collapse text-left text-sm text-foreground', className)}>
                <caption
                    className={cn('px-4 py-3 text-left font-serif text-lg text-foreground', captionHidden && 'sr-only')}
                >
                    {caption}
                </caption>
                {children}
            </table>
        </div>
    );
}

export function TableHead({ className, ...rest }: HTMLAttributes<HTMLTableSectionElement>) {
    return (
        <thead
            {...rest}
            className={cn(
                'border-b border-border bg-surface-subtle text-foreground-muted group-data-sticky-header/table:sticky group-data-sticky-header/table:top-0 group-data-sticky-header/table:z-10',
                className,
            )}
        />
    );
}

/** Rows arrive, leave and change places in front of the user, as long as they have stable keys. */
export function TableBody({ className, ...rest }: HTMLAttributes<HTMLTableSectionElement>) {
    const ref = useRef<HTMLTableSectionElement>(null);
    useLively(ref);
    return <tbody {...rest} ref={ref} className={cn('divide-y divide-border', className)} />;
}

export function TableRow({ className, ...rest }: HTMLAttributes<HTMLTableRowElement>) {
    return <tr {...rest} className={cn('transition-colors duration-100 hover:bg-surface-subtle', className)} />;
}

export type SortDirection = 'ascending' | 'descending' | 'none';

/** none → ascending → descending → ascending … */
export function nextSortDirection(current: SortDirection): SortDirection {
    return current === 'ascending' ? 'descending' : 'ascending';
}

export type TableHeaderCellProps = ThHTMLAttributes<HTMLTableCellElement> & {
    /** Makes the column sortable: renders a button and sets `aria-sort`. */
    sort?: SortDirection;
    onSort?: (next: SortDirection) => void;
};

const SORT_ICONS: Record<SortDirection, string> = {
    ascending: 'm7 14 5-5 5 5',
    descending: 'm7 10 5 5 5-5',
    none: 'm8 9 4-4 4 4M8 15l4 4 4-4',
};

function SortButton({
    sort,
    onSort,
    children,
}: {
    sort: SortDirection;
    onSort?: (next: SortDirection) => void;
    children: ReactNode;
}) {
    return (
        <button
            type="button"
            onClick={() => onSort?.(nextSortDirection(sort))}
            className="ax-focus-ring -mx-1 inline-flex items-center gap-1 rounded px-1 hover:text-foreground"
        >
            {children}
            <svg
                aria-hidden="true"
                viewBox="0 0 24 24"
                className="size-3.5"
                fill="none"
                stroke="currentColor"
                strokeWidth="2"
            >
                <path d={SORT_ICONS[sort]} strokeLinecap="round" strokeLinejoin="round" />
            </svg>
        </button>
    );
}

export function TableHeaderCell({ sort, onSort, scope = 'col', className, children, ...rest }: TableHeaderCellProps) {
    return (
        <th
            {...rest}
            scope={scope}
            aria-sort={sort}
            className={cn('px-4 py-2.5 text-xs font-semibold whitespace-nowrap', className)}
        >
            {sort ? (
                <SortButton sort={sort} onSort={onSort}>
                    {children}
                </SortButton>
            ) : (
                children
            )}
        </th>
    );
}

export function TableCell({ className, ...rest }: TdHTMLAttributes<HTMLTableCellElement>) {
    return <td {...rest} className={cn('px-4 py-3 align-middle', className)} />;
}

/** One full-width row for an empty result. */
export function TableEmpty({
    colSpan,
    children = 'Nenhum registro encontrado.',
}: {
    colSpan: number;
    children?: ReactNode;
}) {
    return (
        <tr>
            <td colSpan={colSpan} className="px-4 py-10 text-center text-sm text-foreground-muted">
                {children}
            </td>
        </tr>
    );
}
