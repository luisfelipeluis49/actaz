import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { connectorsPtBR as t } from '../../../../i18n/connectors';
import { vaultPtBR } from '../../../../i18n/vault';
import { Button, Card, FormField, Input, Select } from '../../../ui';
import { xsrfToken } from '../templates/shared';
import type { ExternalItem, ImportOptions } from './types';

function useImportForm(item: ExternalItem, onDone: () => void) {
    const form = useForm({
        drive_id: item.drive_id,
        item_id: item.item_id,
        title: item.name.slice(0, 255),
        kind: 'other',
        legal_case_id: '',
        contact_id: '',
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post('/erp/juridico/arquivos-externos/importar', {
            headers: { 'X-XSRF-TOKEN': xsrfToken() },
            onSuccess: () => {
                onDone();
                form.reset();
            },
        });
    };
    return { form, submit };
}

type ImportForm = ReturnType<typeof useImportForm>['form'];

function LinkSelects({ form, options }: { form: ImportForm; options: ImportOptions }) {
    return (
        <div className="grid gap-4 sm:grid-cols-3">
            <FormField id="import-kind" label={t.documentKind}>
                <Select
                    value={form.data.kind}
                    onChange={(e) => form.setData('kind', e.target.value)}
                    options={options.kinds.map((kind) => ({ value: kind, label: vaultPtBR.kindLabels[kind] ?? kind }))}
                />
            </FormField>
            <FormField id="import-case" label={t.linkedCase}>
                <Select
                    value={form.data.legal_case_id}
                    onChange={(e) => form.setData('legal_case_id', e.target.value)}
                    placeholder={t.noLink}
                    options={options.cases.map((c) => ({ value: String(c.id), label: c.label }))}
                />
            </FormField>
            <FormField id="import-contact" label={t.linkedContact}>
                <Select
                    value={form.data.contact_id}
                    onChange={(e) => form.setData('contact_id', e.target.value)}
                    placeholder={t.noLink}
                    options={options.contacts.map((c) => ({ value: String(c.id), label: c.name }))}
                />
            </FormField>
        </div>
    );
}

export function ExternalImportForm({
    item,
    options,
    onClose,
}: {
    item: ExternalItem;
    options: ImportOptions;
    onClose: () => void;
}) {
    const { form, submit } = useImportForm(item, onClose);
    return (
        <Card as="section" className="max-w-2xl border-info/40 p-6">
            <h2 className="text-base font-semibold text-foreground">{t.importTitle}</h2>
            <p className="mt-1 text-xs text-foreground-muted">{item.path}</p>
            <form onSubmit={submit} className="mt-4 space-y-4">
                <FormField id="import-title" label={t.documentTitle} error={form.errors.title}>
                    <Input value={form.data.title} onChange={(e) => form.setData('title', e.target.value)} required />
                </FormField>
                <LinkSelects form={form} options={options} />
                {form.errors.item_id && (
                    <p role="alert" className="text-sm text-danger">
                        {form.errors.item_id}
                    </p>
                )}
                <div className="flex items-center gap-3">
                    <Button type="submit" disabled={form.processing}>
                        {form.processing ? t.importing : t.importSubmit}
                    </Button>
                    <Button variant="secondary" onClick={onClose}>
                        {t.cancelImport}
                    </Button>
                </div>
            </form>
        </Card>
    );
}
