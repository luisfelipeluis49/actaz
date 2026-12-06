import { Head, Link } from '@inertiajs/react';
import type { FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { collectionText as text } from '../../../i18n/finance-collection';
import { formatFinanceCents } from '../../../i18n/finance-money';

type Account = { id: number; name: string; active: boolean };
type FlowRow = {
    period: string;
    bucket: string;
    realized_in_cents: string;
    realized_out_cents: string;
    projected_in_cents: string;
    projected_out_cents: string;
    personal_expense_cents: string;
    running_balance_cents: string;
};
type Props = {
    firm: { name: string };
    rows: FlowRow[];
    accounts: Account[];
    filters: { from: string; until: string; grouping: string; account_id: number | null };
};
const money = formatFinanceCents;
const field = 'min-h-12 rounded-md border border-slate-300 bg-white px-3 py-2 text-base';
const button =
    'inline-flex min-h-12 items-center justify-center rounded-md border border-slate-300 px-4 py-2 text-sm font-semibold hover:bg-slate-100';
const table = 'min-w-[980px] w-full text-left text-sm';

export default function CashFlow({ firm, rows, accounts, filters }: Props) {
    function submit(event: FormEvent<HTMLFormElement>) {
        const form = event.currentTarget;
        const from = form.elements.namedItem('from') as HTMLInputElement;
        const until = form.elements.namedItem('until') as HTMLInputElement;
        if (from.value > until.value) {
            event.preventDefault();
            until.setCustomValidity(text.invalidRange);
            until.reportValidity();
        } else until.setCustomValidity('');
    }
    const query = new URLSearchParams({ from: filters.from, until: filters.until, grouping: filters.grouping });
    if (filters.account_id) query.set('account_id', String(filters.account_id));
    return (
        <ErpLayout firmName={firm.name} title={text.cashFlow} compact>
            <Head title={`${text.cashFlow} · ActaZ`} />
            <main className="mx-auto max-w-7xl space-y-6 p-2 sm:p-4">
                <header className="flex flex-wrap items-end justify-between gap-3">
                    <div>
                        <p className="text-sm text-slate-600">{text.financeSection}</p>
                        <h1 className="text-2xl font-semibold">{text.cashFlow}</h1>
                        <p className="mt-1 text-sm text-slate-700">{text.cashFlowDescription}</p>
                    </div>
                    <nav aria-label="Navegação do Financeiro" className="flex flex-wrap gap-2">
                        <Link className={button} href="/erp/financeiro">
                            {text.backToFinance}
                        </Link>
                        <Link className={button} href="/erp/financeiro/inadimplencia">
                            {text.aging}
                        </Link>
                        <Link className={button} href="/erp/financeiro/indices">
                            {text.indices}
                        </Link>
                        <a className={button} href={`/erp/financeiro/fluxo-de-caixa.csv?${query}`}>
                            {text.export}
                        </a>
                    </nav>
                </header>
                <search>
                    <form
                        action="/erp/financeiro/fluxo-de-caixa"
                        method="get"
                        onSubmit={submit}
                        aria-label="Filtros de fluxo de caixa"
                        className="flex flex-wrap items-end gap-3 rounded-xl border border-slate-200 bg-white p-4"
                    >
                        <div className="grid gap-1">
                            <label htmlFor="cash-from" className="text-sm font-medium">
                                {text.from}
                            </label>
                            <input
                                id="cash-from"
                                name="from"
                                type="date"
                                required
                                className={field}
                                defaultValue={filters.from}
                            />
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="cash-until" className="text-sm font-medium">
                                {text.until}
                            </label>
                            <input
                                id="cash-until"
                                name="until"
                                type="date"
                                required
                                className={field}
                                defaultValue={filters.until}
                            />
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="cash-group" className="text-sm font-medium">
                                {text.grouping}
                            </label>
                            <select id="cash-group" name="grouping" className={field} defaultValue={filters.grouping}>
                                <option value="day">{text.day}</option>
                                <option value="week">{text.week}</option>
                                <option value="month">{text.month}</option>
                            </select>
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="cash-account" className="text-sm font-medium">
                                {text.account}
                            </label>
                            <select
                                id="cash-account"
                                name="account_id"
                                className={field}
                                defaultValue={filters.account_id ?? ''}
                            >
                                <option value="">{text.allAccounts}</option>
                                {accounts.map((account) => (
                                    <option key={account.id} value={account.id}>
                                        {account.name}
                                    </option>
                                ))}
                            </select>
                        </div>
                        <button type="submit" className={button}>
                            {text.apply}
                        </button>
                    </form>
                </search>
                <section aria-label={text.cashFlow}>
                    <div
                        role="region"
                        aria-label="Tabela do fluxo de caixa"
                        tabIndex={0}
                        className="max-w-full overflow-x-auto rounded-lg border border-slate-200"
                    >
                        <table className={table}>
                            <caption className="sr-only">
                                Fluxo de caixa realizado e projetado, valores em reais.
                            </caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    {[
                                        text.period,
                                        text.bucket,
                                        text.realizedIn,
                                        text.realizedOut,
                                        text.projectedIn,
                                        text.projectedOut,
                                        text.personal,
                                        text.balance,
                                    ].map((label) => (
                                        <th scope="col" key={label} className="p-3">
                                            {label}
                                        </th>
                                    ))}
                                </tr>
                            </thead>
                            <tbody>
                                {rows.map((row, index) => (
                                    <tr key={`${row.period}-${row.bucket}-${index}`} className="border-t">
                                        <th scope="row" className="p-3 font-medium">
                                            {row.period}
                                        </th>
                                        <td className="p-3">{row.bucket}</td>
                                        <td className="p-3 tabular-nums">{money(row.realized_in_cents)}</td>
                                        <td className="p-3 tabular-nums">{money(row.realized_out_cents)}</td>
                                        <td className="p-3 tabular-nums">{money(row.projected_in_cents)}</td>
                                        <td className="p-3 tabular-nums">{money(row.projected_out_cents)}</td>
                                        <td className="p-3 tabular-nums">{money(row.personal_expense_cents)}</td>
                                        <td className="p-3 tabular-nums font-semibold">
                                            {money(row.running_balance_cents)}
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
