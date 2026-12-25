import { useForm } from '@inertiajs/react';
import { useMemo, useState } from 'react';

import { Swap } from '../../../motion';
import { cn, FormField, Input, Select } from '../../../ui';
import { shortDate } from '../../part-b/dates';
import { bind } from '../../part-b/forms/bind';
import { FormDialog, WIDE } from '../../part-b/forms/FormDialog';
import { staying } from '../../part-b/forms/staying';
import { money, sumCents } from '../../part-b/money';
import { checkboxClass } from '../shared';
import { type Expense, EXPENSES_URL, isChargeable, outstandingCents } from './types';

type Client = { id: string; name: string; expenses: Expense[] };

/** Without a receipt the client cannot be charged. */
const isReady = (expense: Expense) => expense.receipt_count > 0;
const readyIds = (client: Client | undefined) => client?.expenses.filter(isReady).map(({ id }) => id) ?? [];

/** Who owes the firm; those who can be charged now come first. */
function clientsOf(expenses: Expense[]): Client[] {
    const clients = new Map<string, Client>();
    for (const expense of expenses.filter(isChargeable)) {
        const id = String(expense.contact_id);
        const client = clients.get(id) ?? { id, name: expense.contact_name ?? 'Cliente sem nome', expenses: [] };
        clients.set(id, { ...client, expenses: [...client.expenses, expense] });
    }
    return [...clients.values()].sort((a, b) => readyIds(b).length - readyIds(a).length);
}

/** With one client there is nothing to choose; among several the person says whose expenses these are. */
const only = (clients: Client[]) => (clients.length === 1 ? clients[0] : undefined);

function Line({ expense, checked, onToggle }: { expense: Expense; checked: boolean; onToggle: () => void }) {
    const ready = isReady(expense);
    return (
        <li className="border-b border-border last:border-0">
            <label className={cn('flex items-center gap-3 px-4 py-2.5 text-sm', ready && 'cursor-pointer')}>
                <input
                    type="checkbox"
                    className={checkboxClass}
                    checked={checked}
                    disabled={!ready}
                    onChange={onToggle}
                />
                <span className="min-w-0 flex-1">
                    <span className={cn('block truncate font-medium', !ready && 'text-foreground-muted')}>
                        {expense.description}
                    </span>
                    <span className="block truncate text-xs text-foreground-muted tabular-nums">
                        {shortDate(expense.incurred_on)} · {ready ? expense.case_reference : 'falta o comprovante'}
                    </span>
                </span>
                <span className="font-medium whitespace-nowrap tabular-nums">{money(outstandingCents(expense))}</span>
            </label>
        </li>
    );
}

type ChargeProps = {
    expenses: Expense[];
    /** The expense the person started from. */
    start?: Expense;
    onClose: () => void;
    onSaved: () => void;
};

/** One client at a time: another one brings its own expenses, those with a receipt already chosen. */
function useCharge({ expenses, start, onSaved }: ChargeProps) {
    const clients = useMemo(() => clientsOf(expenses), [expenses]);
    const [client, setClient] = useState(
        () => clients.find(({ id }) => id === String(start?.contact_id)) ?? only(clients),
    );
    const form = useForm({ expense_ids: start && isReady(start) ? [start.id] : readyIds(client), due_on: '' });
    const choose = (id: string) => {
        const next = clients.find((candidate) => candidate.id === id);
        setClient(next);
        form.setData('expense_ids', readyIds(next));
    };
    const toggle = (id: number) => {
        const { expense_ids: chosen } = form.data;
        form.setData('expense_ids', chosen.includes(id) ? chosen.filter((one) => one !== id) : [...chosen, id]);
    };
    const submit = () => form.post(`${EXPENSES_URL}/reembolsos`, staying(onSaved));
    return { clients, client, form, choose, toggle, submit };
}

type Charge = ReturnType<typeof useCharge>;

function Choice({ client, form, toggle }: Charge) {
    const refusal = form.errors.expense_ids;
    return (
        <fieldset className={`${WIDE} min-w-0`}>
            <legend className="mb-1.5 text-sm font-medium">Despesas</legend>
            <ul className="rounded-card border border-border">
                {client?.expenses.map((expense) => (
                    <Line
                        key={expense.id}
                        expense={expense}
                        checked={form.data.expense_ids.includes(expense.id)}
                        onToggle={() => toggle(expense.id)}
                    />
                ))}
            </ul>
            {refusal && (
                <p role="alert" className="mt-1.5 text-sm font-medium text-danger">
                    {refusal}
                </p>
            )}
        </fieldset>
    );
}

/** What will be created, as the choice changes. */
function Total({ client, form }: Charge) {
    const { expense_ids: chosen, due_on: due } = form.data;
    const total = sumCents((client?.expenses ?? []).filter(({ id }) => chosen.includes(id)).map(outstandingCents));
    if (chosen.length === 0) {
        return <p className={`${WIDE} text-sm text-foreground-muted`}>Escolha ao menos uma despesa com comprovante.</p>;
    }
    return (
        <p className={`${WIDE} text-sm`} aria-live="polite">
            Conta a receber de{' '}
            <strong className="font-semibold tabular-nums">
                <Swap value={total}>{money(total)}</Swap>
            </strong>
            {due && `, com vencimento em ${shortDate(due)}`}.
        </p>
    );
}

/** Turns what the firm paid for one client into an account to receive. */
export function ChargeClientDialog(props: ChargeProps) {
    const charge = useCharge(props);
    const { form, client, clients } = charge;
    return (
        <FormDialog
            title="Cobrar despesas do cliente"
            description="As despesas escolhidas viram uma conta a receber."
            form={form}
            onSubmit={charge.submit}
            onClose={props.onClose}
            submitLabel="Criar conta a receber"
            disabled={form.data.expense_ids.length === 0}
        >
            <FormField label="Cliente">
                <Select
                    value={client?.id ?? ''}
                    placeholder="Selecione…"
                    onChange={(event) => charge.choose(event.target.value)}
                    options={clients.map(({ id, name }) => ({ value: id, label: name }))}
                />
            </FormField>
            <FormField label="Vencimento" error={form.errors.due_on}>
                <Input type="date" {...bind(form, 'due_on')} required />
            </FormField>
            {client && <Choice {...charge} />}
            {client && <Total {...charge} />}
        </FormDialog>
    );
}
