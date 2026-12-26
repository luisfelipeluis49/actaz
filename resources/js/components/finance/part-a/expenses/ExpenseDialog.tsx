import { type InertiaFormProps, useForm } from '@inertiajs/react';

import { hintFor } from '../../../../i18n/unreadable';
import { Reveal } from '../../../motion';
import { FormField, Input, RecordPicker, Select, useRecordLabel } from '../../../ui';
import { today } from '../../part-b/dates';
import { bind } from '../../part-b/forms/bind';
import { FormDialog, WIDE } from '../../part-b/forms/FormDialog';
import { staying } from '../../part-b/forms/staying';
import { optionsOf, usualAccounts } from '../../part-b/ledger-types';
import { centsInput } from '../../part-b/money';
import { checkboxClass } from '../shared';
import { type Account, ADVANCED, type Category, type Expense, EXPENSES_URL, PAID_BY_CLIENT, PAYERS } from './types';

type ExpenseData = {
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
type ExpenseForm = InertiaFormProps<ExpenseData>;

export type ExpenseDialogProps = {
    /** The one to change; a new one without it. */
    expense?: Expense;
    accounts: Account[];
    categories: Category[];
    /** The case the page is about: a new expense belongs to it and nobody is asked. */
    caseId: number | null;
    onClose: () => void;
    onSaved: () => void;
    /** Reads the list again after a save, when reading the same address is not enough. */
    readAgain?: () => void;
};

/** The category most expenses of a case have. */
const usualCategory = (categories: Category[]) => categories.find(({ code }) => code === 'custas_adiantadas');

const blank = (categories: Category[], caseId: number | null): ExpenseData => ({
    legal_case_id: String(caseId ?? ''),
    incurred_on: today(),
    amount_brl: '',
    category_id: String(usualCategory(categories)?.id ?? ''),
    description: '',
    supplier: '',
    reimbursable: true,
    funding_state: ADVANCED,
    paid_on: today(),
    payment_account_id: '',
});

const filled = (expense: Expense): ExpenseData => ({
    legal_case_id: String(expense.legal_case_id ?? ''),
    incurred_on: expense.incurred_on,
    amount_brl: centsInput(expense.amount_cents),
    category_id: String(expense.category_id),
    description: expense.description_unreadable ? '' : expense.description,
    supplier: expense.supplier_unreadable ? '' : (expense.supplier ?? ''),
    reimbursable: expense.reimbursable,
    funding_state: expense.funding_state,
    paid_on: expense.paid_on ?? '',
    payment_account_id: '',
});

function useExpense({ expense, categories, caseId, onSaved, readAgain }: ExpenseDialogProps) {
    const form = useForm<ExpenseData>(expense ? filled(expense) : blank(categories, caseId));
    const submit = () => {
        const byClient = form.data.funding_state === PAID_BY_CLIENT;
        form.transform(({ payment_account_id: account, ...data }) => ({
            ...data,
            legal_case_id: Number(data.legal_case_id),
            category_id: Number(data.category_id),
            reimbursable: !byClient && data.reimbursable,
            payment_account_id: account && !byClient ? Number(account) : null,
        }));
        const options = staying(onSaved, readAgain);
        if (expense) form.put(`${EXPENSES_URL}/${expense.id}`, options);
        else form.post(EXPENSES_URL, options);
    };
    return { form, submit };
}

function Subject({ form, expense, askCase }: { form: ExpenseForm; expense?: Expense; askCase: boolean }) {
    const { data, errors } = form;
    const caseLabel = useRecordLabel('case', 'Processo');
    const initial = expense?.legal_case_id ? { id: expense.legal_case_id, label: expense.case_reference } : null;
    return (
        <>
            {askCase && (
                <FormField label={caseLabel} error={errors.legal_case_id} className={WIDE}>
                    <RecordPicker
                        kind="case"
                        name="legal_case_id"
                        value={data.legal_case_id}
                        onChange={(id) => form.setData('legal_case_id', id)}
                        initial={initial}
                        required
                    />
                </FormField>
            )}
            <FormField
                label="Descrição"
                hint={hintFor(expense?.description_unreadable)}
                error={errors.description}
                className={WIDE}
            >
                <Input maxLength={140} {...bind(form, 'description')} required={!expense?.description_unreadable} />
            </FormField>
        </>
    );
}

/** The payment has the date of the expense until the person says otherwise. */
function Figures({
    form,
    categories,
    lostSupplier,
}: {
    form: ExpenseForm;
    categories: Category[];
    lostSupplier?: boolean;
}) {
    const { data, errors } = form;
    const changeDate = (date: string) =>
        form.setData({ ...data, incurred_on: date, paid_on: data.paid_on === data.incurred_on ? date : data.paid_on });
    return (
        <>
            <FormField label="Valor (R$)" error={errors.amount_brl}>
                <Input inputMode="decimal" placeholder="0,00" {...bind(form, 'amount_brl')} required />
            </FormField>
            <FormField label="Data da despesa" error={errors.incurred_on}>
                <Input
                    type="date"
                    value={data.incurred_on}
                    onChange={(event) => changeDate(event.target.value)}
                    required
                />
            </FormField>
            <FormField label="Categoria" error={errors.category_id}>
                <Select
                    {...bind(form, 'category_id')}
                    placeholder="Selecione"
                    options={optionsOf(categories)}
                    required
                />
            </FormField>
            <FormField label="Fornecedor (opcional)" hint={hintFor(lostSupplier)} error={errors.supplier}>
                <Input maxLength={80} {...bind(form, 'supplier')} />
            </FormField>
        </>
    );
}

/** What only matters while the firm is out of pocket. */
function Advance({ form, accounts }: { form: ExpenseForm; accounts: Account[] }) {
    const { data, errors } = form;
    return (
        <Reveal className={`${WIDE} grid items-end gap-4 sm:grid-cols-2`}>
            {accounts.length > 0 && (
                <FormField label="Sai da conta" error={errors.payment_account_id}>
                    <Select
                        {...bind(form, 'payment_account_id')}
                        options={[{ value: '', label: 'Não lançar no caixa' }, ...optionsOf(accounts)]}
                    />
                </FormField>
            )}
            <label className="flex min-h-10 cursor-pointer items-center gap-2.5 text-sm">
                <input
                    type="checkbox"
                    name="reimbursable"
                    className={checkboxClass}
                    checked={data.reimbursable}
                    onChange={(event) => form.setData('reimbursable', event.target.checked)}
                />
                O cliente vai reembolsar
            </label>
        </Reveal>
    );
}

export function ExpenseDialog(props: ExpenseDialogProps) {
    const { expense, accounts, categories, caseId, onClose } = props;
    const { form, submit } = useExpense(props);
    const { data, errors } = form;
    const byClient = data.funding_state === PAID_BY_CLIENT;
    /* The server keeps the account of a payment already in the books, so an edit does not ask for it. */
    const usable = expense ? [] : usualAccounts(accounts);
    return (
        <FormDialog
            title={expense ? 'Editar despesa' : 'Registrar despesa'}
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel={expense ? 'Salvar alterações' : 'Registrar despesa'}
        >
            <Subject form={form} expense={expense} askCase={caseId === null || expense !== undefined} />
            <Figures form={form} categories={categories} lostSupplier={expense?.supplier_unreadable} />
            <FormField label="Quem pagou" error={errors.funding_state}>
                <Select {...bind(form, 'funding_state')} options={PAYERS} required />
            </FormField>
            <FormField label={byClient ? 'Data do pagamento (opcional)' : 'Data do pagamento'} error={errors.paid_on}>
                <Input type="date" {...bind(form, 'paid_on')} required={!byClient} />
            </FormField>
            {!byClient && <Advance form={form} accounts={usable} />}
        </FormDialog>
    );
}
