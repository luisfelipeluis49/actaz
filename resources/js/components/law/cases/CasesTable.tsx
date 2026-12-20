import { Link } from '@inertiajs/react';

import { Badge, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '@/components/ui';

import { caseTypeLabels, clientPoloShortLabels, formatTimestampBR, labelFor } from '../../../i18n/cases';
import CaseStatusBadge from '../../erp/CaseStatusBadge';
import SealedBadge from '../SealedBadge';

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

function CaseRowView({ row, areaLabels }: { row: CaseRow; areaLabels: Record<string, string> }) {
    return (
        <TableRow>
            <TableCell>
                <Link
                    href={`/erp/juridico/cases/${row.id}`}
                    className="ax-focus-ring rounded-control font-medium text-foreground underline-offset-2 hover:underline"
                >
                    {row.title}
                </Link>
                {row.is_sealed && (
                    <span className="ml-2">
                        <SealedBadge />
                    </span>
                )}
                <p className="mt-0.5 text-xs text-foreground-muted">
                    {labelFor(caseTypeLabels, row.case_type)}
                    {' · '}
                    {row.case_type === 'judicial' ? (row.case_number ?? 'Sem número CNJ') : (row.subject ?? '—')}
                </p>
            </TableCell>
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
        </TableRow>
    );
}

/** The firm's case list: a solid, plain table (no per-row state) to keep INP/LCP low. */
export default function CasesTable({ rows, areaLabels }: { rows: CaseRow[]; areaLabels: Record<string, string> }) {
    return (
        <Table caption="Casos do escritório" captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>Caso</TableHeaderCell>
                    <TableHeaderCell>Cliente</TableHeaderCell>
                    <TableHeaderCell>Área</TableHeaderCell>
                    <TableHeaderCell>Responsável</TableHeaderCell>
                    <TableHeaderCell>Situação</TableHeaderCell>
                    <TableHeaderCell>Atualizado em</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {rows.map((row) => (
                    <CaseRowView key={row.id} row={row} areaLabels={areaLabels} />
                ))}
            </TableBody>
        </Table>
    );
}
