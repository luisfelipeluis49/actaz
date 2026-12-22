import { Form, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { crm, retentionText } from '../../../i18n/crm';
import { contactText as text } from '../../../i18n/crm-contact';
import { Button, Dialog, FormField, Input, Notice, Textarea } from '../../ui';

/** The page's rare tasks, one at a time. */
export type ContactTask = 'triage' | 'merge' | 'erase';

type TaskProps = { open: boolean; onClose: () => void };

const ERASURE_FORM = 'erasure-form';

/** LGPD erasure. Focus starts on "Cancelar", the safe choice. */
export function ErasureDialog({ contactId, open, onClose }: TaskProps & { contactId: number }) {
    const form = useForm<{ erasure?: string }>({});
    const submit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        form.post(`/erp/crm/contatos/${contactId}/eliminacao`, { preserveScroll: true });
    };
    const footer = (
        <>
            <Button variant="secondary" data-autofocus onClick={onClose}>
                {retentionText.cancel}
            </Button>
            <Button type="submit" form={ERASURE_FORM} variant="danger" loading={form.processing}>
                {retentionText.confirm}
            </Button>
        </>
    );
    return (
        <Dialog open={open} onClose={onClose} title={retentionText.erase} footer={footer}>
            <form id={ERASURE_FORM} onSubmit={submit} className="space-y-3 text-sm">
                {form.errors.erasure && (
                    <Notice tone="danger" role="alert">
                        {form.errors.erasure}
                    </Notice>
                )}
                <p>{retentionText.deleted}</p>
                <p className="text-foreground-muted">{retentionText.retained}</p>
            </form>
        </Dialog>
    );
}

const TRIAGE_FORM = 'triage-form';

type TriageProps = TaskProps & { opportunityId?: number; subject: string | null; description: string | null };

function TriageForm({ opportunityId, subject, description, onClose, onBusy }: TriageProps & { onBusy: Busy }) {
    return (
        <Form
            id={TRIAGE_FORM}
            method="patch"
            action={`/erp/crm/oportunidades/${opportunityId}/triagem`}
            options={{ preserveScroll: true, preserveState: true }}
            onStart={() => onBusy(true)}
            onFinish={() => onBusy(false)}
            onSuccess={onClose}
            className="space-y-4"
        >
            {({ errors }) => (
                <>
                    <FormField label={crm.subject} hint={text.subjectHint} error={errors.subject}>
                        <Input name="subject" defaultValue={subject ?? ''} maxLength={200} />
                    </FormField>
                    <FormField label={crm.description} error={errors.description}>
                        <Textarea name="description" defaultValue={description ?? ''} maxLength={5000} rows={6} />
                    </FormField>
                </>
            )}
        </Form>
    );
}

type Busy = (busy: boolean) => void;

/** What the person asked for, corrected by whoever assists on the opportunity. */
export function TriageDialog(props: TriageProps) {
    const { open, onClose } = props;
    const [busy, setBusy] = useState(false);
    const footer = (
        <>
            <Button variant="secondary" onClick={onClose}>
                {text.cancel}
            </Button>
            <Button type="submit" form={TRIAGE_FORM} loading={busy}>
                {text.saveTriage}
            </Button>
        </>
    );
    return (
        <Dialog open={open} onClose={onClose} closeOnBackdrop={false} title={text.editTriage} footer={footer}>
            <TriageForm {...props} onBusy={setBusy} />
        </Dialog>
    );
}
