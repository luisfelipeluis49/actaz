import { Head, Link } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { collectionText as text } from '../../../i18n/finance-collection';
import { formatFinanceCents } from '../../../i18n/finance-money';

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
const table = 'min-w-[820px] w-full text-left text-sm';
const button =
    'inline-flex min-h-12 items-center justify-center rounded-md border border-slate-300 px-4 py-2 text-sm font-semibold hover:bg-slate-100';
const money = formatFinanceCents;
const datePtBr = (value: string) => {
    const [year, month, day] = value.split('-');
    return `${day}/${month}/${year}`;
};

export default function Aging({ firm, rows, totals, today }: Props) {
    const labels: Record<string, string> = {
        '1–30': text.bucket130,
        '31–60': text.bucket3160,
        '61–90': text.bucket6190,
        '>90': text.bucket90,
    };
    return (
        <ErpLayout firmName={firm.name} title={text.aging} compact>
            <Head title={`${text.aging} · ActaZ`} />
            <main className="mx-auto max-w-7xl space-y-6 p-2 sm:p-4">
                <header className="flex flex-wrap items-end justify-between gap-3">
                    <div>
                        <p className="text-sm text-slate-600">{text.financeSection}</p>
                        <h1 className="text-2xl font-semibold">{text.aging}</h1>
                        <p className="mt-1 text-sm">
                            {text.positionOn} {datePtBr(today)} · {text.timezoneRule}
                        </p>
                    </div>
                    <nav aria-label="Navegação do Financeiro" className="flex flex-wrap gap-2">
                        <Link className={button} href="/erp/financeiro">
                            {text.backToFinance}
                        </Link>
                        <Link className={button} href="/erp/financeiro/fluxo-de-caixa">
                            {text.cashFlow}
                        </Link>
                        <Link className={button} href="/erp/financeiro/indices">
                            {text.indices}
                        </Link>
                    </nav>
                </header>
                <section aria-label="Totais por faixa de atraso" className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                    {Object.entries(labels).map(([key, label]) => (
                        <article key={key} className="rounded-xl border border-slate-200 bg-white p-4">
                            <h2 className="text-sm font-medium text-slate-600">{label}</h2>
                            <p className="mt-2 text-xl font-semibold tabular-nums">{money(totals[key] ?? '0')}</p>
                        </article>
                    ))}
                </section>
                <section aria-labelledby="aging-list-title" className="space-y-3">
                    <h2 id="aging-list-title" className="text-lg font-semibold">
                        {text.agingTitles}
                    </h2>
                    <div
                        role="region"
                        aria-label="Tabela de inadimplência"
                        tabIndex={0}
                        className="max-w-full overflow-x-auto rounded-lg border border-slate-200"
                    >
                        <table className={table}>
                            <caption className="sr-only">
                                Títulos a receber vencidos e agrupados por faixa de atraso.
                            </caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    {[
                                        text.client,
                                        text.title,
                                        text.dueDate,
                                        text.daysLate,
                                        text.bucket,
                                        text.balanceDue,
                                    ].map((label) => (
                                        <th scope="col" key={label} className="p-3">
                                            {label}
                                        </th>
                                    ))}
                                </tr>
                            </thead>
                            <tbody>
                                {rows.map((row) => (
                                    <tr key={row.title_id} className="border-t">
                                        <th scope="row" className="p-3 font-medium">
                                            {row.client_name ?? 'Cliente'}
                                        </th>
                                        <td className="p-3">
                                            {row.description}
                                            {row.case_reference && (
                                                <p className="text-xs text-slate-600">{row.case_reference}</p>
                                            )}
                                        </td>
                                        <td className="p-3">{datePtBr(row.due_on)}</td>
                                        <td className="p-3 tabular-nums">{row.overdue_days}</td>
                                        <td className="p-3">{labels[row.bucket] ?? row.bucket}</td>
                                        <td className="p-3 tabular-nums font-semibold">
                                            {money(row.outstanding_cents)}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                        {rows.length === 0 && <p className="p-4 text-sm text-slate-600">{text.noRows}</p>}
                    </div>
                </section>
            </main>
        </ErpLayout>
    );
}
