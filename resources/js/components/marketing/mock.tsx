import type { ReactNode } from 'react';

import { cn } from '../ui';
import { Pill, type PillTone } from './blocks';

/**
 * Building blocks of the product illustrations (mock screens). They are decorative: every mock
 * sits inside an `aria-hidden` wrapper, uses fictitious data and has no focusable element.
 */
export type MockStatus = { label: string; tone: PillTone };
export type MockRow = { cells: ReactNode[]; status: MockStatus };

type MockTableProps = {
    columns: string[];
    rows: MockRow[];
    /** Indexes of columns drawn in Geist Mono (CNJ numbers, dates and money). */
    mono?: number[];
};

/** Real `<table>` whose last column is the status pill; scrolls sideways on narrow screens. */
export function MockTable({ columns, rows, mono = [] }: MockTableProps) {
    return (
        <div className="overflow-x-auto">
            <table className="w-full min-w-[520px] border-collapse text-left text-[13px]">
                <thead>
                    <tr className="bg-(--mk-surface-row) text-(--mk-muted)">
                        {columns.map((column) => (
                            <th key={column} scope="col" className="px-4 py-2 font-medium">
                                {column}
                            </th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {rows.map((row, index) => (
                        <tr key={index} className="border-t border-(--mk-surface)">
                            {row.cells.map((cell, cellIndex) => (
                                <td
                                    key={cellIndex}
                                    className={cn(
                                        'px-4 py-3',
                                        cellIndex === 0 ? 'font-medium' : 'text-(--mk-muted)',
                                        mono.includes(cellIndex) && 'mk-mono',
                                    )}
                                >
                                    {cell}
                                </td>
                            ))}
                            <td className="px-4 py-3">
                                <Pill tone={row.status.tone}>{row.status.label}</Pill>
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

/** Round avatar with the user's initials. */
export function Avatar({ initials, size = 28 }: { initials: string; size?: number }) {
    return (
        <span
            className="grid shrink-0 place-items-center rounded-full bg-(--mk-floresta) text-[11px] font-semibold text-(--mk-salvia)"
            style={{ width: size, height: size }}
        >
            {initials}
        </span>
    );
}

/** Large figure with tabular numbers (dashboard cards, security posture). */
export function Figure({ children, className }: { children: ReactNode; className?: string }) {
    return <strong className={cn('mk-h3 block text-[38px] leading-[1.1] tabular-nums', className)}>{children}</strong>;
}
