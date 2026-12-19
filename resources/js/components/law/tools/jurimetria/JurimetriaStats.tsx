import { jurimetriaText as t, outcomeLabels } from '../../../../i18n/jurimetria';
import { Card, Table, TableBody, TableCell, TableEmpty, TableHead, TableHeaderCell, TableRow } from '../../../ui';
import { days, type Group, integer, interval, pct, type Summary } from './types';

function Kpi({ label, value, extra }: { label: string; value: string; extra?: string }) {
    return (
        <Card surface="glass" className="p-4">
            <dl>
                <dt className="text-sm text-foreground-muted">{label}</dt>
                <dd className="mt-1 font-serif text-2xl text-foreground tabular-nums">{value}</dd>
                {extra && <dd className="text-xs text-foreground-muted">{extra}</dd>}
            </dl>
        </Card>
    );
}

/** Top-level KPI summary: the only glass on this page. */
export function TotalsKpis({ total }: { total: Summary }) {
    return (
        <>
            <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                <Kpi label={t.totals.n} value={integer.format(total.n)} />
                <Kpi
                    label={t.totals.success}
                    value={pct(total.success_bp)}
                    extra={`${t.columns.interval}: ${interval(total.success_low_bp, total.success_high_bp)}`}
                />
                <Kpi label={t.totals.settlement} value={pct(total.settlement_bp)} />
                <Kpi label={t.totals.days} value={days(total.average_days)} />
            </div>
            <p className="text-xs text-foreground-muted">{t.successHelp}</p>
        </>
    );
}

export function Distribution({ rows }: { rows: { outcome: string; n: number }[] }) {
    return (
        <section aria-labelledby="juri-distribuicao" className="space-y-2">
            <h2 id="juri-distribuicao" className="text-lg font-semibold text-foreground">
                {t.distribution}
            </h2>
            <ul className="grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
                {rows.map((row) => (
                    <li
                        key={row.outcome}
                        className="flex items-center justify-between rounded-control border border-border bg-surface px-3 py-2 text-sm text-foreground"
                    >
                        <span>{outcomeLabels[row.outcome] ?? row.outcome}</span>
                        <span className="font-semibold tabular-nums">{integer.format(row.n)}</span>
                    </li>
                ))}
            </ul>
        </section>
    );
}

const COLUMNS = [
    t.columns.group,
    t.columns.n,
    t.columns.success,
    t.columns.interval,
    t.columns.settlement,
    t.columns.days,
];

function GroupRow({ group }: { group: Group }) {
    return (
        <TableRow>
            <th scope="row" className="px-3 py-2 text-left font-normal">
                {group.label}
            </th>
            <TableCell className="px-3 py-2 tabular-nums">{integer.format(group.n)}</TableCell>
            <TableCell className="px-3 py-2 tabular-nums">{pct(group.success_bp)}</TableCell>
            <TableCell className="px-3 py-2 tabular-nums">
                {interval(group.success_low_bp, group.success_high_bp)}
            </TableCell>
            <TableCell className="px-3 py-2 tabular-nums">{pct(group.settlement_bp)}</TableCell>
            <TableCell className="px-3 py-2 tabular-nums">{days(group.average_days)}</TableCell>
        </TableRow>
    );
}

export function DimensionTable({ id, title, groups }: { id: string; title: string; groups: Group[] }) {
    return (
        <section aria-labelledby={id} className="space-y-2">
            <h2 id={id} className="text-lg font-semibold text-foreground">
                {title}
            </h2>
            <Table caption={title} captionHidden>
                <TableHead>
                    <tr>
                        {COLUMNS.map((label) => (
                            <TableHeaderCell key={label} className="px-3 normal-case">
                                {label}
                            </TableHeaderCell>
                        ))}
                    </tr>
                </TableHead>
                <TableBody>
                    {groups.length === 0 && <TableEmpty colSpan={6}>{t.noData}</TableEmpty>}
                    {groups.map((group) => (
                        <GroupRow key={group.key} group={group} />
                    ))}
                </TableBody>
            </Table>
        </section>
    );
}
