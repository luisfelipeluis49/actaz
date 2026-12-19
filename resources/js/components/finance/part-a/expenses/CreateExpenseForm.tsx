import { type InertiaFormProps, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Button, Card, FormField, Input, Select } from '../../../ui';
import { checkboxClass, SectionTitle } from '../shared';
import { type Account, type Category, ErrorMessages } from './types';

type CreateData = {
    legal_case_id: string;
    incurred_on: string;
    amount_brl: string;
    category_id: string;
    description: string;
    supplier: string;
    reimbursable: boolean;
    funding_state: string;
    paid_on: string;
    payment_account_id: string;
};
type CreateForm = InertiaFormProps<CreateData>;
type Props = {
    accounts: Account[];
    categories: Category[];
    caseId: number | null;
    canManage: boolean;
    isCaseContext: boolean;
};

function CaseDateAmountFields({ form, isCaseContext }: { form: CreateForm; isCaseContext: boolean }) {
    return (
        <>
            {!isCaseContext && (
                <FormField id="expense-case" label="ID do processo">
                    <Input
                        name="legal_case_id"
                        inputMode="numeric"
                        value={form.data.legal_case_id}
                        onChange={(event) => form.setData('legal_case_id', event.target.value)}
                        required
                    />
                </FormField>
            )}
            <FormField id="expense-date" label="Data da despesa">
                <Input
                    name="incurred_on"
                    type="date"
                    value={form.data.incurred_on}
                    onChange={(event) => form.setData('incurred_on', event.target.value)}
                    required
                />
            </FormField>
            <FormField id="expense-amount" label="Valor (R$)">
                <Input
                    name="amount_brl"
                    inputMode="decimal"
                    value={form.data.amount_brl}
                    onChange={(event) => form.setData('amount_brl', event.target.value)}
                    required
                />
            </FormField>
        </>
    );
}

function CategoryFundingFields({ form, categories }: { form: CreateForm; categories: Category[] }) {
    return (
        <>
            <FormField id="expense-category" label="Categoria">
                <Select
                    name="category_id"
                    value={form.data.category_id}
                    onChange={(event) => form.setData('category_id', event.target.value)}
                >
                    {categories
                        .filter((category) => category.active)
                        .map((category) => (
                            <option key={category.id} value={category.id}>
                                {category.name}
                            </option>
                        ))}
                </Select>
            </FormField>
            <FormField id="expense-funding" label="Quem pagou">
                <Select
                    name="funding_state"
                    value={form.data.funding_state}
                    onChange={(event) => form.setData('funding_state', event.target.value)}
                >
                    <option value="paga_pelo_cliente">Cliente</option>
                    <option value="adiantada_escritorio_pendente">Escritório · pendente de reembolso</option>
                    <option value="adiantada_escritorio_ja_reembolsada">Escritório · já reembolsada</option>
                </Select>
            </FormField>
            <FormField id="expense-paid-date" label="Data do pagamento">
                <Input
                    name="paid_on"
                    type="date"
                    value={form.data.paid_on}
                    onChange={(event) => form.setData('paid_on', event.target.value)}
                />
            </FormField>
        </>
    );
}

function PaymentAccountField({ form, accounts }: { form: CreateForm; accounts: Account[] }) {
    return (
        <FormField id="expense-payment-account" label="Registrar saída no caixa (opcional)">
            <Select
                name="payment_account_id"
                value={form.data.payment_account_id}
                onChange={(event) => form.setData('payment_account_id', event.target.value)}
            >
                <option value="">Não lançar</option>
                {accounts
                    .filter((account) => account.active)
                    .map((account) => (
                        <option key={account.id} value={account.id}>
                            {account.name}
                        </option>
                    ))}
            </Select>
        </FormField>
    );
}

function DescriptionFields({ form }: { form: CreateForm }) {
    return (
        <>
            <FormField id="expense-description" label="Descrição (até 140 caracteres)">
                <Input
                    name="description"
                    maxLength={140}
                    value={form.data.description}
                    onChange={(event) => form.setData('description', event.target.value)}
                    required
                />
            </FormField>
            <FormField id="expense-supplier" label="Fornecedor (opcional; até 80 caracteres)">
                <Input
                    name="supplier"
                    maxLength={80}
                    value={form.data.supplier}
                    onChange={(event) => form.setData('supplier', event.target.value)}
                />
            </FormField>
            <label className="flex min-h-12 items-center gap-2 self-end text-sm text-foreground">
                <input
                    className={checkboxClass}
                    name="reimbursable"
                    type="checkbox"
                    checked={form.data.reimbursable}
                    onChange={(event) => form.setData('reimbursable', event.target.checked)}
                />{' '}
                Reembolsável pelo cliente
            </label>
        </>
    );
}

function useCreateForm(caseId: number | null, categories: Category[]) {
    return useForm<CreateData>({
        legal_case_id: String(caseId ?? ''),
        incurred_on: '',
        amount_brl: '',
        category_id: String(categories[0]?.id ?? ''),
        description: '',
        supplier: '',
        reimbursable: false,
        funding_state: 'adiantada_escritorio_pendente',
        paid_on: '',
        payment_account_id: '',
    });
}

/** "Registrar despesa": logs a case expense (and optionally its cash outflow). */
export function CreateExpenseForm({ accounts, categories, caseId, canManage, isCaseContext }: Props) {
    const createForm = useCreateForm(caseId, categories);
    const submitCreate = (event: FormEvent) => {
        event.preventDefault();
        createForm.transform((data) => ({
            ...data,
            legal_case_id: Number(data.legal_case_id),
            category_id: Number(data.category_id),
            payment_account_id: data.payment_account_id ? Number(data.payment_account_id) : null,
        }));
        createForm.post('/erp/financeiro/despesas');
    };
    return (
        <Card as="section" aria-labelledby="new-expense-title" className="p-5">
            <SectionTitle id="new-expense-title" size="lg">
                Registrar despesa
            </SectionTitle>
            <form onSubmit={submitCreate} className="mt-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                <CaseDateAmountFields form={createForm} isCaseContext={isCaseContext} />
                <CategoryFundingFields form={createForm} categories={categories} />
                {canManage && createForm.data.funding_state !== 'paga_pelo_cliente' && (
                    <PaymentAccountField form={createForm} accounts={accounts} />
                )}
                <DescriptionFields form={createForm} />
                <div className="sm:col-span-2">
                    <Button type="submit" disabled={createForm.processing}>
                        Salvar despesa
                    </Button>
                </div>
                <div className="sm:col-span-2">
                    <ErrorMessages errors={createForm.errors} />
                </div>
            </form>
        </Card>
    );
}
