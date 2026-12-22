import { Head, Link } from '@inertiajs/react';
import type { FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { financeText as text } from '../../../i18n/finance';
import { formatFinanceCents } from '../../../i18n/finance-money';
import { Button, buttonClasses, Card, TableBody, TableCell, TableEmpty, TableRow } from '../../../components/ui';
import { MonthRangeFields } from '../../../components/finance/part-a/MonthRangeFields';
import {
    FinanceTable,
    HeadRow,
    KpiCard,
    rowHeaderClass,
    SectionTitle,
} from '../../../components/finance/part-a/shared';

type BookRow = { category_code: string; category_name: string; direction: string; total_cents: string };
type Props = {
    firm: { name: string };
    recognition: string;
    filters: { from: string; until: string };
    rows: BookRow[];
    receipts_total: string;
    payments_total: string;
};
const cents = formatFinanceCents;

function blockInvalid(event: FormEvent<HTMLFormElement>) {
    const from = event.currentTarget.elements.namedItem('from') as HTMLInputElement;
    const until = event.currentTarget.elements.namedItem('until') as HTMLInputElement;
    if (from.value > until.value) {
        event.preventDefault();
        until.setCustomValidity(text.ui.invalidRange);
        until.reportValidity();
    } else {
        until.setCustomValidity('');
    }
}

function BookFilters({ filters }: { filters: Props['filters'] }) {
    return (
        <Card className="p-5">
            <form
                action="/erp/financeiro/livro-caixa"
                method="get"
                onSubmit={blockInvalid}
                aria-labelledby="book-filters-title"
                className="flex flex-wrap items-end gap-4"
            >
                <SectionTitle id="book-filters-title" className="basis-full" size="lg">
                    {text.ui.bookRange}
                </SectionTitle>
                <MonthRangeFields
                    prefix="book"
                    from={filters.from}
                    until={filters.until}
                    fromLabel={text.ui.from}
                    untilLabel={text.ui.until}
                />
                <Button type="submit">{text.ui.apply}</Button>
            </form>
        </Card>
    );
}

function BookTable({ rows }: { rows: BookRow[] }) {
    return (
        <FinanceTable label={text.ui.bookTable} caption={text.ui.bookCaption} minWidth="min-w-[600px]">
            <HeadRow labels={[text.ui.category, text.ui.code, text.ui.direction, text.ui.totalCents]} />
            <TableBody>
                {rows.map((row) => (
                    <TableRow key={`${row.category_code}-${row.direction}`}>
                        <th scope="row" className={rowHeaderClass}>
                            {row.category_name}
                        </th>
                        <TableCell>{row.category_code}</TableCell>
                        <TableCell>{row.direction === 'entrada' ? text.ui.incoming : text.ui.outgoing}</TableCell>
                        <TableCell className="tabular-nums">{cents(row.total_cents)}</TableCell>
                    </TableRow>
                ))}
                {rows.length === 0 && <TableEmpty colSpan={4}>{text.empty}</TableEmpty>}
            </TableBody>
        </FinanceTable>
    );
}

function BookActions({ filters }: { filters: Props['filters'] }) {
    const query = `from=${encodeURIComponent(filters.from)}&until=${encodeURIComponent(filters.until)}`;
    return (
        <a className={buttonClasses('secondary')} href={`/erp/financeiro/livro-caixa.csv?${query}`}>
            {text.exportCsv}
        </a>
    );
}

const back = (
    <Link
        className="ax-focus-ring rounded-control underline underline-offset-4"
        href="/erp/financeiro/livros-e-relatorios"
    >
        ← Livros e relatórios
    </Link>
);

export default function FinanceBook({ firm, recognition, filters, rows, receipts_total, payments_total }: Props) {
    return (
        <ErpLayout
            firmName={firm.name}
            title={text.book}
            lead={back}
            description={text.ui.bookDescription}
            actions={<BookActions filters={filters} />}
        >
            <Head title={`${text.book} · ActaZ`} />
            <div className="space-y-6">
                <p className="text-sm font-medium text-foreground">
                    Base de reconhecimento ativa: {recognition === 'caixa' ? 'Caixa' : 'Competência'}.
                </p>
                <BookFilters filters={filters} />
                <section aria-labelledby="book-totals-title" className="grid gap-4 sm:grid-cols-2">
                    <h2 id="book-totals-title" className="sr-only">
                        {text.ui.totals}
                    </h2>
                    <KpiCard as="h3" label={text.ui.receipts} value={cents(receipts_total)} />
                    <KpiCard as="h3" label={text.ui.payments} value={cents(payments_total)} />
                </section>
                <section aria-labelledby="book-table-title" className="space-y-3">
                    <SectionTitle id="book-table-title">{text.ui.byCategory}</SectionTitle>
                    <BookTable rows={rows} />
                </section>
            </div>
        </ErpLayout>
    );
}
