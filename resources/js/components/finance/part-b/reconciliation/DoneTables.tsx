import { useRef } from 'react';

import { Button, TableCell, TableRow } from '../../../ui';
import { CaseReference } from '../CaseReference';
import { NEXT_ROW } from '../forms/useFocusOnNext';
import { LineCells, LinesTable, WORDS } from './LineCells';
import { nameOf, type StatementLine } from './lines';
import { type LineAction, useLineActions } from './useLineActions';

type DoneProps = { lines: StatementLine[]; canManage: boolean };

type UndoProps = { line: StatementLine; label: string; busy: number | null; onUndo: () => void };

function Undo({ line, label, busy, onUndo }: UndoProps) {
    return (
        <Button
            {...NEXT_ROW}
            size="sm"
            variant="ghost"
            loading={busy === line.id}
            aria-label={`${label} ${nameOf(line)}`}
            onClick={onUndo}
        >
            {label}
        </Button>
    );
}

function useUndo(lines: StatementLine[], action: LineAction) {
    const box = useRef<HTMLDivElement>(null);
    const { act, busy } = useLineActions(box, lines);
    return { box, busy, undo: (line: StatementLine) => () => act(action, line) };
}

export function ReconciledTable({ lines, canManage }: DoneProps) {
    const { box, busy, undo } = useUndo(lines, 'desfazer');
    return (
        <div ref={box}>
            <LinesTable
                caption="Linhas conciliadas do extrato, com o seu lançamento"
                columns={[{ label: 'Lançamento' }]}
            >
                {lines.map((line) => {
                    const { matched_entry_description: entry, matched_entry_case_reference: reference } = line;
                    return (
                        <TableRow key={line.id}>
                            <LineCells line={line} />
                            <TableCell className={WORDS}>
                                <p className="truncate" title={entry ?? undefined}>
                                    {entry || `Lançamento nº ${line.matched_entry_id ?? ''}`}
                                </p>
                                {reference && reference !== entry && (
                                    <p className="mt-0.5 truncate text-xs text-foreground-muted">
                                        <CaseReference text={reference} />
                                    </p>
                                )}
                            </TableCell>
                            <TableCell className="py-2 text-right">
                                {canManage && <Undo label="Desfazer" {...{ line, busy }} onUndo={undo(line)} />}
                            </TableCell>
                        </TableRow>
                    );
                })}
            </LinesTable>
        </div>
    );
}

export function IgnoredTable({ lines, canManage }: DoneProps) {
    const { box, busy, undo } = useUndo(lines, 'reativar');
    return (
        <div ref={box}>
            <LinesTable caption="Linhas ignoradas do extrato, com o motivo" columns={[{ label: 'Motivo' }]}>
                {lines.map((line) => (
                    <TableRow key={line.id}>
                        <LineCells line={line} />
                        <TableCell className={WORDS}>
                            <p className="line-clamp-2 text-foreground-muted">{line.ignored_reason}</p>
                        </TableCell>
                        <TableCell className="py-2 text-right">
                            {canManage && <Undo label="Reativar" {...{ line, busy }} onUndo={undo(line)} />}
                        </TableCell>
                    </TableRow>
                ))}
            </LinesTable>
        </div>
    );
}
