import { Head } from '@inertiajs/react';
import type { FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { financeText as text } from '../../../i18n/finance';
import { formatFinanceCents } from '../../../i18n/finance-money';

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
const table = 'min-w-[600px] w-full text-left text-sm';
const input = 'min-h-10 rounded-md border border-slate-300 bg-white px-3 py-2 text-sm';
const button =
    'inline-flex min-h-10 items-center rounded-md bg-slate-900 px-4 py-2 text-sm font-semibold text-white hover:bg-slate-700';

export default function FinanceBook({ firm, recognition, filters, rows, receipts_total, payments_total }: Props) {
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
    const query = `from=${encodeURIComponent(filters.from)}&until=${encodeURIComponent(filters.until)}`;
    return (
        <ErpLayout firmName={firm.name} title={text.book} compact>
            <Head title={`${text.book} · ActaZ`} />
            <main className="mx-auto max-w-5xl space-y-6">
                <p className="text-sm font-medium text-slate-700">
                    Base de reconhecimento ativa: {recognition === 'caixa' ? 'Caixa' : 'Competência'}.
                </p>
                <p className="text-sm text-slate-700">{text.ui.bookDescription}</p>
                <form
                    action="/erp/financeiro/livro-caixa"
                    method="get"
                    onSubmit={blockInvalid}
                    aria-labelledby="book-filters-title"
                    className="flex flex-wrap items-end gap-4 rounded-xl border border-slate-200 bg-white p-5"
                >
                    <h2 id="book-filters-title" className="basis-full text-base font-semibold">
                        {text.ui.bookRange}
                    </h2>
                    <div className="grid gap-1">
                        <label htmlFor="book-from" className="text-sm font-medium">
                            {text.ui.from}
                        </label>
                        <input
                            id="book-from"
                            name="from"
                            type="month"
                            required
                            className={input}
                            defaultValue={filters.from}
                        />
                    </div>
                    <div className="grid gap-1">
                        <label htmlFor="book-until" className="text-sm font-medium">
                            {text.ui.until}
                        </label>
                        <input
                            id="book-until"
                            name="until"
                            type="month"
                            required
                            className={input}
                            defaultValue={filters.until}
                        />
                    </div>
                    <button type="submit" className={button}>
                        {text.ui.apply}
                    </button>
                    <a className={button} href={`/erp/financeiro/livro-caixa.csv?${query}`}>
                        {text.exportCsv}
                    </a>
                </form>
                <section aria-labelledby="book-totals-title" className="grid gap-4 sm:grid-cols-2">
                    <h2 id="book-totals-title" className="sr-only">
                        {text.ui.totals}
                    </h2>
                    <article className="rounded-xl border border-slate-200 bg-white p-5">
                        <h3 className="text-sm font-medium text-slate-600">{text.ui.receipts}</h3>
                        <p className="mt-2 text-xl font-semibold tabular-nums">{cents(receipts_total)}</p>
                    </article>
                    <article className="rounded-xl border border-slate-200 bg-white p-5">
                        <h3 className="text-sm font-medium text-slate-600">{text.ui.payments}</h3>
                        <p className="mt-2 text-xl font-semibold tabular-nums">{cents(payments_total)}</p>
                    </article>
                </section>
                <section aria-labelledby="book-table-title" className="space-y-3">
                    <h2 id="book-table-title" className="text-lg font-semibold">
                        {text.ui.byCategory}
                    </h2>
                    <div
                        className="overflow-x-auto rounded-lg border border-slate-200"
                        role="region"
                        aria-label={text.ui.bookTable}
                        tabIndex={0}
                    >
                        <table className={table}>
                            <caption className="sr-only">{text.ui.bookCaption}</caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        {text.ui.category}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.code}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.direction}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.totalCents}
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {rows.map((row) => (
                                    <tr key={`${row.category_code}-${row.direction}`} className="border-t">
                                        <th scope="row" className="p-3 font-medium">
                                            {row.category_name}
                                        </th>
                                        <td className="p-3">{row.category_code}</td>
                                        <td className="p-3">
                                            {row.direction === 'entrada' ? text.ui.incoming : text.ui.outgoing}
                                        </td>
                                        <td className="p-3 tabular-nums">{cents(row.total_cents)}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                        {rows.length === 0 && <p className="p-4 text-sm text-slate-600">{text.empty}</p>}
                    </div>
                </section>
            </main>
        </ErpLayout>
    );
}
