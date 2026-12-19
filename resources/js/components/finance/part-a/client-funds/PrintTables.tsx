import type { ReactNode } from 'react';

import { formatIsoDateBR } from '../../../../i18n/cases';
import { clientFundsText as text } from '../../../../i18n/client-funds';
import { formatFinanceCents } from '../../../../i18n/finance-money.js';
import { authorizationText, originLabel, type StatementExpense, type StatementItem } from './statement-types';

/**
 * Plain native tables for the printable statement: no scroll region or focus stop, and borders
 * that fall back to a light, ink-friendly look under `print:`.
 */
const money = formatFinanceCents;
const rowClass = 'border-t border-border print:border-black/25';
const cell = 'py-2 pr-3 align-top';

function PrintHead({ labels }: { labels: ReactNode[] }) {
    return (
        <thead>
            <tr>
                {labels.map((label, index) => (
                    <th key={index} scope="col" className={`${cell} font-semibold`}>
                        {label}
                    </th>
                ))}
            </tr>
        </thead>
    );
}

function PrintItemRow({ item }: { item: StatementItem }) {
    return (
        <tr className={rowClass}>
            <td className={cell}>{originLabel(item.origin)}</td>
            <td className={cell}>{formatIsoDateBR(item.cleared_on)}</td>
            <td className={cell}>{item.case_reference ?? '—'}</td>
            <td className={`${cell} tabular-nums`}>{money(item.gross_cents)}</td>
            <td className={`${cell} tabular-nums`}>{money(item.fee_cents)}</td>
            <td className={cell}>{authorizationText(item, formatIsoDateBR)}</td>
            <td className={`${cell} tabular-nums`}>{money(item.expense_cents)}</td>
            <td className={`${cell} tabular-nums`}>{money(item.tax_cents)}</td>
            <td className={`${cell} tabular-nums`}>{money(item.net_cents)}</td>
        </tr>
    );
}

export function PrintItemsTable({ items }: { items: StatementItem[] }) {
    const labels = [
        text.origin,
        text.tableLabels.creditDate,
        text.tableLabels.case,
        text.gross,
        text.fees,
        text.authorization,
        text.expenses,
        text.taxes,
        text.netPassedOn,
    ];
    return (
        <div className="overflow-x-auto print:overflow-visible">
            <table className="w-full min-w-[760px] text-left text-sm print:min-w-0">
                <PrintHead labels={labels} />
                <tbody>
                    {items.map((item) => (
                        <PrintItemRow key={item.receipt_id} item={item} />
                    ))}
                </tbody>
            </table>
        </div>
    );
}

function PrintExpenseRow({ expense }: { expense: StatementExpense }) {
    return (
        <tr className={rowClass}>
            <th scope="row" className={`${cell} font-semibold`}>
                {expense.description}
            </th>
            <td className={cell}>{formatIsoDateBR(expense.incurred_on)}</td>
            <td className={cell}>{expense.category_name}</td>
            <td className={cell}>{expense.case_reference ?? '—'}</td>
            <td className={cell}>{expense.proof_reference ?? '—'}</td>
            <td className={`${cell} tabular-nums`}>{money(expense.amount_cents)}</td>
        </tr>
    );
}

export function PrintExpensesTable({ expenses }: { expenses: StatementExpense[] }) {
    const labels = [
        text.expenseDescription,
        text.expenseDate,
        text.category,
        text.tableLabels.case,
        text.expenseProof,
        text.value,
    ];
    return (
        <div className="overflow-x-auto print:overflow-visible">
            <table className="w-full min-w-[840px] text-left text-sm print:min-w-0">
                <PrintHead labels={labels} />
                <tbody>
                    {expenses.map((expense) => (
                        <PrintExpenseRow key={expense.expense_id} expense={expense} />
                    ))}
                </tbody>
            </table>
        </div>
    );
}
