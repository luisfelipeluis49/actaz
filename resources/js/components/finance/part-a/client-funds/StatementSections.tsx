import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { formatIsoDateBR } from '../../../../i18n/cases';
import { clientFundsText as text } from '../../../../i18n/client-funds';
import { formatFinanceCents } from '../../../../i18n/finance-money.js';
import { useSingleFlight } from '../../../../lib/useSingleFlight';
import { Button, Card, FormField, Input, TableBody, TableCell, TableRow, Textarea, useConfirm } from '../../../ui';
import { FinanceTable, HeadRow, rowHeaderClass, SectionTitle } from '../shared';
import { Refusals } from './FundsFields';
import {
    authorizationText,
    originLabel,
    type StatementDetail,
    type StatementExpense,
    type StatementItem,
} from './statement-types';

const money = formatFinanceCents;

function useReversal(statementId: number) {
    const form = useForm({ reversed_on: '', reason: '' });
    const confirm = useConfirm();
    const { run, sending } = useSingleFlight();
    const ask = () =>
        confirm({
            title: 'Estornar a prestação de contas?',
            description: text.confirmStatementReversal,
            confirmLabel: text.reverseStatement,
            tone: 'danger',
        });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        const url = `/erp/financeiro/valores-de-terceiros/prestacoes/${statementId}/estornar`;
        void run((done) => form.post(url, { onFinish: done }), ask);
    };
    return { form, submit, busy: form.processing || sending };
}

/** Reversal (estorno) form for a statement that was not reversed yet. */
export function StatementReversalForm({ statementId }: { statementId: number }) {
    const { form, submit, busy } = useReversal(statementId);
    return (
        <Card className="border-danger p-4">
            <form className="space-y-3" onSubmit={submit}>
                <h2 className="font-semibold text-foreground">{text.reverseStatement}</h2>
                <FormField id="fund-statement-reversal-date" label={text.reversalDate} error={form.errors.reversed_on}>
                    <Input
                        name="reversed_on"
                        type="date"
                        required
                        className="max-w-56"
                        value={form.data.reversed_on}
                        onChange={(event) => form.setData('reversed_on', event.target.value)}
                    />
                </FormField>
                <FormField id="fund-statement-reversal-reason" label={text.reversalReason} error={form.errors.reason}>
                    <Textarea
                        name="reason"
                        required
                        maxLength={240}
                        rows={3}
                        value={form.data.reason}
                        onChange={(event) => form.setData('reason', event.target.value)}
                    />
                </FormField>
                <Refusals errors={form.errors} shown={['reversed_on', 'reason']} />
                <Button type="submit" variant="danger" disabled={busy}>
                    {text.reverseStatement}
                </Button>
            </form>
        </Card>
    );
}

/** Statement totals. Solid: it is the accounting summary users read and verify. */
export function StatementTotals({ statement }: { statement: StatementDetail }) {
    return (
        <Card as="section" aria-labelledby="totals-title" className="grid gap-3 p-5 sm:grid-cols-2 lg:grid-cols-3">
            <h2 id="totals-title" className="sr-only">
                {text.financeSummary}
            </h2>
            <p>
                {text.totalGross}: <strong className="tabular-nums">{money(statement.gross_cents)}</strong>
            </p>
            <p>
                {text.retainedFees}: <strong className="tabular-nums">{money(statement.fees_cents)}</strong>
            </p>
            <p>
                {text.retainedExpenses}: <strong className="tabular-nums">{money(statement.expenses_cents)}</strong>
            </p>
            <p>
                {text.retainedTaxes}: <strong className="tabular-nums">{money(statement.tax_cents)}</strong>
                {statement.tax_description ? ` · ${statement.tax_description}` : ''}
            </p>
            <p className="font-serif text-xl tabular-nums">
                {text.netPassedOn}: {money(statement.net_cents)}
            </p>
        </Card>
    );
}

function ItemRow({ item }: { item: StatementItem }) {
    return (
        <TableRow>
            <th scope="row" className={rowHeaderClass}>
                #{item.receipt_id}
            </th>
            <TableCell>{originLabel(item.origin)}</TableCell>
            <TableCell className="tabular-nums">{formatIsoDateBR(item.cleared_on)}</TableCell>
            <TableCell>{item.case_reference ?? '—'}</TableCell>
            <TableCell className="tabular-nums">{money(item.gross_cents)}</TableCell>
            <TableCell className="tabular-nums">{money(item.fee_cents)}</TableCell>
            <TableCell>{authorizationText(item)}</TableCell>
            <TableCell className="tabular-nums">{money(item.expense_cents)}</TableCell>
            <TableCell className="tabular-nums">{money(item.tax_cents)}</TableCell>
            <TableCell className="tabular-nums">{money(item.net_cents)}</TableCell>
        </TableRow>
    );
}

/** Receipts included in the statement. */
export function StatementItemsSection({ items }: { items: StatementItem[] }) {
    const columns = [
        text.receiptNumber,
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
        <section aria-labelledby="items-title" className="space-y-3">
            <SectionTitle id="items-title">{text.includedReceipts}</SectionTitle>
            <FinanceTable label={text.statementContents} caption={text.statementContents} minWidth="min-w-[900px]">
                <HeadRow labels={columns} />
                <TableBody>
                    {items.map((item) => (
                        <ItemRow key={item.receipt_id} item={item} />
                    ))}
                </TableBody>
            </FinanceTable>
        </section>
    );
}

function ExpenseRow({ expense }: { expense: StatementExpense }) {
    return (
        <TableRow>
            <th scope="row" className={rowHeaderClass}>
                {expense.description}
            </th>
            <TableCell className="tabular-nums">{formatIsoDateBR(expense.incurred_on)}</TableCell>
            <TableCell>{expense.category_name}</TableCell>
            <TableCell>{expense.case_reference ?? '—'}</TableCell>
            <TableCell>{expense.proof_reference ?? '—'}</TableCell>
            <TableCell className="tabular-nums">{money(expense.amount_cents)}</TableCell>
        </TableRow>
    );
}

/** Client expenses reimbursed out of the statement. */
export function StatementExpensesSection({ expenses }: { expenses: StatementExpense[] }) {
    const columns = [
        text.expenseDescription,
        text.expenseDate,
        text.category,
        text.tableLabels.case,
        text.expenseProof,
        text.value,
    ];
    return (
        <section aria-labelledby="expenses-title" className="space-y-3">
            <SectionTitle id="expenses-title">{text.reimbursedExpenses}</SectionTitle>
            {expenses.length ? (
                <FinanceTable
                    label={text.reimbursedExpenses}
                    caption={text.reimbursedExpensesCaption}
                    minWidth="min-w-[520px]"
                >
                    <HeadRow labels={columns} />
                    <TableBody>
                        {expenses.map((expense) => (
                            <ExpenseRow key={expense.expense_id} expense={expense} />
                        ))}
                    </TableBody>
                </FinanceTable>
            ) : (
                <p>{text.noRetainedExpenses}</p>
            )}
        </section>
    );
}
