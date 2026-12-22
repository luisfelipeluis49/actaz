import type { ReactNode } from 'react';

import { cn, DateBlock, Table, TableBody, TableCell, TableHead, TableHeaderCell } from '../../../ui';
import { money } from '../money';
import { FLEXIBLE, NameCell } from '../NameCell';
import { nameOf, type StatementLine } from './lines';

export type Column = { label: string; look?: string };

/** A table of statement lines: the date, the bank's words and the amount, then what the group adds. */
export function LinesTable({
    caption,
    columns,
    children,
}: {
    caption: string;
    columns: Column[];
    children: ReactNode;
}) {
    const all = [{ label: 'Data', look: 'pr-0' }, { label: 'No extrato' }, { label: 'Valor', look: 'text-right' }];
    return (
        <Table caption={caption} captionHidden>
            <TableHead>
                <tr>
                    {[...all, ...columns].map(({ label, look }: Column) => (
                        <TableHeaderCell key={label} className={look}>
                            {label}
                        </TableHeaderCell>
                    ))}
                    <TableHeaderCell>
                        <span className="sr-only">Ações</span>
                    </TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>{children}</TableBody>
        </Table>
    );
}

export function LineCells({ line, children }: { line: StatementLine; children?: ReactNode }) {
    const income = !line.amount_cents.startsWith('-');
    return (
        <>
            <TableCell className="pr-0">
                <DateBlock date={line.posted_on} />
            </TableCell>
            <NameCell share="w-1/2">
                <p className="line-clamp-2 font-medium" title={nameOf(line)}>
                    {nameOf(line)}
                </p>
                {children}
            </NameCell>
            <TableCell
                className={cn(
                    'text-right font-medium whitespace-nowrap tabular-nums',
                    income && 'text-success-emphasis',
                )}
            >
                <span className="sr-only">{income ? 'Entrada de ' : 'Saída de '}</span>
                <span aria-hidden="true">{income ? '+' : '−'} </span>
                {money(line.amount_cents.replace('-', ''))}
            </TableCell>
        </>
    );
}

/** The other half of the room, for what the line is matched to. */
export const WORDS = `w-1/2 ${FLEXIBLE}`;
