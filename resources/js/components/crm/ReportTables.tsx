import type { ReactNode } from 'react';
import { contactSources, lossReasons, practiceAreas, reportText } from '../../i18n/crm';
import { cn, Table, TableBody, TableCell, TableEmpty, TableHead, TableHeaderCell, TableRow } from '../ui';
import { formatConversion, formatMonth } from './report-format.js';

type Conversion = { conversion_bp: number | null };
type Outcomes = { won: number; lost: number };

export interface CrmReport {
    totals: { created: number; won: number; lost: number; open: number; conversion_bp: number | null };
    by_month: ({ month: string; created: number } & Outcomes)[];
    by_area: ({ area: string; created: number } & Outcomes & Conversion)[];
    by_loss_reason: { loss_reason: string; count: number }[];
    by_lawyer: ({ kind: 'member' | 'unassigned' | 'removed'; name: string | null } & Outcomes & Conversion)[];
    by_channel: ({ channel: string | null; created: number } & Outcomes & Conversion)[];
}

/** Formats a conversion value, with the pt-BR "no outcome" label for null. */
export function conversion(bp: number | null): string {
    return formatConversion(bp, reportText.noOutcome);
}

function lawyerLabel(row: CrmReport['by_lawyer'][number]): string {
    if (row.kind === 'unassigned') return reportText.unassigned;
    if (row.kind === 'removed') return reportText.removedMember;
    return row.name ?? reportText.removedMember;
}

function channelLabel(channel: string | null): string {
    if (channel === null) return reportText.noSource;
    return contactSources[channel] ?? channel;
}

type Row = { key: string; label: ReactNode; values: ReactNode[] };

/** One report table: a row-header column plus right-aligned numeric columns. Always solid. */
function ReportTable({ caption, columns, rows }: { caption: string; columns: string[]; rows: Row[] }) {
    return (
        <Table caption={caption} className="min-w-full">
            <TableHead>
                <tr>
                    {columns.map((column, index) => (
                        <TableHeaderCell key={column} className={cn(index > 0 && 'text-right')}>
                            {column}
                        </TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {rows.length === 0 && <TableEmpty colSpan={columns.length}>{reportText.empty}</TableEmpty>}
                {rows.map((row) => (
                    <TableRow key={row.key}>
                        <th scope="row" className="px-4 py-3 text-left font-normal text-foreground">
                            {row.label}
                        </th>
                        {row.values.map((value, index) => (
                            <TableCell key={index} className="text-right tabular-nums">
                                {value}
                            </TableCell>
                        ))}
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

const outcomeColumns = [reportText.created, reportText.won, reportText.lost];

function monthAndAreaTables(report: CrmReport) {
    return (
        <>
            <ReportTable
                caption={reportText.byMonth}
                columns={[reportText.month, ...outcomeColumns]}
                rows={report.by_month.map((row) => ({
                    key: row.month,
                    label: formatMonth(row.month),
                    values: [row.created, row.won, row.lost],
                }))}
            />
            <ReportTable
                caption={reportText.byArea}
                columns={[reportText.areaColumn, ...outcomeColumns, reportText.conversion]}
                rows={report.by_area.map((row) => ({
                    key: row.area,
                    label: practiceAreas[row.area as keyof typeof practiceAreas] ?? row.area,
                    values: [row.created, row.won, row.lost, conversion(row.conversion_bp)],
                }))}
            />
        </>
    );
}

function outcomeTables(report: CrmReport) {
    return (
        <>
            <ReportTable
                caption={reportText.byLossReason}
                columns={[reportText.reason, reportText.count]}
                rows={report.by_loss_reason.map((row) => ({
                    key: row.loss_reason,
                    label: lossReasons[row.loss_reason as keyof typeof lossReasons] ?? row.loss_reason,
                    values: [row.count],
                }))}
            />
            <ReportTable
                caption={reportText.byLawyer}
                columns={[reportText.lawyer, reportText.won, reportText.lost, reportText.conversion]}
                rows={report.by_lawyer.map((row) => ({
                    key: `${row.kind}:${row.name ?? ''}`,
                    label: lawyerLabel(row),
                    values: [row.won, row.lost, conversion(row.conversion_bp)],
                }))}
            />
        </>
    );
}

export function ReportTables({ report }: { report: CrmReport }) {
    return (
        <>
            {monthAndAreaTables(report)}
            {outcomeTables(report)}
            <ReportTable
                caption={reportText.byChannel}
                columns={[reportText.channel, ...outcomeColumns, reportText.conversion]}
                rows={report.by_channel.map((row) => ({
                    key: row.channel ?? 'none',
                    label: channelLabel(row.channel),
                    values: [row.created, row.won, row.lost, conversion(row.conversion_bp)],
                }))}
            />
        </>
    );
}
