import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { Button, FormField, Input, Select } from '../../ui';

const t = text.nfse;

export function TakerDocumentForm({ invoiceId, onSaved }: { invoiceId: number; onSaved: () => void }) {
    const form = useForm({ document_kind: 'cnpj', document: '' });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/erp/financeiro/faturamento/${invoiceId}/nfse/tomador-documento`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onSaved,
        });
    }
    return (
        <form className="grid gap-2 rounded-control border border-border p-3" onSubmit={submit}>
            <p className="text-sm font-semibold text-foreground">{t.takerDocTitle}</p>
            <FormField label={t.takerDocKind} error={form.errors.document_kind}>
                <Select value={form.data.document_kind} onChange={(e) => form.setData('document_kind', e.target.value)}>
                    <option value="cnpj">CNPJ</option>
                    <option value="cpf">CPF</option>
                </Select>
            </FormField>
            <FormField label={t.takerDocValue} error={form.errors.document}>
                <Input required value={form.data.document} onChange={(e) => form.setData('document', e.target.value)} />
            </FormField>
            <Button type="submit" variant="secondary" disabled={form.processing}>
                {t.saveTakerDoc}
            </Button>
        </form>
    );
}
