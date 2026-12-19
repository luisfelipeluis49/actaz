import { Head, Link } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { collectionText as text } from '../../../i18n/finance-collection';
import { formatFinanceCents } from '../../../i18n/finance-money';
import { TableBody, TableCell, TableEmpty, TableRow } from '../../../components/ui';
import {
    FinanceTable,
    HeadRow,
    KpiCard,
    linkButton,
    PageHeader,
    rowHeaderClass,
    SectionTitle,
} from '../../../components/finance/part-a/shared';

type AgingRow = {
    title_id: number;
    client_name: string | null;
    due_on: string;
    overdue_days: number;
    bucket: string;
    outstanding_cents: string;
    description: string;
    case_reference: string | null;
};
type Props = { firm: { name: string }; rows: AgingRow[]; totals: Record<string, string>; today: string };
const money = formatFinanceCents;
const datePtBr = (value: string) => {
    const [year, month, day] = value.split('-');
    return `${day}/${month}/${year}`;
};
const bucketLabels = (): Record<string, string> => ({
    '1–30': text.bucket130,
    '31–60': text.bucket3160,
    '61–90': text.bucket6190,
    '>90': text.bucket90,
});

function AgingRowView({ row, labels }: { row: AgingRow; labels: Record<string, string> }) {
    return (
        <TableRow>
            <th scope="row" className={rowHeaderClass}>
                {row.client_name ?? 'Cliente'}
            </th>
            <TableCell>
                {row.description}
                {row.case_reference && <p className="text-xs text-foreground-muted">{row.case_reference}</p>}
            </TableCell>
            <TableCell className="tabular-nums">{datePtBr(row.due_on)}</TableCell>
            <TableCell className="tabular-nums">{row.overdue_days}</TableCell>
            <TableCell>{labels[row.bucket] ?? row.bucket}</TableCell>
            <TableCell className="font-semibold tabular-nums">{money(row.outstanding_cents)}</TableCell>
        </TableRow>
    );
}

function AgingTable({ rows, labels }: { rows: AgingRow[]; labels: Record<string, string> }) {
    const columns = [text.client, text.title, text.dueDate, text.daysLate, text.bucket, text.balanceDue];
    return (
        <FinanceTable
            label="Tabela de inadimplência"
            caption="Títulos a receber vencidos e agrupados por faixa de atraso."
            minWidth="min-w-[820px]"
        >
            <HeadRow labels={columns} />
            <TableBody>
                {rows.map((row) => (
                    <AgingRowView key={row.title_id} row={row} labels={labels} />
                ))}
                {rows.length === 0 && <TableEmpty colSpan={columns.length}>{text.noRows}</TableEmpty>}
            </TableBody>
        </FinanceTable>
    );
}

function AgingNav() {
    return (
        <>
            <Link className={linkButton} href="/erp/financeiro">
                {text.backToFinance}
            </Link>
            <Link className={linkButton} href="/erp/financeiro/fluxo-de-caixa">
                {text.cashFlow}
            </Link>
            <Link className={linkButton} href="/erp/financeiro/indices">
                {text.indices}
            </Link>
        </>
    );
}

export default function Aging({ firm, rows, totals, today }: Props) {
    const labels = bucketLabels();
    return (
        <ErpLayout firmName={firm.name} title={text.aging} compact>
            <Head title={`${text.aging} · ActaZ`} />
            <main className="mx-auto max-w-7xl space-y-6 p-2 sm:p-4">
                <PageHeader
                    eyebrow={text.financeSection}
                    title={text.aging}
                    navLabel="Navegação do Financeiro"
                    nav={<AgingNav />}
                >
                    <p className="text-sm text-foreground">
                        {text.positionOn} {datePtBr(today)} · {text.timezoneRule}
                    </p>
                </PageHeader>
                <section aria-label="Totais por faixa de atraso" className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                    {Object.entries(labels).map(([key, label]) => (
                        <KpiCard key={key} label={label} value={money(totals[key] ?? '0')} />
                    ))}
                </section>
                <section aria-labelledby="aging-list-title" className="space-y-3">
                    <SectionTitle id="aging-list-title">{text.agingTitles}</SectionTitle>
                    <AgingTable rows={rows} labels={labels} />
                </section>
            </main>
        </ErpLayout>
    );
}
