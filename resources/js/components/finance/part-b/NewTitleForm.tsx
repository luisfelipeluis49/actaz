import { type InertiaFormProps, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { financeTitleText as titlesText } from '../../../i18n/finance';
import { Button, Card, CardTitle, FormField, Input, Select } from '../../ui';
import type { TitleAccount, TitleCategory, TitleKind } from './titles-types';

type NewTitleData = {
    kind: TitleKind;
    category_id: string;
    default_account_id: string;
    contact_id: string;
    legal_case_id: string;
    description: string;
    document_number: string;
    issued_on: string;
    due_on: string;
    competence_month: string;
    amount_brl: string;
    installments: string;
};
type NewTitleForm = InertiaFormProps<NewTitleData>;
type Field = Exclude<keyof NewTitleData, 'kind'>;

function useNewTitleForm(kind: TitleKind) {
    const form = useForm<NewTitleData>({
        kind,
        category_id: '',
        default_account_id: '',
        contact_id: '',
        legal_case_id: '',
        description: '',
        document_number: '',
        issued_on: '',
        due_on: '',
        competence_month: '',
        amount_brl: '',
        installments: '1',
    });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((data) => ({
            ...data,
            category_id: Number(data.category_id),
            default_account_id: data.default_account_id ? Number(data.default_account_id) : null,
            contact_id: data.contact_id ? Number(data.contact_id) : null,
            legal_case_id: data.legal_case_id ? Number(data.legal_case_id) : null,
            installments: Number(data.installments),
        }));
        form.post('/erp/financeiro/titulos');
    }
    return { form, submit };
}

function bind(form: NewTitleForm, field: Field) {
    return {
        value: form.data[field],
        onChange: (e: { target: { value: string } }) => form.setData(field, e.target.value),
    };
}

function ClassificationFields({
    form,
    categories,
    accounts,
}: {
    form: NewTitleForm;
    categories: TitleCategory[];
    accounts: TitleAccount[];
}) {
    return (
        <>
            <FormField label={titlesText.category} id="categoria" error={form.errors.category_id}>
                <Select {...bind(form, 'category_id')} required>
                    <option value="">{titlesText.select}</option>
                    {categories.map((category) => (
                        <option key={category.id} value={category.id}>
                            {category.name}
                        </option>
                    ))}
                </Select>
            </FormField>
            <FormField label={titlesText.defaultAccount} id="conta-padrao">
                <Select {...bind(form, 'default_account_id')}>
                    <option value="">{titlesText.noDefaultAccount}</option>
                    {accounts
                        .filter((account) => account.active)
                        .map((account) => (
                            <option key={account.id} value={account.id}>
                                {account.name}
                            </option>
                        ))}
                </Select>
            </FormField>
        </>
    );
}

function AmountFields({ form }: { form: NewTitleForm }) {
    return (
        <>
            <FormField label={titlesText.totalAmount} id="valor" error={form.errors.amount_brl}>
                <Input inputMode="decimal" {...bind(form, 'amount_brl')} required />
            </FormField>
            <FormField label={titlesText.installments} id="parcelas">
                <Input type="number" min="1" max="60" {...bind(form, 'installments')} required />
            </FormField>
            <FormField label={titlesText.description} id="descricao" error={form.errors.description}>
                <Input maxLength={140} {...bind(form, 'description')} required />
            </FormField>
            <FormField label={titlesText.documentNumber} id="documento">
                <Input maxLength={40} {...bind(form, 'document_number')} />
            </FormField>
        </>
    );
}

function DateAndLinkFields({ form }: { form: NewTitleForm }) {
    return (
        <>
            <FormField label={titlesText.issueDate} id="emissao">
                <Input type="date" {...bind(form, 'issued_on')} required />
            </FormField>
            <FormField label={titlesText.firstDueDate} id="vencimento">
                <Input type="date" {...bind(form, 'due_on')} required />
            </FormField>
            <FormField label={titlesText.competence} id="competencia">
                <Input
                    type="month"
                    value={form.data.competence_month.slice(0, 7)}
                    onChange={(e) => form.setData('competence_month', `${e.target.value}-01`)}
                    required
                />
            </FormField>
            <FormField label={titlesText.contactId} id="contato">
                <Input type="number" min="1" {...bind(form, 'contact_id')} />
            </FormField>
            <FormField label={titlesText.caseId} id="processo">
                <Input type="number" min="1" {...bind(form, 'legal_case_id')} />
            </FormField>
        </>
    );
}

type NewTitleProps = { kind: TitleKind; categories: TitleCategory[]; accounts: TitleAccount[] };

export function NewTitleSection({ kind, categories, accounts }: NewTitleProps) {
    const { form, submit } = useNewTitleForm(kind);
    return (
        <Card as="section" aria-labelledby="new-title" className="p-4 sm:p-5">
            <CardTitle as="h2" id="new-title">
                {titlesText.newTitle}
            </CardTitle>
            <form onSubmit={submit} className="mt-4 grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                <ClassificationFields form={form} categories={categories} accounts={accounts} />
                <AmountFields form={form} />
                <DateAndLinkFields form={form} />
                <Button type="submit" className="self-end" disabled={form.processing}>
                    {kind === 'pagar' ? titlesText.createPayable : titlesText.createReceivable}
                </Button>
            </form>
            <p className="mt-3 text-xs text-foreground-muted">{titlesText.installmentHelp}</p>
        </Card>
    );
}
