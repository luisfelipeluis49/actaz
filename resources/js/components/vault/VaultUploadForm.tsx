import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { vaultPtBR as t } from '../../i18n/vault';
import { useUploadCheck } from '../../lib/useUploadCheck';
import { Reveal } from '../motion';
import { Button, Card, FormField, Input, Select } from '../ui';
import { FileInput } from '../law/tools/FileInput';
import { xsrfToken } from './types';

const INITIAL = {
    title: '',
    kind: 'other',
    legal_case_id: '',
    contact_id: '',
    lifecycle_state: 'arquivado',
    requires_review: false,
    document_origin: 'nato_digital',
    digitized_at: '',
    digitized_by_name: '',
    digitization_document_type: '',
    digitization_process: '',
    file: null as File | null,
};

type UploadForm = ReturnType<typeof useForm<typeof INITIAL>>;
type TextKey = Exclude<keyof typeof INITIAL, 'requires_review' | 'file'>;

export type VaultUploadOptions = {
    kinds: string[];
    cases: { id: number; label: string }[];
    contacts: { id: number; name: string }[];
};

function bind(form: UploadForm, key: TextKey) {
    return {
        value: form.data[key],
        onChange: (event: { target: { value: string } }) => form.setData(key, event.target.value),
    };
}

function LinkFields({ form, options }: { form: UploadForm; options: VaultUploadOptions }) {
    return (
        <>
            <FormField label={t.kind} id="vault-kind" error={form.errors.kind}>
                <Select
                    {...bind(form, 'kind')}
                    options={options.kinds.map((k) => ({ value: k, label: t.kindLabels[k] ?? k }))}
                />
            </FormField>
            <FormField label={t.linkedCase} id="vault-case" error={form.errors.legal_case_id}>
                <Select
                    {...bind(form, 'legal_case_id')}
                    placeholder={t.noLink}
                    options={options.cases.map((c) => ({ value: String(c.id), label: c.label }))}
                />
            </FormField>
            <FormField label={t.linkedContact} id="vault-contact" error={form.errors.contact_id}>
                <Select
                    {...bind(form, 'contact_id')}
                    placeholder={t.noLink}
                    options={options.contacts.map((c) => ({ value: String(c.id), label: c.name }))}
                />
            </FormField>
        </>
    );
}

function LifecycleFields({ form }: { form: UploadForm }) {
    return (
        <>
            <FormField label={t.initialLifecycle} id="vault-lifecycle">
                <Select {...bind(form, 'lifecycle_state')}>
                    <option value="arquivado">{t.lifecycleLabels.arquivado}</option>
                    <option value="rascunho">{t.lifecycleLabels.rascunho}</option>
                    <option value="solicitado">{t.lifecycleLabels.solicitado}</option>
                </Select>
            </FormField>
            <FormField label={t.originLabel} id="vault-origin">
                <Select {...bind(form, 'document_origin')}>
                    <option value="nato_digital">{t.originLabels.nato_digital}</option>
                    <option value="digitalizado">{t.originLabels.digitalizado}</option>
                </Select>
            </FormField>
        </>
    );
}

function DigitizationFields({ form }: { form: UploadForm }) {
    return (
        <>
            <FormField label={t.digitizedAt} id="vault-digitized-at">
                <Input type="date" required {...bind(form, 'digitized_at')} />
            </FormField>
            <FormField label={t.digitizedByName} id="vault-digitized-by">
                <Input required {...bind(form, 'digitized_by_name')} />
            </FormField>
            <FormField label={t.digitizationDocumentType} id="vault-digitization-type">
                <Input required {...bind(form, 'digitization_document_type')} />
            </FormField>
            <FormField label={t.digitizationProcess} id="vault-digitization-process">
                <Input required {...bind(form, 'digitization_process')} />
            </FormField>
        </>
    );
}

type UploadCheck = ReturnType<typeof useUploadCheck>;

function FileFields({ form, check }: { form: UploadForm; check: UploadCheck }) {
    return (
        <>
            <div className="flex items-center gap-2 md:col-span-2">
                <input
                    id="vault-requires-review"
                    type="checkbox"
                    checked={form.data.requires_review}
                    onChange={(e) => form.setData('requires_review', e.target.checked)}
                    className="ax-focus-ring size-4 rounded border-border-strong accent-primary"
                />
                <label htmlFor="vault-requires-review" className="text-sm text-foreground">
                    {t.requiresReview}
                </label>
            </div>
            <FormField
                label={t.file}
                id="vault-file"
                hint={t.acceptedFiles}
                error={check.problem ?? form.errors.file}
                className="md:col-span-2"
            >
                <FileInput
                    accept="application/pdf,image/jpeg,image/png"
                    required
                    onChange={(event) => form.setData('file', check.take(event.currentTarget))}
                />
            </FormField>
        </>
    );
}

export function VaultUploadForm({ options }: { options: VaultUploadOptions }) {
    const form = useForm(INITIAL);
    const check = useUploadCheck('document');
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post('/erp/juridico/documentos', {
            forceFormData: true,
            preserveState: 'errors',
            headers: { 'X-XSRF-TOKEN': xsrfToken() },
            onHttpException: check.onHttpException,
            onSuccess: () => form.reset(),
        });
    };
    return (
        <Card as="section" className="mb-8 p-5">
            <form onSubmit={submit} className="grid gap-4 md:grid-cols-2">
                <h2 className="text-base font-semibold text-foreground md:col-span-2">{t.addDocument}</h2>
                <FormField label={t.title} id="vault-title" error={form.errors.title}>
                    <Input {...bind(form, 'title')} maxLength={255} required />
                </FormField>
                <LinkFields form={form} options={options} />
                <LifecycleFields form={form} />
                {form.data.document_origin === 'digitalizado' && (
                    <Reveal className="md:col-span-2">
                        <div className="grid gap-4 md:grid-cols-2">
                            <DigitizationFields form={form} />
                        </div>
                    </Reveal>
                )}
                <FileFields form={form} check={check} />
                <div className="md:col-span-2">
                    <Button type="submit" disabled={form.processing}>
                        {form.processing ? t.uploading : t.upload}
                    </Button>
                </div>
            </form>
        </Card>
    );
}
