import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { filingText as t } from '../../../i18n/filingPackages';
import { Button, Dialog, FormField, Input, Select, Textarea } from '../../ui';
import { choiceClass } from '../../deadlines/surface';
import { caseOptionLabel } from './PackagesFilters';
import type { CaseCandidate, OptionItem } from './types';

type CreateData = {
    case_id: string;
    title: string;
    petition_kind: string;
    cnj_number: string;
    classe_processual: string;
    assunto_processual: string;
    notes: string;
    double_check_required: boolean;
};

type CreateForm = InertiaFormProps<CreateData>;

const blankToNull = (value: string) => (value.trim() === '' ? null : value.trim());

/** Request body of `StorePackageInput`: the case goes in the URL, blank optionals are sent as null. */
export function createPayload(data: CreateData) {
    return {
        title: data.title.trim(),
        petition_kind: data.petition_kind,
        cnj_number: blankToNull(data.cnj_number),
        classe_processual: blankToNull(data.classe_processual),
        assunto_processual: blankToNull(data.assunto_processual),
        notes: blankToNull(data.notes),
        double_check_required: data.double_check_required,
    };
}

function TextField({
    form,
    name,
    label,
    hint,
}: {
    form: CreateForm;
    name: keyof CreateData;
    label: string;
    hint?: string;
}) {
    return (
        <FormField id={`create-${name}`} label={label} hint={hint} error={form.errors[name]}>
            <Input name={name} value={String(form.data[name])} onChange={(e) => form.setData(name, e.target.value)} />
        </FormField>
    );
}

function CaseAndKind({ form, cases, kinds }: { form: CreateForm; cases: CaseCandidate[]; kinds: OptionItem[] }) {
    return (
        <>
            <FormField id="create-case" label={t.create.case} required error={form.errors.case_id}>
                <Select
                    name="case_id"
                    value={form.data.case_id}
                    onChange={(e) => form.setData('case_id', e.target.value)}
                    placeholder={t.create.chooseCase}
                    options={cases.map((c) => ({ value: String(c.id), label: caseOptionLabel(c) }))}
                />
            </FormField>
            <FormField id="create-title" label={t.create.packageTitle} required error={form.errors.title}>
                <Input
                    name="title"
                    maxLength={200}
                    value={form.data.title}
                    onChange={(e) => form.setData('title', e.target.value)}
                />
            </FormField>
            <FormField id="create-kind" label={t.create.kind} required error={form.errors.petition_kind}>
                <Select
                    name="petition_kind"
                    value={form.data.petition_kind}
                    onChange={(e) => form.setData('petition_kind', e.target.value)}
                    placeholder={t.create.chooseKind}
                    options={kinds}
                />
            </FormField>
        </>
    );
}

function OptionalFields({ form }: { form: CreateForm }) {
    return (
        <>
            <TextField form={form} name="cnj_number" label={t.create.cnj} hint={t.create.cnjHint} />
            <TextField form={form} name="classe_processual" label={t.create.classe} />
            <TextField form={form} name="assunto_processual" label={t.create.assunto} />
            <FormField id="create-notes" label={t.create.notes} error={form.errors.notes}>
                <Textarea
                    name="notes"
                    rows={3}
                    value={form.data.notes}
                    onChange={(e) => form.setData('notes', e.target.value)}
                />
            </FormField>
            <div className="flex items-start gap-2">
                <input
                    id="create-double-check"
                    name="double_check_required"
                    type="checkbox"
                    checked={form.data.double_check_required}
                    onChange={(e) => form.setData('double_check_required', e.target.checked)}
                    className={`${choiceClass} mt-0.5`}
                />
                <label htmlFor="create-double-check" className="text-sm text-foreground">
                    {t.create.doubleCheck}
                </label>
            </div>
        </>
    );
}

function useCreateForm(defaultCaseId: number | null, onDone: () => void) {
    const form = useForm<CreateData>({
        case_id: defaultCaseId ? String(defaultCaseId) : '',
        title: '',
        petition_kind: '',
        cnj_number: '',
        classe_processual: '',
        assunto_processual: '',
        notes: '',
        double_check_required: false,
    });
    form.transform((data) => createPayload(data) as unknown as CreateData);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (!form.data.case_id) {
            form.setError('case_id', 'Selecione o processo.');
            return;
        }
        form.post(`/erp/juridico/cases/${form.data.case_id}/peticionamento`, { onSuccess: onDone });
    };
    return { form, submit };
}

type DialogProps = { cases: CaseCandidate[]; kinds: OptionItem[]; defaultCaseId: number | null };

/** "Novo pacote de petição": creates a draft package on the chosen case. */
export default function NewPackageDialog({ cases, kinds, defaultCaseId }: DialogProps) {
    const [open, setOpen] = useState(false);
    const { form, submit } = useCreateForm(defaultCaseId, () => setOpen(false));
    const footer = (
        <>
            <Button type="button" variant="secondary" onClick={() => setOpen(false)}>
                {t.create.cancel}
            </Button>
            <Button type="submit" form="filing-create-form" disabled={form.processing}>
                {t.create.submit}
            </Button>
        </>
    );
    return (
        <>
            <Button type="button" onClick={() => setOpen(true)}>
                {t.create.open}
            </Button>
            <Dialog
                open={open}
                onClose={() => setOpen(false)}
                title={t.create.title}
                description={t.create.description}
                footer={footer}
                closeOnBackdrop={false}
            >
                <form id="filing-create-form" onSubmit={submit} noValidate className="space-y-4">
                    <CaseAndKind form={form} cases={cases} kinds={kinds} />
                    <OptionalFields form={form} />
                </form>
            </Dialog>
        </>
    );
}
