import { type InertiaFormProps, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Button, FormField, Input, Select } from '../../../ui';
import { checkboxClass } from '../shared';
import { type Account, type Category, centsAsInput, ErrorMessages, type Expense } from './types';

/** Attach one receipt file (PDF/JPEG/PNG) to a registered expense. */
export function ReceiptUploadForm({ expense, url }: { expense: Expense; url: string }) {
    const receiptForm = useForm<{ receipt: File | null }>({ receipt: null });
    return (
        <form
            onSubmit={(event) => {
                event.preventDefault();
                receiptForm.post(`${url}/comprovantes`);
            }}
            encType="multipart/form-data"
            className="grid gap-2"
        >
            <label className="text-xs font-medium text-foreground" htmlFor={`receipt-${expense.id}`}>
                Anexar comprovante (PDF, JPEG ou PNG; até 10 MB)
            </label>
            <input
                id={`receipt-${expense.id}`}
                className="block max-w-full text-sm text-foreground file:mr-3 file:rounded-control file:border file:border-border-strong file:bg-surface file:px-3 file:py-1.5 file:text-foreground"
                type="file"
                accept="application/pdf,image/jpeg,image/png"
                required
                onChange={(event) => receiptForm.setData('receipt', event.target.files?.[0] ?? null)}
            />
            <Button type="submit" variant="secondary" size="sm" disabled={receiptForm.processing}>
                Anexar
            </Button>
            <ErrorMessages errors={receiptForm.errors} />
        </form>
    );
}

function useEditForm(expense: Expense) {
    return useForm({
        legal_case_id: String(expense.legal_case_id ?? ''),
        incurred_on: expense.incurred_on,
        amount_brl: '',
        category_id: String(expense.category_id),
        description: expense.description,
        supplier: expense.supplier ?? '',
        reimbursable: expense.reimbursable,
        funding_state: expense.funding_state,
        paid_on: expense.paid_on ?? '',
    });
}

type EditForm = ReturnType<typeof useEditForm>;

function EditFields({
    form: editForm,
    expense,
    categories,
}: {
    form: EditForm;
    expense: Expense;
    categories: Category[];
}) {
    return (
        <>
            <FormField id={`edit-date-${expense.id}`} label="Data da despesa">
                <Input
                    type="date"
                    value={editForm.data.incurred_on}
                    onChange={(event) => editForm.setData('incurred_on', event.target.value)}
                />
            </FormField>
            <FormField id={`edit-amount-${expense.id}`} label="Valor (R$)">
                <Input
                    inputMode="decimal"
                    placeholder={centsAsInput(expense.amount_cents)}
                    value={editForm.data.amount_brl}
                    onChange={(event) => editForm.setData('amount_brl', event.target.value)}
                />
            </FormField>
            <FormField id={`edit-category-${expense.id}`} label="Categoria">
                <Select
                    value={editForm.data.category_id}
                    onChange={(event) => editForm.setData('category_id', event.target.value)}
                    options={categories.map((category) => ({ value: String(category.id), label: category.name }))}
                />
            </FormField>
        </>
    );
}

type EditProps = { expense: Expense; categories: Category[]; url: string };

function useEditSubmit(editForm: EditForm, expense: Expense, url: string) {
    return (event: FormEvent) => {
        event.preventDefault();
        editForm.transform((data) => ({
            ...data,
            legal_case_id: Number(data.legal_case_id),
            category_id: Number(data.category_id),
            amount_brl: data.amount_brl || centsAsInput(expense.amount_cents),
        }));
        editForm.put(url);
    };
}

/** Edit a registered expense; an empty amount keeps the current one. */
export function ExpenseEditForm({ expense, categories, url }: EditProps) {
    const editForm = useEditForm(expense);
    const submit = useEditSubmit(editForm, expense, url);
    return (
        <form className="mt-3 grid gap-2" onSubmit={submit}>
            <EditFields form={editForm} expense={expense} categories={categories} />
            <FormField id={`edit-description-${expense.id}`} label="Descrição">
                <Input
                    maxLength={140}
                    value={editForm.data.description}
                    onChange={(event) => editForm.setData('description', event.target.value)}
                />
            </FormField>
            <label className="flex items-center gap-2 text-sm">
                <input
                    className={checkboxClass}
                    type="checkbox"
                    checked={editForm.data.reimbursable}
                    onChange={(event) => editForm.setData('reimbursable', event.target.checked)}
                />{' '}
                Reembolsável
            </label>
            <Button type="submit" variant="secondary" size="sm" disabled={editForm.processing}>
                Salvar alterações
            </Button>
            <ErrorMessages errors={editForm.errors} />
        </form>
    );
}

/** Cancel a registered expense with a reason. */
export function ExpenseCancelForm({ expense, url }: { expense: Expense; url: string }) {
    const cancelForm = useForm({ reason: '' });
    return (
        <form
            className="mt-4 grid gap-2"
            onSubmit={(event) => {
                event.preventDefault();
                cancelForm.post(`${url}/cancelamentos`);
            }}
        >
            <FormField id={`cancel-${expense.id}`} label="Motivo do cancelamento">
                <Input
                    maxLength={160}
                    value={cancelForm.data.reason}
                    onChange={(event) => cancelForm.setData('reason', event.target.value)}
                    required
                />
            </FormField>
            <Button type="submit" variant="danger" size="sm" disabled={cancelForm.processing}>
                Cancelar despesa
            </Button>
            <ErrorMessages errors={cancelForm.errors} />
        </form>
    );
}

type OpponentData = { account_id: string; amount_brl: string; received_on: string };

function OpponentFields({
    form: opponentForm,
    expense,
    accounts,
}: {
    form: InertiaFormProps<OpponentData>;
    expense: Expense;
    accounts: Account[];
}) {
    return (
        <>
            <FormField id={`opp-account-${expense.id}`} label="Conta de entrada">
                <Select
                    value={opponentForm.data.account_id}
                    onChange={(event) => opponentForm.setData('account_id', event.target.value)}
                    options={accounts
                        .filter((account) => account.active)
                        .map((account) => ({ value: String(account.id), label: account.name }))}
                />
            </FormField>
            <FormField id={`opp-amount-${expense.id}`} label="Valor (R$)">
                <Input
                    inputMode="decimal"
                    value={opponentForm.data.amount_brl}
                    onChange={(event) => opponentForm.setData('amount_brl', event.target.value)}
                    required
                />
            </FormField>
            <FormField id={`opp-date-${expense.id}`} label="Data recebida">
                <Input
                    type="date"
                    value={opponentForm.data.received_on}
                    onChange={(event) => opponentForm.setData('received_on', event.target.value)}
                    required
                />
            </FormField>
        </>
    );
}

/** Record money received from the opposing party for this expense (managers). */
export function OpponentReimbursementForm({
    expense,
    accounts,
    url,
}: {
    expense: Expense;
    accounts: Account[];
    url: string;
}) {
    const opponentForm = useForm<OpponentData>({
        account_id: String(accounts.find((account) => account.active)?.id ?? ''),
        amount_brl: '',
        received_on: '',
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        opponentForm.transform((data) => ({ ...data, account_id: Number(data.account_id) }));
        opponentForm.post(`${url}/reembolso-parte-contraria`);
    };
    return (
        <form className="mt-3 grid gap-2" onSubmit={submit}>
            <p className="text-sm font-medium text-foreground">Reembolso pela parte contrária</p>
            <OpponentFields form={opponentForm} expense={expense} accounts={accounts} />
            <Button type="submit" variant="secondary" size="sm" disabled={opponentForm.processing}>
                Registrar recebimento
            </Button>
            <ErrorMessages errors={opponentForm.errors} />
        </form>
    );
}
