import { Head, Link, router } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatFinanceCents } from '../../../i18n/finance-money.js';
import { formatIsoDateBR } from '../../../i18n/cases';
import { clientFundsText as text } from '../../../i18n/client-funds';

type Statement = {
    id: number;
    year: number;
    number: number;
    contact_id: number;
    client_name: string;
    gross_cents: string;
    fees_cents: string;
    expenses_cents: string;
    tax_cents: string;
    net_cents: string;
    transferred_on: string;
    proof_reference: string;
    tax_description: string | null;
    reversed: boolean;
};
type Item = {
    receipt_id: number;
    origin: string;
    cleared_on: string;
    legal_case_id: number | null;
    case_reference: string | null;
    gross_cents: string;
    fee_cents: string;
    expense_cents: string;
    tax_cents: string;
    net_cents: string;
    authorization_kind: string | null;
    authorization_reference: string | null;
    authorization_clause: string | null;
    authorization_signed_on: string | null;
};
type Expense = {
    expense_id: number;
    amount_cents: string;
    legal_case_id: number;
    case_reference: string | null;
    category_name: string;
    description: string;
    incurred_on: string;
    proof_reference: string | null;
};
type Props = { firm: { name: string }; statement: Statement; items: Item[]; expenses: Expense[]; can_manage: boolean };
const money = formatFinanceCents;

export default function ClientFundStatementPage({ firm, statement, items, expenses, can_manage }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={text.statement} compact>
            <Head title={`Prestação ${statement.year}/${String(statement.number).padStart(4, '0')} · ActaZ`} />
            <main className="mx-auto max-w-5xl space-y-6">
                <nav aria-label={text.financeNavigation}>
                    <Link className="underline" href="/erp/financeiro/valores-de-terceiros">
                        {text.backToClientFunds}
                    </Link>
                </nav>
                <header className="space-y-2">
                    <p className="text-sm text-slate-600">
                        {text.statementFor} · {firm.name}
                    </p>
                    <h1 className="text-2xl font-semibold">
                        Nº {statement.year}/{String(statement.number).padStart(4, '0')}
                    </h1>
                    <p>
                        {text.client}: {statement.client_name}
                    </p>
                    <p>
                        {text.transferDate} {formatIsoDateBR(statement.transferred_on)} · {text.transferProof}:{' '}
                        {statement.proof_reference}
                    </p>
                    {statement.reversed ? (
                        <p role="status" className="font-semibold text-rose-700">
                            {text.statementReversed}
                        </p>
                    ) : null}
                </header>
                {can_manage && !statement.reversed ? (
                    <form
                        className="space-y-3 rounded-lg border border-rose-200 p-4"
                        onSubmit={(event) => {
                            event.preventDefault();
                            if (!window.confirm(text.confirmStatementReversal)) return;
                            const formData = new FormData(event.currentTarget);
                            const reversedOn = formData.get('reversed_on');
                            const reason = formData.get('reason');
                            router.post(`/erp/financeiro/valores-de-terceiros/prestacoes/${statement.id}/estornar`, {
                                reversed_on: typeof reversedOn === 'string' ? reversedOn : '',
                                reason: typeof reason === 'string' ? reason : '',
                            });
                        }}
                    >
                        <h2 className="font-semibold">{text.reverseStatement}</h2>
                        <label className="block text-sm font-medium" htmlFor="fund-statement-reversal-date">
                            {text.reversalDate}
                        </label>
                        <input
                            id="fund-statement-reversal-date"
                            name="reversed_on"
                            type="date"
                            required
                            className="min-h-11 rounded border px-3"
                        />
                        <label className="block text-sm font-medium" htmlFor="fund-statement-reversal-reason">
                            {text.reversalReason}
                        </label>
                        <textarea
                            id="fund-statement-reversal-reason"
                            name="reason"
                            required
                            maxLength={240}
                            className="min-h-20 w-full rounded border p-3"
                        />
                        <button
                            type="submit"
                            className="min-h-11 rounded bg-rose-700 px-4 py-2 font-semibold text-white"
                        >
                            {text.reverseStatement}
                        </button>
                    </form>
                ) : null}
                <section
                    aria-labelledby="totals-title"
                    className="grid gap-3 rounded-xl border border-slate-200 bg-white p-5 sm:grid-cols-2 lg:grid-cols-3"
                >
                    <h2 id="totals-title" className="sr-only">
                        {text.financeSummary}
                    </h2>
                    <p>
                        {text.totalGross}: <strong>{money(statement.gross_cents)}</strong>
                    </p>
                    <p>
                        {text.retainedFees}: <strong>{money(statement.fees_cents)}</strong>
                    </p>
                    <p>
                        {text.retainedExpenses}: <strong>{money(statement.expenses_cents)}</strong>
                    </p>
                    <p>
                        {text.retainedTaxes}: <strong>{money(statement.tax_cents)}</strong>
                        {statement.tax_description ? ` · ${statement.tax_description}` : ''}
                    </p>
                    <p className="text-lg font-semibold">
                        {text.netPassedOn}: {money(statement.net_cents)}
                    </p>
                </section>
                <section aria-labelledby="items-title" className="space-y-3">
                    <h2 id="items-title" className="text-lg font-semibold">
                        {text.includedReceipts}
                    </h2>
                    <div
                        role="region"
                        aria-label={text.statementContents}
                        tabIndex={0}
                        className="overflow-x-auto rounded-lg border border-slate-200"
                    >
                        <table className="min-w-[900px] w-full text-left text-sm">
                            <caption className="sr-only">{text.statementContents}</caption>
                            <thead>
                                <tr>
                                    <th className="p-3">{text.receiptNumber}</th>
                                    <th className="p-3">{text.origin}</th>
                                    <th className="p-3">{text.tableLabels.creditDate}</th>
                                    <th className="p-3">{text.tableLabels.case}</th>
                                    <th className="p-3">{text.gross}</th>
                                    <th className="p-3">{text.fees}</th>
                                    <th className="p-3">{text.authorization}</th>
                                    <th className="p-3">{text.expenses}</th>
                                    <th className="p-3">{text.taxes}</th>
                                    <th className="p-3">{text.netPassedOn}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {items.map((item) => (
                                    <tr key={item.receipt_id} className="border-t">
                                        <th scope="row" className="p-3">
                                            #{item.receipt_id}
                                        </th>
                                        <td className="p-3">
                                            {text.originLabels[item.origin as keyof typeof text.originLabels] ??
                                                item.origin.replaceAll('_', ' ')}
                                        </td>
                                        <td className="p-3">{formatIsoDateBR(item.cleared_on)}</td>
                                        <td className="p-3">{item.case_reference ?? '—'}</td>
                                        <td className="p-3">{money(item.gross_cents)}</td>
                                        <td className="p-3">{money(item.fee_cents)}</td>
                                        <td className="p-3">
                                            {item.authorization_clause ??
                                                (item.authorization_reference
                                                    ? `${item.authorization_reference}${item.authorization_signed_on ? ` · ${item.authorization_signed_on}` : ''}`
                                                    : '—')}
                                        </td>
                                        <td className="p-3">{money(item.expense_cents)}</td>
                                        <td className="p-3">{money(item.tax_cents)}</td>
                                        <td className="p-3">{money(item.net_cents)}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </section>
                <section aria-labelledby="expenses-title" className="space-y-3">
                    <h2 id="expenses-title" className="text-lg font-semibold">
                        {text.reimbursedExpenses}
                    </h2>
                    {expenses.length ? (
                        <div
                            role="region"
                            aria-label={text.reimbursedExpenses}
                            tabIndex={0}
                            className="overflow-x-auto rounded-lg border border-slate-200"
                        >
                            <table className="min-w-[520px] w-full text-left text-sm">
                                <caption className="sr-only">{text.reimbursedExpensesCaption}</caption>
                                <thead>
                                    <tr>
                                        <th className="p-3">{text.expenseDescription}</th>
                                        <th className="p-3">{text.expenseDate}</th>
                                        <th className="p-3">{text.category}</th>
                                        <th className="p-3">{text.tableLabels.case}</th>
                                        <th className="p-3">{text.expenseProof}</th>
                                        <th className="p-3">{text.value}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {expenses.map((expense) => (
                                        <tr key={expense.expense_id} className="border-t">
                                            <th scope="row" className="p-3">
                                                {expense.description}
                                            </th>
                                            <td className="p-3">{formatIsoDateBR(expense.incurred_on)}</td>
                                            <td className="p-3">{expense.category_name}</td>
                                            <td className="p-3">{expense.case_reference ?? '—'}</td>
                                            <td className="p-3">{expense.proof_reference ?? '—'}</td>
                                            <td className="p-3">{money(expense.amount_cents)}</td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </div>
                    ) : (
                        <p>{text.noRetainedExpenses}</p>
                    )}
                </section>
                <Link
                    className="inline-flex min-h-11 items-center rounded-md bg-slate-900 px-4 py-2 text-sm font-semibold text-white"
                    href={`/erp/financeiro/valores-de-terceiros/prestacoes/${statement.id}/imprimir`}
                >
                    {text.printVersion}
                </Link>
            </main>
        </ErpLayout>
    );
}
