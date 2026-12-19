import { type InertiaFormProps, Link, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { financeText as text } from '../../../i18n/finance';
import { Button, buttonClasses, Card, CardDescription, CardTitle, FormField, Input, Select } from '../../ui';
import { formGrid, formHeading } from './AccountsSection';
import {
    accountOptions,
    activeAccounts,
    type FiscalSettings,
    type LedgerAccount,
    type LedgerCategory,
    month,
    today,
} from './ledger-types';
import { Notice } from './Notice';

type EntryData = {
    account_id: number;
    category_id: number;
    amount_brl: string;
    direction: string;
    occurred_on: string;
    competence_month: string;
    description: string;
    contact_id: string;
    legal_case_id: string;
};
type EntryForm = InertiaFormProps<EntryData>;

function useEntryForm(accounts: LedgerAccount[], categories: LedgerCategory[]) {
    const form = useForm<EntryData>({
        account_id: accounts.find((account) => account.active)?.id ?? 0,
        category_id: categories.find((category) => category.active)?.id ?? 0,
        amount_brl: '',
        direction: 'entrada',
        occurred_on: today,
        competence_month: `${month}-01`,
        description: '',
        contact_id: '',
        legal_case_id: '',
    });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((data) => ({
            ...data,
            contact_id: data.contact_id ? Number(data.contact_id) : null,
            legal_case_id: data.legal_case_id ? Number(data.legal_case_id) : null,
        }));
        form.post('/erp/financeiro/lancamentos');
    }
    return { form, submit };
}

function DirectionAmountFields({ form }: { form: EntryForm }) {
    return (
        <>
            <FormField label={text.ui.direction} id="direcao">
                <Select value={form.data.direction} onChange={(e) => form.setData('direction', e.target.value)}>
                    <option value="entrada">{text.ui.incoming}</option>
                    <option value="saida">{text.ui.outgoing}</option>
                </Select>
            </FormField>
            <FormField label={text.ui.amount} id="valor" error={form.errors.amount_brl}>
                <Input
                    inputMode="decimal"
                    className="tabular-nums"
                    value={form.data.amount_brl}
                    onChange={(e) => form.setData('amount_brl', e.target.value)}
                    placeholder="1.234,56"
                />
            </FormField>
        </>
    );
}

function ClassificationFields({
    form,
    accounts,
    categories,
}: {
    form: EntryForm;
    accounts: LedgerAccount[];
    categories: LedgerCategory[];
}) {
    const activeCategories = categories.filter((category) => category.active);
    return (
        <>
            <FormField label={text.ui.account} id="conta-lancamento" error={form.errors.account_id}>
                <Select
                    value={form.data.account_id}
                    onChange={(e) => form.setData('account_id', Number(e.target.value))}
                    options={accountOptions(activeAccounts(accounts))}
                />
            </FormField>
            <FormField label={text.ui.category} id="categoria-lancamento" error={form.errors.category_id}>
                <Select
                    value={form.data.category_id}
                    onChange={(e) => form.setData('category_id', Number(e.target.value))}
                    options={activeCategories.map((category) => ({ value: String(category.id), label: category.name }))}
                />
            </FormField>
            <DirectionAmountFields form={form} />
        </>
    );
}

function LinkFields({ form }: { form: EntryForm }) {
    return (
        <>
            <FormField label={text.ui.optionalContact} id="contato-id">
                <Input
                    type="number"
                    value={form.data.contact_id}
                    onChange={(e) => form.setData('contact_id', e.target.value)}
                />
            </FormField>
            <FormField label={text.ui.optionalCase} id="processo-id">
                <Input
                    type="number"
                    value={form.data.legal_case_id}
                    onChange={(e) => form.setData('legal_case_id', e.target.value)}
                />
            </FormField>
        </>
    );
}

function DetailFields({ form }: { form: EntryForm }) {
    return (
        <>
            <FormField label={text.ui.movementDate} id="data-movimento">
                <Input
                    type="date"
                    value={form.data.occurred_on}
                    onChange={(e) => form.setData('occurred_on', e.target.value)}
                />
            </FormField>
            <FormField label={text.ui.competenceMonth} id="mes-competencia">
                <Input
                    type="month"
                    value={form.data.competence_month.slice(0, 7)}
                    onChange={(e) => form.setData('competence_month', `${e.target.value}-01`)}
                />
            </FormField>
            <FormField
                label={text.ui.description}
                id="descricao"
                hint={text.descriptionNotice}
                error={form.errors.description}
            >
                <Input
                    maxLength={140}
                    value={form.data.description}
                    onChange={(e) => form.setData('description', e.target.value)}
                />
            </FormField>
            <LinkFields form={form} />
        </>
    );
}

type EntryFormProps = {
    accounts: LedgerAccount[];
    categories: LedgerCategory[];
    fiscal: FiscalSettings;
    personalExpenseWarning: boolean;
};

export function NewEntryForm({ accounts, categories, fiscal, personalExpenseWarning }: EntryFormProps) {
    const { form, submit } = useEntryForm(accounts, categories);
    const selectedCategory = categories.find((category) => category.id === Number(form.data.category_id));
    const personal = selectedCategory?.nature === 'despesa_pessoal';
    const canSubmit = accounts.some((account) => account.active) && categories.some((category) => category.active);
    return (
        <Card>
            <form onSubmit={submit} className={formGrid}>
                <h3 className={formHeading}>{text.ui.newEntry}</h3>
                <ClassificationFields form={form} accounts={accounts} categories={categories} />
                <DetailFields form={form} />
                {personal && personalExpenseWarning && (
                    <Notice role="note" tone="warning" className="sm:col-span-2 lg:col-span-4">
                        {text.personalExpenseWarning}
                    </Notice>
                )}
                {personal && fiscal.legal_form !== 'autonomo_pf' && (
                    <Notice role="alert" tone="danger" className="sm:col-span-2 lg:col-span-4">
                        {text.firmPersonalBlock}
                    </Notice>
                )}
                <div className="flex items-end">
                    <Button type="submit" disabled={!canSubmit || form.processing}>
                        {text.ui.registerEntry}
                    </Button>
                </div>
            </form>
        </Card>
    );
}

type TransferData = {
    from_account_id: number;
    to_account_id: number;
    amount_brl: string;
    occurred_on: string;
    competence_month: string;
    description: string;
};
type TransferForm = InertiaFormProps<TransferData>;

function useTransferForm(accounts: LedgerAccount[]) {
    const firstActive = accounts.find((account) => account.active)?.id;
    return useForm<TransferData>({
        from_account_id: firstActive ?? 0,
        to_account_id: accounts.find((account) => account.active && account.id !== firstActive)?.id ?? 0,
        amount_brl: '',
        occurred_on: today,
        competence_month: `${month}-01`,
        description: '',
    });
}

function TransferAccounts({ form, accounts }: { form: TransferForm; accounts: LedgerAccount[] }) {
    const active = activeAccounts(accounts);
    return (
        <>
            <FormField label={text.ui.accountOrigin} id="conta-origem">
                <Select
                    value={form.data.from_account_id}
                    onChange={(e) => form.setData('from_account_id', Number(e.target.value))}
                    options={accountOptions(active)}
                />
            </FormField>
            <FormField label={text.ui.accountDestination} id="conta-destino">
                <Select
                    value={form.data.to_account_id}
                    onChange={(e) => form.setData('to_account_id', Number(e.target.value))}
                    options={accountOptions(active.filter((account) => account.id !== form.data.from_account_id))}
                />
            </FormField>
            <FormField label={text.ui.amount} id="valor-transferencia" error={form.errors.amount_brl}>
                <Input
                    inputMode="decimal"
                    className="tabular-nums"
                    value={form.data.amount_brl}
                    onChange={(e) => form.setData('amount_brl', e.target.value)}
                    placeholder="1.234,56"
                />
            </FormField>
        </>
    );
}

function TransferDetails({ form }: { form: TransferForm }) {
    return (
        <>
            <FormField label={text.ui.transferDate} id="data-transferencia">
                <Input
                    type="date"
                    value={form.data.occurred_on}
                    onChange={(e) => form.setData('occurred_on', e.target.value)}
                />
            </FormField>
            <FormField label={text.ui.competenceMonth} id="competencia-transferencia">
                <Input
                    type="month"
                    value={form.data.competence_month.slice(0, 7)}
                    onChange={(e) => form.setData('competence_month', `${e.target.value}-01`)}
                />
            </FormField>
            <FormField label={text.ui.description} id="descricao-transferencia">
                <Input value={form.data.description} onChange={(e) => form.setData('description', e.target.value)} />
            </FormField>
        </>
    );
}

export function TransferSection({ accounts }: { accounts: LedgerAccount[] }) {
    const form = useTransferForm(accounts);
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/erp/financeiro/transferencias');
    }
    return (
        <Card as="section" aria-labelledby="transfer-title" className="p-5">
            <CardTitle as="h2" id="transfer-title">
                {text.ui.transferTitle}
            </CardTitle>
            <form onSubmit={submit} className="mt-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                <TransferAccounts form={form} accounts={accounts} />
                <TransferDetails form={form} />
                <div className="flex items-end">
                    <Button type="submit" disabled={activeAccounts(accounts).length < 2 || form.processing}>
                        {text.ui.transfer}
                    </Button>
                </div>
            </form>
        </Card>
    );
}

export function BookSection() {
    const [bookFrom, setBookFrom] = useState(month);
    const [bookUntil, setBookUntil] = useState(month);
    const href = `/erp/financeiro/livro-caixa?from=${encodeURIComponent(bookFrom)}&until=${encodeURIComponent(bookUntil)}`;
    return (
        <Card as="section" aria-labelledby="book-title" className="p-5">
            <CardTitle as="h2" id="book-title">
                {text.book}
            </CardTitle>
            <CardDescription className="mt-1">{text.ui.bookDescription}</CardDescription>
            <div className="mt-4 flex flex-wrap items-end gap-4">
                <FormField label={text.ui.from} id="livro-de">
                    <Input type="month" value={bookFrom} onChange={(e) => setBookFrom(e.target.value)} />
                </FormField>
                <FormField label={text.ui.until} id="livro-ate">
                    <Input type="month" value={bookUntil} onChange={(e) => setBookUntil(e.target.value)} />
                </FormField>
                <Link className={buttonClasses('primary')} href={href}>
                    {text.ui.openBook}
                </Link>
            </div>
        </Card>
    );
}
