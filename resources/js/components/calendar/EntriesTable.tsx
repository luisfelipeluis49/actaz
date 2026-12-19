import { Link } from '@inertiajs/react';

import { Button, buttonClasses, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../ui';
import { StatusBadge } from './status-badge';
import { APPLIES_TO_LABEL, type CalendarEntryRow, ENTRY_TYPE_LABEL, formatPeriod } from './types';

type RowProps = { entry: CalendarEntryRow; canManage: boolean; onRevoke: (entry: CalendarEntryRow) => void };

function EntryActions({ entry, onRevoke }: Omit<RowProps, 'canManage'>) {
    if (entry.is_global || entry.status !== 'active') {
        return null;
    }
    return (
        <div className="flex justify-end gap-2">
            <Link href={`/erp/juridico/calendario/${entry.id}/editar`} className={buttonClasses('secondary', 'sm')}>
                Revisar<span className="sr-only"> {entry.title}</span>
            </Link>
            <Button size="sm" variant="secondary" className="text-danger" onClick={() => onRevoke(entry)}>
                Revogar<span className="sr-only"> {entry.title}</span>
            </Button>
        </div>
    );
}

function SourceCell({ entry }: { entry: CalendarEntryRow }) {
    return (
        <TableCell>
            {entry.legal_basis}
            {entry.source_url && (
                <p>
                    <a
                        href={entry.source_url}
                        target="_blank"
                        rel="noreferrer noopener"
                        className="ax-focus-ring rounded-control text-xs text-info-emphasis hover:underline"
                    >
                        Fonte oficial<span className="sr-only"> (abre em nova aba)</span>
                    </a>
                </p>
            )}
            {entry.change_reason && <p className="text-xs text-foreground-muted">Motivo: {entry.change_reason}</p>}
        </TableCell>
    );
}

function EntryRow({ entry, canManage, onRevoke }: RowProps) {
    return (
        <TableRow>
            <TableCell className="tabular-nums">{formatPeriod(entry)}</TableCell>
            <TableCell>
                <p className="font-medium">{entry.title}</p>
                <p className="text-xs text-foreground-muted">
                    {ENTRY_TYPE_LABEL[entry.entry_type]} · {APPLIES_TO_LABEL[entry.applies_to]}
                </p>
            </TableCell>
            <TableCell>
                {entry.scope_label}
                <p className="text-xs text-foreground-muted">
                    {entry.is_global ? 'Referência ActaZ' : 'Do escritório'} · revisão {entry.revision}
                </p>
            </TableCell>
            <SourceCell entry={entry} />
            <TableCell>
                <StatusBadge status={entry.status} />
            </TableCell>
            {canManage && (
                <TableCell className="text-right whitespace-nowrap">
                    <EntryActions entry={entry} onRevoke={onRevoke} />
                </TableCell>
            )}
        </TableRow>
    );
}

export function EntriesTable(props: { entries: CalendarEntryRow[]; year: number } & Omit<RowProps, 'entry'>) {
    const { canManage, onRevoke } = props;
    return (
        <Table caption={`Entradas do calendário forense em ${props.year}`} captionHidden>
            <TableHead>
                <tr>
                    {['Período', 'Entrada', 'Alcance', 'Fundamento e fonte', 'Situação'].map((label) => (
                        <TableHeaderCell key={label}>{label}</TableHeaderCell>
                    ))}
                    {canManage && (
                        <TableHeaderCell>
                            <span className="sr-only">Ações</span>
                        </TableHeaderCell>
                    )}
                </tr>
            </TableHead>
            <TableBody>
                {props.entries.map((entry) => (
                    <EntryRow key={entry.id} entry={entry} canManage={canManage} onRevoke={onRevoke} />
                ))}
            </TableBody>
        </Table>
    );
}
