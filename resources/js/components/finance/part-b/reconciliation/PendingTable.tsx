import { Fragment, useRef, useState } from 'react';

import { Button, Menu, TableCell, TableRow } from '../../../ui';
import { CaseReference } from '../CaseReference';
import { NEXT_ROW } from '../forms/useFocusOnNext';
import { LineCells, LinesTable, WORDS } from './LineCells';
import { distanceText, nameOf, type StatementLine, type Suggestion } from './lines';
import { useLineActions } from './useLineActions';

/** What needs a dialog: an entry for a line the books do not have, or a reason to leave it out. */
export type LineTask = 'entry' | 'ignore';

export type PendingTableProps = {
    lines: StatementLine[];
    canManage: boolean;
    onTask: (task: LineTask, line: StatementLine) => void;
};

type RowProps = Omit<PendingTableProps, 'lines'> & {
    line: StatementLine;
    busy: boolean;
    opened: boolean;
    onToggle: () => void;
    onMatch: (suggestion: Suggestion) => void;
};

function SuggestedEntry({ line, suggestion }: { line: StatementLine; suggestion: Suggestion }) {
    const { description, case_reference: reference } = suggestion;
    const distance = distanceText(suggestion, line);
    return (
        <>
            <p className="truncate" title={description}>
                {description}
            </p>
            <p
                className="mt-0.5 truncate text-xs text-foreground-muted"
                title={[distance, reference].filter(Boolean).join(' · ')}
            >
                {distance}
                {reference && reference !== description && ' · '}
                {reference !== description && <CaseReference text={reference} />}
            </p>
        </>
    );
}

function MatchButton({
    line,
    suggestion,
    busy,
    onMatch,
}: Pick<RowProps, 'line' | 'busy' | 'onMatch'> & { suggestion: Suggestion }) {
    return (
        <Button
            {...NEXT_ROW}
            size="sm"
            variant="secondary"
            loading={busy}
            aria-label={`Conciliar ${nameOf(line)} com ${suggestion.description}`}
            onClick={() => onMatch(suggestion)}
        >
            Conciliar
        </Button>
    );
}

/** One press for the usual case; without anything to match, the usual next step is to record it. */
function MainAction({ line, busy, onMatch, onTask }: RowProps) {
    const [first] = line.suggestions;
    if (first) return <MatchButton {...{ line, busy, onMatch, suggestion: first }} />;
    return (
        <Button
            {...NEXT_ROW}
            size="sm"
            variant="secondary"
            aria-label={`Criar lançamento para ${nameOf(line)}`}
            onClick={() => onTask('entry', line)}
        >
            Lançar
        </Button>
    );
}

function PendingRow(props: RowProps) {
    const { line, canManage, opened, onToggle, onTask } = props;
    const [first, ...others] = line.suggestions;
    const similar = others.length === 1 ? '1 parecido' : `${others.length} parecidos`;
    return (
        <TableRow>
            <LineCells line={line} />
            <TableCell className={WORDS}>
                {first ? (
                    <SuggestedEntry line={line} suggestion={first} />
                ) : (
                    <p className="text-foreground-muted">Nada parecido nos lançamentos</p>
                )}
            </TableCell>
            <TableCell className="py-2">
                {canManage && (
                    <div className="flex items-center justify-end gap-1">
                        <MainAction {...props} />
                        <Menu
                            label={`Ações de ${nameOf(line)}`}
                            items={[
                                others.length > 0 && {
                                    label: opened ? 'Ocultar os parecidos' : `Ver mais ${similar}`,
                                    onSelect: onToggle,
                                },
                                { label: 'Criar lançamento', onSelect: () => onTask('entry', line) },
                                { label: 'Ignorar linha', separated: true, onSelect: () => onTask('ignore', line) },
                            ]}
                        />
                    </div>
                )}
            </TableCell>
        </TableRow>
    );
}

/** Another entry that could be the one, under the same column as the first suggestion. */
function OtherRow({ suggestion, ...row }: RowProps & { suggestion: Suggestion }) {
    return (
        <TableRow className="bg-surface-subtle">
            <TableCell colSpan={3} className="text-right text-xs text-foreground-muted">
                ou
            </TableCell>
            <TableCell className={WORDS}>
                <SuggestedEntry line={row.line} suggestion={suggestion} />
            </TableCell>
            <TableCell className="py-2 pr-13 text-right">
                <MatchButton {...row} suggestion={suggestion} />
            </TableCell>
        </TableRow>
    );
}

/** Lines of the statement that wait for their entry: most take one press. */
export function PendingTable({ lines, canManage, onTask }: PendingTableProps) {
    const box = useRef<HTMLDivElement>(null);
    const [opened, setOpened] = useState<number | null>(null);
    const { act, busy } = useLineActions(box, lines);
    return (
        <div ref={box}>
            <LinesTable
                caption="Linhas pendentes do extrato, com o lançamento sugerido"
                columns={[{ label: 'Lançamento sugerido' }]}
            >
                {lines.map((line) => {
                    const isOpened = opened === line.id;
                    const row: RowProps = {
                        line,
                        canManage,
                        onTask,
                        busy: busy === line.id,
                        opened: isOpened,
                        onToggle: () => setOpened(isOpened ? null : line.id),
                        onMatch: ({ entry_id }) => act('conciliar', line, { entry_id }),
                    };
                    return (
                        <Fragment key={line.id}>
                            <PendingRow {...row} />
                            {isOpened &&
                                line.suggestions
                                    .slice(1)
                                    .map((suggestion) => (
                                        <OtherRow key={suggestion.entry_id} {...row} suggestion={suggestion} />
                                    ))}
                        </Fragment>
                    );
                })}
            </LinesTable>
        </div>
    );
}
