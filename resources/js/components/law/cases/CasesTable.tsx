import { Link } from '@inertiajs/react';
import { type KeyboardEvent, type MouseEvent, useEffect, useRef, useState } from 'react';

import { Badge, cn, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '@/components/ui';

import { caseTypeLabels, clientPoloShortLabels, formatTimestampBR, labelFor } from '../../../i18n/cases';
import CaseStatusBadge from '../../erp/CaseStatusBadge';
import SealedBadge from '../SealedBadge';
import CasePreview from './CasePreview';

export interface CaseRow {
    id: number;
    title: string;
    case_type: string;
    case_number: string | null;
    subject: string | null;
    is_sealed: boolean;
    status: string;
    practice_area: string | null;
    client_polo: string | null;
    court: string | null;
    client_name: string | null;
    responsible_name: string | null;
    updated_at: string;
}

function secondLine(row: CaseRow): string {
    if (row.case_type !== 'judicial') return `${labelFor(caseTypeLabels, row.case_type)} · ${row.subject ?? '—'}`;
    return [row.case_number ?? 'Sem número CNJ', row.court].filter(Boolean).join(' · ');
}

function PeekIcon() {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className="size-4"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
        >
            <path d="M3 5h18M3 12h12M3 19h18M19 9l3 3-3 3" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
    );
}

interface RowProps {
    row: CaseRow;
    areaLabels: Record<string, string>;
    selected: boolean;
    onSelect: (id: number) => void;
}

function PeekButton({ row, selected, onSelect }: Omit<RowProps, 'areaLabels'>) {
    return (
        <button
            type="button"
            data-peek={row.id}
            aria-label={`Resumo de ${row.title}`}
            aria-pressed={selected}
            onClick={() => onSelect(row.id)}
            className="ax-focus-ring inline-flex size-8 items-center justify-center rounded-control text-foreground-muted hover:bg-surface-subtle hover:text-foreground aria-pressed:bg-highlight aria-pressed:text-highlight-foreground"
        >
            <PeekIcon />
        </button>
    );
}

function TitleCell({ row, selected }: { row: CaseRow; selected: boolean }) {
    return (
        <TableCell className={cn(selected && 'shadow-[inset_3px_0_0_var(--color-highlight)]')}>
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                <Link
                    href={`/erp/juridico/cases/${row.id}`}
                    className="ax-focus-ring rounded-control font-medium text-foreground underline-offset-2 hover:underline"
                >
                    {row.title}
                </Link>
                {row.is_sealed && <SealedBadge />}
            </div>
            <p className="mt-0.5 text-xs text-foreground-muted">{secondLine(row)}</p>
        </TableCell>
    );
}

function CaseRowView({ row, areaLabels, selected, onSelect }: RowProps) {
    // The row is a mouse convenience; the keyboard path is the dedicated peek button.
    const onRowClick = (event: MouseEvent<HTMLTableRowElement>) => {
        if (!(event.target as HTMLElement).closest('a,button')) onSelect(row.id);
    };
    return (
        <TableRow onClick={onRowClick} className={cn('cursor-pointer', selected && 'bg-surface-subtle')}>
            <TitleCell row={row} selected={selected} />
            <TableCell className="text-foreground-muted">
                {row.client_name ?? '—'}
                {row.client_polo && (
                    <span className="mt-1 block">
                        <Badge tone="neutral">{labelFor(clientPoloShortLabels, row.client_polo)}</Badge>
                    </span>
                )}
            </TableCell>
            <TableCell className="text-foreground-muted">{labelFor(areaLabels, row.practice_area)}</TableCell>
            <TableCell className="text-foreground-muted">{row.responsible_name ?? '—'}</TableCell>
            <TableCell>
                <CaseStatusBadge status={row.status} />
            </TableCell>
            <TableCell className="text-foreground-muted tabular-nums">{formatTimestampBR(row.updated_at)}</TableCell>
            <TableCell className="w-12">
                <PeekButton row={row} selected={selected} onSelect={onSelect} />
            </TableCell>
        </TableRow>
    );
}

function CaseList({
    rows,
    areaLabels,
    selectedId,
    onSelect,
}: Omit<RowProps, 'row' | 'selected'> & {
    rows: CaseRow[];
    selectedId: number | null;
}) {
    return (
        <Table caption="Casos do escritório" captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>Processo</TableHeaderCell>
                    <TableHeaderCell>Cliente</TableHeaderCell>
                    <TableHeaderCell>Área</TableHeaderCell>
                    <TableHeaderCell>Responsável</TableHeaderCell>
                    <TableHeaderCell>Situação</TableHeaderCell>
                    <TableHeaderCell>Atualizado em</TableHeaderCell>
                    <TableHeaderCell>
                        <span className="sr-only">Resumo</span>
                    </TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {rows.map((row) => (
                    <CaseRowView
                        key={row.id}
                        row={row}
                        areaLabels={areaLabels}
                        selected={row.id === selectedId}
                        onSelect={onSelect}
                    />
                ))}
            </TableBody>
        </Table>
    );
}

/**
 * The case list with a peek panel. Selecting a row (click, or Enter/Space on its peek button)
 * opens the panel and moves focus to its heading; Escape or the close button dismisses it and
 * returns focus to that row's peek button.
 */
export default function CasesTable({ rows, areaLabels }: { rows: CaseRow[]; areaLabels: Record<string, string> }) {
    const [selectedId, setSelectedId] = useState<number | null>(null);
    const headingRef = useRef<HTMLHeadingElement>(null);
    const rootRef = useRef<HTMLDivElement>(null);
    const selected = rows.find((row) => row.id === selectedId) ?? null;

    useEffect(() => {
        if (selected) headingRef.current?.focus();
    }, [selected?.id]);

    const close = () => {
        const id = selectedId;
        setSelectedId(null);
        if (id !== null) rootRef.current?.querySelector<HTMLElement>(`[data-peek="${id}"]`)?.focus();
    };
    const onKeyDown = (event: KeyboardEvent) => {
        if (event.key === 'Escape' && selected) close();
    };

    return (
        // eslint-disable-next-line jsx-a11y/no-static-element-interactions -- Escape bubbles from inside the list or panel
        <div
            ref={rootRef}
            onKeyDown={onKeyDown}
            className={cn('grid gap-4', selected && 'xl:grid-cols-[minmax(0,1fr)_22rem]')}
        >
            <CaseList rows={rows} areaLabels={areaLabels} selectedId={selectedId} onSelect={setSelectedId} />
            {selected && <CasePreview row={selected} areaLabels={areaLabels} onClose={close} headingRef={headingRef} />}
        </div>
    );
}
