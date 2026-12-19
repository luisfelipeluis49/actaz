import { useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { formatFinanceCents } from '../../../../i18n/finance-money';
import { Button, Card, FormField, Input } from '../../../ui';
import { checkboxClass, MutedText, SectionTitle } from '../shared';
import { ErrorMessages, type Expense } from './types';

/** Registered, office-advanced, reimbursable expenses of a known client not yet billed. */
export function eligibleForReimbursement(expenses: Expense[]) {
    return expenses.filter(
        (expense) =>
            expense.contact_id !== null &&
            expense.status === 'registrada' &&
            expense.funding_state === 'adiantada_escritorio_pendente' &&
            expense.reimbursable &&
            expense.reimbursement_title_id === null,
    );
}

type OptionProps = { expense: Expense; checked: boolean; disabled: boolean; onToggle: () => void };

function ExpenseOption({ expense, checked, disabled, onToggle }: OptionProps) {
    const netCents = (BigInt(expense.amount_cents) - BigInt(expense.opponent_reimbursed_cents)).toString();
    return (
        <label className="flex min-h-11 items-center gap-3 text-sm">
            <input
                className={checkboxClass}
                type="checkbox"
                checked={checked}
                disabled={disabled}
                onChange={onToggle}
            />
            {expense.case_reference} · {expense.contact_name ?? 'Cliente não informado'} · {expense.description} ·{' '}
            {formatFinanceCents(netCents)} ·{' '}
            {expense.receipt_count > 0 ? 'com comprovante' : `sem comprovante (despesa ${expense.id})`}
        </label>
    );
}

type OptionsProps = {
    eligible: Expense[];
    selected: number[];
    selectedClientId: number | null | undefined;
    toggle: (id: number, checked: boolean) => void;
};

function ExpenseOptions({ eligible, selected, selectedClientId, toggle }: OptionsProps) {
    return (
        <div className="mt-3 grid gap-2">
            {eligible.map((expense) => {
                const checked = selected.includes(expense.id);
                const disabled = selectedClientId !== null && selectedClientId !== expense.contact_id;
                return (
                    <ExpenseOption
                        key={expense.id}
                        expense={expense}
                        checked={checked}
                        disabled={disabled}
                        onToggle={() => toggle(expense.id, checked)}
                    />
                );
            })}
        </div>
    );
}

function useReimbursementSelection(eligible: Expense[]) {
    const [selected, setSelected] = useState<number[]>([]);
    const requestForm = useForm({ expense_ids: selected, due_on: '' });
    const selectedClientId =
        selected.length > 0 ? eligible.find((expense) => expense.id === selected[0])?.contact_id : null;
    const toggle = (id: number, checked: boolean) => {
        const next = checked ? selected.filter((item) => item !== id) : [...selected, id];
        setSelected(next);
        requestForm.setData('expense_ids', next);
    };
    const submitRequest = (event: FormEvent) => {
        event.preventDefault();
        requestForm.setData('expense_ids', selected);
        requestForm.post('/erp/financeiro/despesas/reembolsos');
    };
    return { selected, selectedClientId, requestForm, toggle, submitRequest };
}

/** "Solicitar reembolso ao cliente": bundles same-client expenses into one reimbursement title. */
export function ReimbursementRequestSection({ eligible }: { eligible: Expense[] }) {
    const { selected, selectedClientId, requestForm, toggle, submitRequest } = useReimbursementSelection(eligible);
    return (
        <Card as="section" aria-labelledby="request-title" className="p-5">
            <SectionTitle id="request-title" size="lg">
                Solicitar reembolso ao cliente
            </SectionTitle>
            <MutedText className="mt-1">
                Selecione despesas de um mesmo cliente. Todas precisam ter comprovante.
            </MutedText>
            <ExpenseOptions
                eligible={eligible}
                selected={selected}
                selectedClientId={selectedClientId}
                toggle={toggle}
            />
            <form className="mt-4 flex flex-wrap items-end gap-3" onSubmit={submitRequest}>
                <FormField id="reimbursement-due" label="Vencimento do título">
                    <Input
                        type="date"
                        value={requestForm.data.due_on}
                        onChange={(event) => requestForm.setData('due_on', event.target.value)}
                        required
                    />
                </FormField>
                <Button type="submit" disabled={requestForm.processing || selected.length === 0}>
                    Criar título de reembolso
                </Button>
                <ErrorMessages errors={requestForm.errors} />
            </form>
        </Card>
    );
}
