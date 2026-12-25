import { Link } from '@inertiajs/react';
import type { MouseEvent, ReactNode } from 'react';

import { Thumb, type ThumbTrail } from '@/components/motion';
import { Avatar, cn, TableCell, TableRow } from '@/components/ui';

import {
    caseTypeLabels,
    clientPoloShortLabels,
    daysAgoBR,
    formatTimestampBR,
    labelFor,
    shortAreaName,
} from '../../../i18n/cases';
import { missingCaseNumber } from '../../../i18n/unreadable';
import CaseStatusBadge from '../../erp/CaseStatusBadge';
import SealedBadge from '../SealedBadge';
import { type ColumnName, COLUMNS } from './columns';
import { SidePanelIcon } from './icons';

export interface CaseRow {
    id: number;
    title: string;
    case_type: string;
    case_number: string | null;
    has_unreadable_text?: boolean;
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

/** The number and the court of a lawsuit; the kind and the subject of anything else. */
function Reference({ row }: { row: CaseRow }) {
    if (row.case_type !== 'judicial') {
        return <>{[labelFor(caseTypeLabels, row.case_type), row.subject].filter(Boolean).join(' · ')}</>;
    }
    return (
        <>
            {row.case_number ? (
                <span className="font-mono">{row.case_number}</span>
            ) : (
                missingCaseNumber(row.has_unreadable_text)
            )}
            {row.court && ` · ${row.court}`}
        </>
    );
}

function CaseCell({ row, trail }: { row: CaseRow; trail: ThumbTrail | null }) {
    return (
        <TableCell className="relative">
            {trail && <Thumb trail={trail} className="absolute inset-y-0 left-0 w-[3px] bg-highlight" />}
            <Link
                href={`/erp/juridico/cases/${row.id}`}
                title={row.title}
                className="ax-focus-ring block w-fit max-w-full truncate rounded-control font-medium text-foreground underline-offset-2 hover:underline"
            >
                {row.title}
            </Link>
            <div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-foreground-muted">
                <span className="max-w-full truncate">
                    <Reference row={row} />
                </span>
                {row.is_sealed && <SealedBadge />}
            </div>
        </TableCell>
    );
}

/** A column that may close: its words are gone before they would be cut. */
function Cell({ name, title, children }: { name: ColumnName; title?: string | null; children: ReactNode }) {
    return (
        <TableCell className="overflow-hidden text-foreground-muted">
            <div
                title={title ?? undefined}
                className={cn('truncate transition-opacity duration-150', COLUMNS[name].words)}
            >
                {children}
            </div>
        </TableCell>
    );
}

function ClientCell({ row }: { row: CaseRow }) {
    return (
        <Cell name="client" title={row.client_name}>
            <span className={cn(row.client_name && 'text-foreground')}>{row.client_name ?? 'Sem cliente'}</span>
            {row.client_polo && (
                <span className="mt-0.5 block text-xs">{labelFor(clientPoloShortLabels, row.client_polo)}</span>
            )}
        </Cell>
    );
}

function ResponsibleCell({ name }: { name: string | null }) {
    return (
        <Cell name="responsible" title={name}>
            {name ? (
                <span className="flex items-center gap-2">
                    <Avatar name={name} />
                    <span className="truncate">{name}</span>
                </span>
            ) : (
                '—'
            )}
        </Cell>
    );
}

function PeekButton({ row, pressed, onPress }: { row: CaseRow; pressed: boolean; onPress: () => void }) {
    return (
        <button
            type="button"
            data-peek={row.id}
            aria-label={`Resumo de ${row.title}`}
            aria-pressed={pressed}
            onClick={onPress}
            className="ax-focus-ring inline-flex size-8 cursor-pointer items-center justify-center rounded-pill text-foreground-muted transition-colors hover:bg-foreground/7 hover:text-foreground aria-pressed:bg-highlight aria-pressed:text-highlight-foreground"
        >
            <SidePanelIcon />
        </button>
    );
}

export type CaseRowProps = {
    row: CaseRow;
    areaLabels: Record<string, string>;
    /** Where the mark of the row on show was last seen; `null` for every other row. */
    trail: ThumbTrail | null;
    onShow: () => void;
    onClose: () => void;
};

export function CaseRowView({ row, areaLabels, trail, onShow, onClose }: CaseRowProps) {
    const shown = trail !== null;
    /* The whole row is a convenience for the mouse; the keyboard has the button at its end. */
    const onRowClick = (event: MouseEvent<HTMLTableRowElement>) => {
        if (!(event.target as HTMLElement).closest('a,button')) onShow();
    };
    const area = row.practice_area && labelFor(areaLabels, row.practice_area);
    return (
        <TableRow
            onClick={onRowClick}
            className={cn('cursor-pointer scroll-mt-20 scroll-mb-6', shown && 'bg-highlight/10 hover:bg-highlight/14!')}
        >
            <CaseCell row={row} trail={trail} />
            <ClientCell row={row} />
            <Cell name="area" title={area}>
                {area ? shortAreaName(area) : '—'}
            </Cell>
            <ResponsibleCell name={row.responsible_name} />
            <Cell name="status">
                <CaseStatusBadge status={row.status} />
            </Cell>
            <Cell name="updated" title={formatTimestampBR(row.updated_at)}>
                <time dateTime={row.updated_at}>{daysAgoBR(row.updated_at)}</time>
            </Cell>
            <TableCell className="text-right">
                <PeekButton row={row} pressed={shown} onPress={shown ? onClose : onShow} />
            </TableCell>
        </TableRow>
    );
}
