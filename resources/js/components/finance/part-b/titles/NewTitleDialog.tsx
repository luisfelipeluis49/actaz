import { type InertiaFormProps, useForm } from '@inertiajs/react';

import { Reveal } from '../../../motion';
import { FormField, Input, RecordPicker, Select, useRecordLabel, useToast } from '../../../ui';
import { monthName, shortDate, today } from '../dates';
import { bind, bindMonth } from '../forms/bind';
import { FormDialog, WIDE } from '../forms/FormDialog';
import { MoreOptions } from '../forms/MoreOptions';
import type { TitleAccount, TitleCategory, TitleKind } from '../titles-types';
import { installmentText } from './installments';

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

const numberOrNull = (value: string) => (value ? Number(value) : null);

/** Dates the server requires and few people change: they hold even when their fields are emptied. */
const usualDates = () => ({ issued_on: today(), competence_month: `${today().slice(0, 7)}-01` });

function useNewTitle(kind: TitleKind, onSaved: () => void) {
    const form = useForm<NewTitleData>({
        kind,
        category_id: '',
        default_account_id: '',
        contact_id: '',
        legal_case_id: '',
        description: '',
        document_number: '',
        due_on: '',
        amount_brl: '',
        installments: '1',
        ...usualDates(),
    });
    const { notify } = useToast();
    /* The list is in order of due date, so the new row may be out of sight. */
    const saved = () => {
        const count = Number(form.data.installments);
        notify({ tone: 'success', title: count > 1 ? `${count} parcelas criadas` : 'Conta criada' });
        onSaved();
    };
    const submit = () => {
        form.transform((data) => ({
            ...data,
            category_id: Number(data.category_id),
            default_account_id: numberOrNull(data.default_account_id),
            contact_id: numberOrNull(data.contact_id),
            legal_case_id: numberOrNull(data.legal_case_id),
            document_number: data.document_number.trim() || null,
            issued_on: data.issued_on || usualDates().issued_on,
            competence_month: data.competence_month || usualDates().competence_month,
            installments: Number(data.installments),
        }));
        form.post('/erp/financeiro/titulos', { preserveScroll: true, onSuccess: saved });
    };
    return { form, submit };
}

/** Under the number of instalments, what will be created, as it is typed. */
function Plan({ form }: { form: NewTitleForm }) {
    const { amount_brl: amount, installments, due_on: due } = form.data;
    const plan = installmentText(amount, installments, due);
    if (!plan) return null;
    return (
        <Reveal className={`${WIDE} -mt-1 text-sm text-foreground`} aria-live="polite">
            <p className="tabular-nums">{plan}</p>
            <p className="text-xs text-foreground-muted">
                Um vencimento por mês (Código Civil, art. 132, § 3º). Acréscimo e desconto entram na baixa.
            </p>
        </Reveal>
    );
}

/** What it is, who it is with and how it is classified. */
function Subject({ form, categories }: { form: NewTitleForm; categories: TitleCategory[] }) {
    const { errors, data } = form;
    const contactLabel = useRecordLabel(
        'contact',
        data.kind === 'receber' ? 'Cliente ou contato' : 'Fornecedor ou contato',
    );
    return (
        <>
            <FormField label="Descrição" error={errors.description} className={WIDE}>
                <Input maxLength={140} {...bind(form, 'description')} required />
            </FormField>
            <FormField label={contactLabel} error={errors.contact_id}>
                <RecordPicker
                    kind="contact"
                    name="contact_id"
                    value={data.contact_id}
                    onChange={(id) => form.setData('contact_id', id)}
                    placeholder="Buscar por nome"
                />
            </FormField>
            <FormField label="Categoria" error={errors.category_id}>
                <Select
                    {...bind(form, 'category_id')}
                    required
                    placeholder="Selecione"
                    options={categories.map(({ id, name }) => ({ value: String(id), label: name }))}
                />
            </FormField>
        </>
    );
}

function AmountAndDue({ form }: { form: NewTitleForm }) {
    const { errors, data } = form;
    return (
        <>
            <FormField label="Valor total (R$)" error={errors.amount_brl} className={WIDE}>
                <Input inputMode="decimal" placeholder="0,00" {...bind(form, 'amount_brl')} required />
            </FormField>
            <FormField label="Parcelas" error={errors.installments}>
                <Input type="number" min="1" max="60" {...bind(form, 'installments')} required />
            </FormField>
            <FormField
                label={Number(data.installments) > 1 ? 'Primeiro vencimento' : 'Vencimento'}
                error={errors.due_on}
            >
                <Input type="date" {...bind(form, 'due_on')} required />
            </FormField>
            <Plan form={form} />
        </>
    );
}

const RARE = ['legal_case_id', 'default_account_id', 'document_number', 'issued_on', 'competence_month'];

function RareFields({ form, accounts }: { form: NewTitleForm; accounts: TitleAccount[] }) {
    const { errors, data } = form;
    const usable = accounts.filter((account) => account.active);
    const caseLabel = useRecordLabel('case', 'Processo');
    return (
        <>
            <FormField label={caseLabel} error={errors.legal_case_id} className={WIDE}>
                <RecordPicker
                    kind="case"
                    name="legal_case_id"
                    value={data.legal_case_id}
                    onChange={(id) => form.setData('legal_case_id', id)}
                />
            </FormField>
            <FormField label="Conta da baixa" error={errors.default_account_id}>
                <Select
                    {...bind(form, 'default_account_id')}
                    placeholder="Escolher na baixa"
                    options={usable.map(({ id, name }) => ({ value: String(id), label: name }))}
                />
            </FormField>
            <FormField label="Número do documento" error={errors.document_number}>
                <Input maxLength={40} {...bind(form, 'document_number')} />
            </FormField>
            <FormField label="Emissão" error={errors.issued_on}>
                <Input type="date" {...bind(form, 'issued_on')} required />
            </FormField>
            <FormField label="Competência" error={errors.competence_month}>
                <Input type="month" {...bindMonth(form, 'competence_month')} required />
            </FormField>
        </>
    );
}

type NewTitleProps = {
    kind: TitleKind;
    categories: TitleCategory[];
    accounts: TitleAccount[];
    onClose: () => void;
    onSaved: () => void;
};

export function NewTitleDialog({ kind, categories, accounts, onClose, onSaved }: NewTitleProps) {
    const { form, submit } = useNewTitle(kind, onSaved);
    const issued = form.data.issued_on || usualDates().issued_on;
    const competence = form.data.competence_month || usualDates().competence_month;
    const title = kind === 'receber' ? 'Nova conta a receber' : 'Nova conta a pagar';
    return (
        <FormDialog title={title} form={form} onSubmit={submit} onClose={onClose} submitLabel="Criar conta">
            <Subject form={form} categories={categories} />
            <AmountAndDue form={form} />
            <MoreOptions
                fields={RARE}
                errors={form.errors}
                summary={`Emissão ${shortDate(issued, today())}, competência ${monthName(competence, today())}`}
            >
                <RareFields form={form} accounts={accounts} />
            </MoreOptions>
        </FormDialog>
    );
}
