import { Link } from '@inertiajs/react';

import { FILING_BASE, filingText as t } from '../../../i18n/filingPackages';
import { Badge, Table, TableBody, TableCell, TableEmpty, TableHead, TableHeaderCell, TableRow } from '../../ui';
import { linkClass } from '../../deadlines/surface';
import { CourtBadge, DoubleCheckBadge, FilingStatusBadge, PreflightBadge } from './badges';
import type { PackageSummaryRow } from './types';

const COLUMNS = [
    t.table.title,
    t.table.court,
    t.table.kind,
    t.table.status,
    t.table.preflight,
    t.table.doubleCheck,
    t.table.protocol,
    t.table.actions,
];

function ProtocolCell({ row }: { row: PackageSummaryRow }) {
    if (!row.protocol_number) return <>{t.unknown}</>;
    return (
        <span className="flex flex-wrap items-center gap-1.5">
            <span>{row.protocol_number}</span>
            {row.protocol_unconfirmed && <Badge tone="warning">{t.table.unconfirmedProtocol}</Badge>}
        </span>
    );
}

function PackageRow({ row }: { row: PackageSummaryRow }) {
    const titleId = `filing-row-${row.id}`;
    return (
        <TableRow data-package-id={row.id}>
            <TableCell>
                <span id={titleId} className="block font-medium text-foreground">
                    {row.title}
                </span>
                <span className="flex flex-wrap items-center gap-2 text-xs text-foreground-muted">
                    {row.case_title}
                    {row.case_is_sealed && <Badge tone="warning">{t.sealed}</Badge>}
                </span>
            </TableCell>
            <TableCell>
                <CourtBadge label={row.court_label} code={row.court_code} system={row.court_system} />
                <span className="mt-1 block font-mono text-xs text-foreground-muted tabular-nums">
                    {row.cnj_number}
                </span>
            </TableCell>
            <TableCell>{row.petition_kind_label}</TableCell>
            <TableCell>
                <FilingStatusBadge status={row.status} label={row.status_label} />
            </TableCell>
            <TableCell>
                <PreflightBadge passed={row.preflight_passed} />
            </TableCell>
            <TableCell>
                <DoubleCheckBadge required={row.double_check_required} done={Boolean(row.double_checked_at)} />
            </TableCell>
            <TableCell className="font-mono tabular-nums">
                <ProtocolCell row={row} />
            </TableCell>
            <TableCell>
                <Link href={`${FILING_BASE}/${row.id}`} className={linkClass} aria-describedby={titleId}>
                    {t.table.open}
                </Link>
            </TableCell>
        </TableRow>
    );
}

export default function PackagesTable({ packages }: { packages: PackageSummaryRow[] }) {
    return (
        <Table caption={t.table.caption} captionHidden>
            <TableHead>
                <TableRow>
                    {COLUMNS.map((label) => (
                        <TableHeaderCell key={label}>{label}</TableHeaderCell>
                    ))}
                </TableRow>
            </TableHead>
            <TableBody>
                {packages.length === 0 ? (
                    <TableEmpty colSpan={COLUMNS.length}>{t.table.empty}</TableEmpty>
                ) : (
                    packages.map((row) => <PackageRow key={row.id} row={row} />)
                )}
            </TableBody>
        </Table>
    );
}
