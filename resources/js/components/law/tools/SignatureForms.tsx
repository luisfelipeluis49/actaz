import { useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { signaturesPtBR as t } from '../../../i18n/signatures';
import { Button, Card, FormField, Input, Select, Textarea } from '../../ui';
import { type RequestRow, SIGNATURES_PAGE as PAGE } from './signature-types';

function CreateFields({ documents }: { documents: { id: number; title: string }[] }) {
    const form = useForm({ vault_document_id: '', signers: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(PAGE, { preserveScroll: true });
    };
    return (
        <form onSubmit={submit} className="grid gap-3 md:grid-cols-2">
            <FormField id="sig-document" label={t.create.document}>
                <Select
                    value={form.data.vault_document_id}
                    onChange={(e) => form.setData('vault_document_id', e.target.value)}
                    required
                    placeholder={t.create.chooseDocument}
                    options={documents.map((doc) => ({ value: String(doc.id), label: doc.title }))}
                />
            </FormField>
            <FormField id="sig-signers" label={t.create.signers} hint={t.create.signersHint}>
                <Textarea
                    rows={3}
                    value={form.data.signers}
                    onChange={(e) => form.setData('signers', e.target.value)}
                    placeholder="Maria Silva | maria.silva@example.com.br"
                    required
                />
            </FormField>
            <div className="md:col-span-2">
                <Button type="submit" disabled={form.processing}>
                    {t.create.submit}
                </Button>
            </div>
        </form>
    );
}

export function SignatureCreateForm({ documents }: { documents: { id: number; title: string }[] }) {
    return (
        <Card as="section" aria-labelledby="signature-create-title" className="p-4">
            <h2 id="signature-create-title" className="mb-3 text-base font-semibold text-foreground">
                {t.create.title}
            </h2>
            {documents.length === 0 ? (
                <p className="text-sm text-foreground-muted">{t.create.noDocuments}</p>
            ) : (
                <CreateFields documents={documents} />
            )}
        </Card>
    );
}

function useSendForm(request: RequestRow) {
    const form = useForm({ revision: String(request.revision), confirmed_sha256: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${PAGE}/${request.id}/envio`, { preserveScroll: true });
    };
    const [acknowledged, setAcknowledged] = useState(false);
    return { form, submit, acknowledged, setAcknowledged };
}

export function SignatureSendForm({ request }: { request: RequestRow }) {
    const { form, submit, acknowledged, setAcknowledged } = useSendForm(request);
    return (
        <form onSubmit={submit} className="space-y-3 rounded-control border border-border bg-surface-subtle p-4">
            <h3 className="font-semibold text-foreground">{t.send.title}</h3>
            <p className="text-foreground">{t.send.explain}</p>
            <p className="font-mono text-xs break-all text-foreground" aria-label={t.detail.digest}>
                {request.document_sha256}
            </p>
            <FormField id="sig-confirm" label={t.send.confirm}>
                <Input
                    className="font-mono"
                    value={form.data.confirmed_sha256}
                    onChange={(e) => form.setData('confirmed_sha256', e.target.value.trim())}
                    autoComplete="off"
                    spellCheck={false}
                    required
                />
            </FormField>
            <label className="flex items-center gap-2 text-foreground">
                <input
                    type="checkbox"
                    checked={acknowledged}
                    onChange={(e) => setAcknowledged(e.target.checked)}
                    className="ax-focus-ring size-4 accent-primary"
                />
                {t.send.ack}
            </label>
            <Button
                type="submit"
                disabled={form.processing || !acknowledged || form.data.confirmed_sha256.length !== 64}
            >
                {t.send.submit}
            </Button>
        </form>
    );
}
