import { reportsText } from '../../../i18n/relatorios';
import { Card, Table, TableBody, TableCell, TableEmpty, TableHead, TableHeaderCell, TableRow } from '../../ui';
import { cellText, formatValue, type Metric, type Report, tabLabel } from './format';

/** Summary KPIs: top-level figures, so they may use the glass material. */
export function MetricsGrid({ metrics }: { metrics: Metric[] }) {
    return (
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
            {metrics.map((metric) => (
                <Card key={metric.label} surface="glass" className="p-4">
                    <dl>
                        <dt className="text-sm text-foreground">{metric.label}</dt>
                        <dd className="mt-1 font-serif text-2xl text-foreground tabular-nums">
                            {formatValue(metric.value, metric.format)}
                        </dd>
                    </dl>
                </Card>
            ))}
        </div>
    );
}

/** Report rows: always a solid table. The first cell of each row is its header. */
export function ReportTable({ report, tab }: { report: Report; tab: string }) {
    return (
        <Table caption={tabLabel(tab)} captionHidden className="min-w-full">
            <TableHead>
                <tr>
                    {report.columns.map((column) => (
                        <TableHeaderCell key={column.label}>{column.label}</TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {report.rows.length === 0 && (
                    <TableEmpty colSpan={report.columns.length}>{reportsText.noData}</TableEmpty>
                )}
                {report.rows.map((row, rowIndex) => (
                    <TableRow key={rowIndex}>
                        {row.map((value, cellIndex) => {
                            const column = report.columns[cellIndex];
                            return cellIndex === 0 ? (
                                <th key={cellIndex} scope="row" className="px-4 py-3 text-left align-top font-normal">
                                    {cellText(value, column, tab === 'perdas')}
                                </th>
                            ) : (
                                <TableCell key={cellIndex} className="tabular-nums">
                                    {formatValue(value, column.format)}
                                </TableCell>
                            );
                        })}
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}
