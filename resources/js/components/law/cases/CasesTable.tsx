import { useRef } from 'react';

import type { ThumbTrail } from '@/components/motion';
import { cn, Table, TableBody, TableHead, TableHeaderCell } from '@/components/ui';

import CasePreview from './CasePreview';
import { type CaseRow, CaseRowView } from './CasesTableRow';
import { COLUMNS } from './columns';
import { usePeek } from './usePeek';

export type { CaseRow } from './CasesTableRow';

function Columns() {
    return (
        <colgroup>
            <col />
            {Object.values(COLUMNS).map(({ label, width }) => (
                <col key={label} style={{ width }} />
            ))}
            <col style={{ width: '3rem' }} />
        </colgroup>
    );
}

function Heads() {
    return (
        <TableHead>
            <tr>
                <TableHeaderCell>Processo</TableHeaderCell>
                {Object.values(COLUMNS).map(({ label, words }) => (
                    <TableHeaderCell key={label} className="overflow-hidden">
                        <span className={cn('transition-opacity duration-150', words)}>{label}</span>
                    </TableHeaderCell>
                ))}
                <TableHeaderCell>
                    <span className="sr-only">Resumo</span>
                </TableHeaderCell>
            </tr>
        </TableHead>
    );
}

/**
 * The case list, with a panel at its side for the row on show. The list gives the panel room and
 * takes it back; the row's mark glides from case to case.
 */
export default function CasesTable({ rows, areaLabels }: { rows: CaseRow[]; areaLabels: Record<string, string> }) {
    const { list, shown, show, close, onKeyDown } = usePeek(rows);
    const trail: ThumbTrail = useRef(null);
    return (
        // eslint-disable-next-line jsx-a11y/no-static-element-interactions -- keys bubble from the list and the panel
        <div ref={list} onKeyDown={onKeyDown} className="flex gap-4">
            <div className="min-w-0 flex-1">
                <Table
                    caption="Casos do escritório"
                    captionHidden
                    wrapperClassName="@container"
                    className="table-fixed [&_:is(td,th)]:px-3 [&_:is(td,th):first-child]:pl-4"
                >
                    <Columns />
                    <Heads />
                    <TableBody>
                        {rows.map((row) => (
                            <CaseRowView
                                key={row.id}
                                row={row}
                                areaLabels={areaLabels}
                                trail={row.id === shown?.id ? trail : null}
                                onShow={() => show(row.id)}
                                onClose={close}
                            />
                        ))}
                    </TableBody>
                </Table>
            </div>
            {shown && <CasePreview row={shown} areaLabels={areaLabels} onClose={close} />}
        </div>
    );
}
