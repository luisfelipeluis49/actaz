import { Head } from '@inertiajs/react';
import { formatFinanceCents } from '../../../i18n/finance-money.js';
import { formatIsoDateBR } from '../../../i18n/cases';
import { clientFundsText as text } from '../../../i18n/client-funds';

type Statement = {
    id: number;
    year: number;
    number: number;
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
    case_reference: string | null;
    category_name: string;
    description: string;
    incurred_on: string;
    proof_reference: string | null;
};
type Props = { firm: { name: string }; statement: Statement; items: Item[]; expenses: Expense[] };
const money = formatFinanceCents;

export default function ClientFundPrint({ firm, statement, items, expenses }: Props) {
    return (
        <main className="mx-auto max-w-4xl p-6 text-slate-950 print:p-0">
            <Head title={`Prestação ${statement.year}/${String(statement.number).padStart(4, '0')} · ${firm.name}`} />
            <div className="mb-6 flex flex-wrap justify-between gap-3 print:hidden">
                <a className="underline" href={`/erp/financeiro/valores-de-terceiros/prestacoes/${statement.id}`}>
                    {text.backToClientFunds}
                </a>
                <button className="min-h-10 rounded bg-slate-900 px-4 text-white" onClick={() => window.print()}>
                    {text.print}
                </button>
            </div>
            <header className="border-b border-slate-300 pb-5">
                <p className="text-sm">{firm.name}</p>
                <h1 className="mt-2 text-2xl font-semibold">
                    {text.statementFor} nº {statement.year}/{String(statement.number).padStart(4, '0')}
                </h1>
                <p className="mt-2">
                    {text.client}: {statement.client_name}
                </p>
                <p>
                    {text.transferDate}: {formatIsoDateBR(statement.transferred_on)} · {text.transferProof}:{' '}
                    {statement.proof_reference}
                </p>
            </header>
            <section className="grid gap-x-6 gap-y-2 border-b border-slate-300 py-5 sm:grid-cols-2">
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
                <p className="text-lg font-semibold sm:col-span-2">
                    {text.netPassedOn}: {money(statement.net_cents)}
                </p>
            </section>
            <section className="py-5">
                <h2 className="mb-3 text-lg font-semibold">{text.includedReceipts}</h2>
                <div className="overflow-x-auto">
                    <table className="min-w-[760px] w-full text-left text-sm">
                        <thead>
                            <tr>
                                <th className="py-2">{text.origin}</th>
                                <th className="py-2">{text.tableLabels.creditDate}</th>
                                <th className="py-2">{text.tableLabels.case}</th>
                                <th className="py-2">{text.gross}</th>
                                <th className="py-2">{text.fees}</th>
                                <th className="py-2">{text.authorization}</th>
                                <th className="py-2">{text.expenses}</th>
                                <th className="py-2">{text.taxes}</th>
                                <th className="py-2">{text.netPassedOn}</th>
                            </tr>
                        </thead>
                        <tbody>
                            {items.map((item) => (
                                <tr key={item.receipt_id} className="border-t border-slate-200">
                                    <td className="py-2">
                                        {text.originLabels[item.origin as keyof typeof text.originLabels] ??
                                            item.origin.replaceAll('_', ' ')}
                                    </td>
                                    <td className="py-2">{formatIsoDateBR(item.cleared_on)}</td>
                                    <td className="py-2">{item.case_reference ?? '—'}</td>
                                    <td className="py-2">{money(item.gross_cents)}</td>
                                    <td className="py-2">{money(item.fee_cents)}</td>
                                    <td className="py-2">
                                        {item.authorization_clause ??
                                            (item.authorization_reference
                                                ? `${item.authorization_reference}${item.authorization_signed_on ? ` · ${formatIsoDateBR(item.authorization_signed_on)}` : ''}`
                                                : '—')}
                                    </td>
                                    <td className="py-2">{money(item.expense_cents)}</td>
                                    <td className="py-2">{money(item.tax_cents)}</td>
                                    <td className="py-2">{money(item.net_cents)}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            </section>
            <section className="py-5">
                <h2 className="mb-3 text-lg font-semibold">{text.reimbursedExpenses}</h2>
                {expenses.length ? (
                    <div className="overflow-x-auto">
                        <table className="min-w-[840px] w-full text-left text-sm">
                            <thead>
                                <tr>
                                    <th className="py-2">{text.expenseDescription}</th>
                                    <th className="py-2">{text.expenseDate}</th>
                                    <th className="py-2">{text.category}</th>
                                    <th className="py-2">{text.tableLabels.case}</th>
                                    <th className="py-2">{text.expenseProof}</th>
                                    <th className="py-2">{text.value}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {expenses.map((expense) => (
                                    <tr key={expense.expense_id} className="border-t border-slate-200">
                                        <th scope="row" className="py-2">
                                            {expense.description}
                                        </th>
                                        <td className="py-2">{formatIsoDateBR(expense.incurred_on)}</td>
                                        <td className="py-2">{expense.category_name}</td>
                                        <td className="py-2">{expense.case_reference ?? '—'}</td>
                                        <td className="py-2">{expense.proof_reference ?? '—'}</td>
                                        <td className="py-2">{money(expense.amount_cents)}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                ) : (
                    <p>{text.noRetainedExpenses}</p>
                )}
            </section>
            <footer className="border-t border-slate-300 pt-4 text-sm">{text.clientDocument}</footer>
            <style>{'@media print { body { background: white; } }'}</style>
        </main>
    );
}
