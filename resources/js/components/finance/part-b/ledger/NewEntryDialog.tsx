import { type InertiaFormProps, useForm } from '@inertiajs/react';

import { financeText as text } from '../../../../i18n/finance';
import { closingText, monthName } from '../../../../i18n/month-closing';
import { Reveal } from '../../../motion';
import { FormField, Input, Notice, RecordPicker, Segmented, Select, useRecordLabel } from '../../../ui';
import { today } from '../dates';
import { bind, bindMonth } from '../forms/bind';
import { FormDialog, WIDE } from '../forms/FormDialog';
import { MoreOptions } from '../forms/MoreOptions';
import { IncomeRefund } from '../IncomeRefund';
import {
    activeAccounts,
    LEDGER_URL,
    type LedgerAccount,
    type LedgerCategory,
    type LedgerPage,
    optionsOf,
    takesManualEntries,
    usualAccounts,
} from '../ledger-types';

type EntryData = {
    account_id: string;
    category_id: string;
    amount_brl: string;
    direction: string;
    occurred_on: string;
    competence_month: string;
    description: string;
    contact_id: string;
    legal_case_id: string;
    income_refund: boolean;
    corrects_month: string;
};
type EntryForm = InertiaFormProps<EntryData>;

const numberOrNull = (value: string) => (value ? Number(value) : null);
const monthOf = (date: string) => date && `${date.slice(0, 7)}-01`;

function useNewEntry(accounts: LedgerAccount[], onSaved: () => void) {
    const form = useForm<EntryData>({
        account_id: String(usualAccounts(accounts)[0]?.id ?? ''),
        category_id: '',
        amount_brl: '',
        direction: 'entrada',
        occurred_on: today(),
        competence_month: monthOf(today()),
        description: '',
        contact_id: '',
        legal_case_id: '',
        income_refund: false,
        corrects_month: '',
    });
    const submit = () => {
        form.transform((data) => ({
            ...data,
            account_id: Number(data.account_id),
            category_id: Number(data.category_id),
            contact_id: numberOrNull(data.contact_id),
            legal_case_id: numberOrNull(data.legal_case_id),
            corrects_month: data.corrects_month || null,
        }));
        form.post(`${LEDGER_URL}/lancamentos`, { preserveScroll: true, onSuccess: onSaved });
    };
    return { form, submit };
}

function DirectionAndAmount({ form }: { form: EntryForm }) {
    return (
        <>
            <div className="flex flex-col items-start gap-1.5">
                <span className="text-sm font-medium text-foreground">Tipo</span>
                <Segmented
                    label="Tipo"
                    value={form.data.direction}
                    onChange={(direction) => form.setData('direction', direction)}
                    options={[
                        { value: 'entrada', label: 'Entrada' },
                        { value: 'saida', label: 'Saída' },
                    ]}
                />
            </div>
            <FormField label="Valor (R$)" error={form.errors.amount_brl}>
                <Input inputMode="decimal" placeholder="0,00" {...bind(form, 'amount_brl')} required />
            </FormField>
        </>
    );
}

type ClassificationProps = { form: EntryForm; accounts: LedgerAccount[]; categories: LedgerCategory[] };

function Classification({ form, accounts, categories }: ClassificationProps) {
    return (
        <>
            <FormField label="Descrição" hint={text.descriptionNotice} error={form.errors.description} className={WIDE}>
                <Input maxLength={140} {...bind(form, 'description')} required />
            </FormField>
            <FormField label="Categoria" error={form.errors.category_id}>
                <Select
                    {...bind(form, 'category_id')}
                    placeholder="Selecione"
                    options={optionsOf(categories.filter(takesManualEntries))}
                    required
                />
            </FormField>
            <FormField label="Conta" error={form.errors.account_id}>
                <Select {...bind(form, 'account_id')} options={optionsOf(usualAccounts(accounts))} required />
            </FormField>
        </>
    );
}

/** The month the money belongs to follows the date until the person says otherwise. */
function Dates({ form }: { form: EntryForm }) {
    const { data, errors } = form;
    const follows = data.competence_month === monthOf(data.occurred_on);
    const changeDate = (date: string) => {
        const month = follows && date ? monthOf(date) : data.competence_month;
        form.setData({ ...data, occurred_on: date, competence_month: month });
    };
    return (
        <>
            <FormField label="Data do movimento" error={errors.occurred_on}>
                <Input
                    type="date"
                    value={data.occurred_on}
                    onChange={(event) => changeDate(event.target.value)}
                    required
                />
            </FormField>
            <FormField label="Mês de competência" error={errors.competence_month}>
                <Input type="month" {...bindMonth(form, 'competence_month')} required />
            </FormField>
        </>
    );
}

/** A late correction counts in an open month and says which closed one it belongs to. */
function Correction({ form, closed = [] }: { form: EntryForm; closed?: string[] }) {
    if (closed.length === 0) return null;
    return (
        <FormField
            label={closingText.correctsMonth}
            hint={closingText.correctsHint}
            error={form.errors.corrects_month}
            className={WIDE}
        >
            <Select
                {...bind(form, 'corrects_month')}
                options={[
                    { value: '', label: closingText.correctsNone },
                    ...closed.map((month) => ({ value: month, label: monthName(month) })),
                ]}
            />
        </FormField>
    );
}

function Links({ form }: { form: EntryForm }) {
    const { data, errors } = form;
    return (
        <>
            <FormField label={useRecordLabel('contact', 'Contato')} error={errors.contact_id}>
                <RecordPicker
                    kind="contact"
                    name="contact_id"
                    value={data.contact_id}
                    onChange={(id) => form.setData('contact_id', id)}
                    placeholder="Buscar por nome"
                />
            </FormField>
            <FormField label={useRecordLabel('case', 'Processo')} error={errors.legal_case_id}>
                <RecordPicker
                    kind="case"
                    name="legal_case_id"
                    value={data.legal_case_id}
                    onChange={(id) => form.setData('legal_case_id', id)}
                    placeholder="Número ou título"
                />
            </FormField>
        </>
    );
}

/** What the rules on personal expenses mean for this entry. */
function PersonalExpense({ page, categoryId }: { page: LedgerPage; categoryId: string }) {
    const category = page.categories.find(({ id }) => String(id) === categoryId);
    if (category?.nature !== 'despesa_pessoal') return null;
    const refused = page.fiscal.legal_form !== 'autonomo_pf';
    if (!refused && !page.personal_expense_warning) return null;
    return (
        <Reveal className={WIDE}>
            <Notice role={refused ? 'alert' : 'note'} tone={refused ? 'danger' : 'warning'}>
                {refused ? text.firmPersonalBlock : text.personalExpenseWarning}
            </Notice>
        </Reveal>
    );
}

type NewEntryProps = { page: LedgerPage; onClose: () => void; onSaved: () => void };

export function NewEntryDialog({ page, onClose, onSaved }: NewEntryProps) {
    const { accounts, categories } = page;
    const { form, submit } = useNewEntry(accounts, onSaved);
    const noAccount = activeAccounts(accounts).length === 0;
    return (
        <FormDialog
            title="Novo lançamento"
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel="Registrar lançamento"
            disabled={noAccount}
        >
            {noAccount && (
                <Notice tone="warning" className={WIDE}>
                    Cadastre uma conta ativa para registrar lançamentos.
                </Notice>
            )}
            <DirectionAndAmount form={form} />
            <Classification form={form} accounts={accounts} categories={categories} />
            <PersonalExpense page={page} categoryId={form.data.category_id} />
            <IncomeRefund
                category={categories.find(({ id }) => String(id) === form.data.category_id)}
                direction={form.data.direction}
                checked={form.data.income_refund}
                error={form.errors.income_refund}
                onChange={(refund) => form.setData('income_refund', refund)}
            />
            <Dates form={form} />
            <Correction form={form} closed={page.closed_months} />
            <MoreOptions fields={['contact_id', 'legal_case_id']} errors={form.errors} summary="Contato e processo">
                <Links form={form} />
            </MoreOptions>
        </FormDialog>
    );
}
