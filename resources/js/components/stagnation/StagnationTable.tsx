import { Link } from '@inertiajs/react';

import { Button, Table, TableBody, TableCell, TableEmpty, TableHead, TableHeaderCell, TableRow } from '@/components/ui';

import { formatPlainDateBR } from '../deadlines/CalculationTrail';
import { textLinkClass } from '../law/cases/links';
import { stagnationAlertMessage, stagnationStrings as t } from '../../i18n/stagnation';
import type { StagnationAlertRow } from './types';

interface Props {
    rows: StagnationAlertRow[];
    total: number;
    areaLabel: (slug: string | null) => string;
    onDismiss: (row: StagnationAlertRow) => void;
}

function CaseCell({ row, areaLabel }: { row: StagnationAlertRow; areaLabel: Props['areaLabel'] }) {
    const dismissed = row.status === 'dismissed';
    return (
        <TableCell>
            <Link href={`/erp/juridico/cases/${row.legal_case_id}`} className={textLinkClass}>
                {row.case_title}
            </Link>
            {row.case_number && (
                <span className="block font-mono text-xs text-foreground-muted tabular-nums">{row.case_number}</span>
            )}
            <span className="block text-xs text-foreground-muted">{areaLabel(row.practice_area)}</span>
            <span className="mt-1 block text-xs font-medium text-foreground">{t.kinds[row.kind] ?? row.kind}</span>
            {row.kind !== 'threshold' && (
                <span className="block text-xs text-warning-emphasis">
                    {stagnationAlertMessage(row, formatPlainDateBR)}
                </span>
            )}
            {dismissed && row.dismissed_reason && (
                <span className="mt-1 block text-xs text-foreground-muted">{row.dismissed_reason}</span>
            )}
            {dismissed && row.dismissed_until && (
                <span className="block text-xs text-foreground-muted">
                    {t.dismissedUntil(formatPlainDateBR(row.dismissed_until))}
                </span>
            )}
        </TableCell>
    );
}

function AlertRow({ row, areaLabel, onDismiss }: Omit<Props, 'rows' | 'total'> & { row: StagnationAlertRow }) {
    return (
        <TableRow>
            <CaseCell row={row} areaLabel={areaLabel} />
            <TableCell>{row.responsible_name ?? t.noResponsible}</TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">{formatPlainDateBR(row.last_movement_on)}</TableCell>
            <TableCell className="font-semibold whitespace-nowrap text-warning-emphasis tabular-nums">
                {t.daysValue(row.days_without_movement)}
            </TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">{t.daysValue(row.threshold_days)}</TableCell>
            <TableCell className="text-right">
                {row.can_dismiss && (
                    <Button variant="secondary" size="sm" onClick={() => onDismiss(row)}>
                        {t.dismiss}
                        <span className="sr-only">: {row.case_title}</span>
                    </Button>
                )}
            </TableCell>
        </TableRow>
    );
}

/** Stalled-case alerts (#31, #106) on a solid table. */
export default function StagnationTable({ rows, total, areaLabel, onDismiss }: Props) {
    return (
        <Table caption={`${t.title} (${total})`} captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>{t.columns.case}</TableHeaderCell>
                    <TableHeaderCell>{t.columns.responsible}</TableHeaderCell>
                    <TableHeaderCell>{t.lastMovementOrMilestone}</TableHeaderCell>
                    <TableHeaderCell>{t.columns.days}</TableHeaderCell>
                    <TableHeaderCell>{t.columns.threshold}</TableHeaderCell>
                    <TableHeaderCell>
                        <span className="sr-only">{t.columns.actions}</span>
                    </TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {rows.length === 0 && <TableEmpty colSpan={6}>{t.empty}</TableEmpty>}
                {rows.map((row) => (
                    <AlertRow key={row.id} row={row} areaLabel={areaLabel} onDismiss={onDismiss} />
                ))}
            </TableBody>
        </Table>
    );
}
