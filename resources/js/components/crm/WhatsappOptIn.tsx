import { useForm } from '@inertiajs/react';
import { type FormEvent, useId, useState } from 'react';

import { chatText } from '../../i18n/crm-inbox';
import { whatsappText } from '../../i18n/whatsapp';
import { Badge, Button, Dialog, FormField, Textarea } from '../ui';
import { FormErrors, formatTs, type ThreadItem } from './whatsapp-types';

const text = whatsappText.optIn;

/** Consent status of the thread: opt-out wins over a previous opt-in. */
export function OptInBadge({ thread }: { thread: ThreadItem }) {
    if (thread.opted_out) {
        return (
            <span className="inline-flex flex-wrap items-center gap-1.5">
                <Badge tone="danger" data-opt-in="opted-out">
                    {text.statusOptedOut}
                </Badge>
                {thread.opted_out_at && (
                    <span className="text-xs text-foreground-muted">
                        {chatText.since(formatTs(thread.opted_out_at))}
                    </span>
                )}
            </span>
        );
    }
    if (thread.opted_in) {
        return (
            <span className="inline-flex flex-wrap items-center gap-1.5">
                <Badge tone="success" data-opt-in="registered">
                    {text.statusRegistered}
                </Badge>
                {thread.opted_in_at && (
                    <span className="text-xs text-foreground-muted">
                        {chatText.since(formatTs(thread.opted_in_at))}
                    </span>
                )}
            </span>
        );
    }
    return (
        <Badge tone="warning" data-opt-in="missing">
            {text.statusMissing}
        </Badge>
    );
}

function RegrantConfirm({
    checked,
    error,
    onChange,
}: {
    checked: boolean;
    error?: string;
    onChange: (v: boolean) => void;
}) {
    const id = useId();
    return (
        <div className="space-y-1">
            <label htmlFor={id} className="flex items-start gap-2 text-sm text-foreground">
                <input
                    id={id}
                    type="checkbox"
                    checked={checked}
                    onChange={(e) => onChange(e.target.checked)}
                    aria-invalid={error ? true : undefined}
                    className="ax-focus-ring mt-0.5 size-4 accent-primary"
                />
                <span>{text.confirmRegrant}</span>
            </label>
            {error && (
                <p role="alert" className="text-sm font-medium text-danger">
                    {error}
                </p>
            )}
        </div>
    );
}

function useOptInForm(thread: ThreadItem, onDone: () => void) {
    const form = useForm({ evidence: '', regrant: false });
    function submit(e: FormEvent) {
        e.preventDefault();
        form.clearErrors();
        if (thread.opted_out && !form.data.regrant) return form.setError('regrant', text.confirmRegrantRequired);
        if (thread.opted_out && !form.data.evidence.trim()) return form.setError('evidence', text.evidenceRequired);
        form.transform((data) => ({
            evidence: data.evidence.trim() || undefined,
            regrant: thread.opted_out && data.regrant,
        }));
        form.post(`/erp/crm/whatsapp/${thread.id}/opt-in`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => {
                form.reset();
                onDone();
            },
        });
    }
    return { form, submit };
}

type OptInFormProps = ReturnType<typeof useOptInForm> & { thread: ThreadItem; formId: string };

function OptInForm({ thread, formId, form, submit }: OptInFormProps) {
    return (
        <form id={formId} onSubmit={submit} noValidate className="space-y-4" aria-busy={form.processing || undefined}>
            <FormField
                label={text.evidenceLabel}
                hint={text.evidenceHint}
                error={form.errors.evidence}
                required={thread.opted_out}
            >
                <Textarea
                    rows={3}
                    maxLength={500}
                    value={form.data.evidence}
                    onChange={(e) => form.setData('evidence', e.target.value)}
                />
            </FormField>
            {thread.opted_out && (
                <RegrantConfirm
                    checked={form.data.regrant}
                    error={form.errors.regrant}
                    onChange={(v) => form.setData('regrant', v)}
                />
            )}
            <FormErrors errors={form.errors} shown={['evidence', 'regrant']} />
        </form>
    );
}

/** "Registrar opt-in" / "Reativar opt-in" button and its dialog. Hidden once an active opt-in exists. */
export function OptInControl({ thread }: { thread: ThreadItem }) {
    const [open, setOpen] = useState(false);
    const formId = `whatsapp-opt-in-${thread.id}`;
    const close = () => setOpen(false);
    const { form, submit } = useOptInForm(thread, close);
    if (thread.opted_in && !thread.opted_out) return null;
    const footer = (
        <>
            <Button variant="secondary" onClick={close}>
                {text.cancel}
            </Button>
            <Button type="submit" form={formId} loading={form.processing}>
                {thread.opted_out ? text.submitRegrant : text.submit}
            </Button>
        </>
    );
    return (
        <>
            <Button size="sm" variant="secondary" onClick={() => setOpen(true)} data-opt-in-action="open">
                {thread.opted_out ? text.regrant : text.record}
            </Button>
            <Dialog
                open={open}
                onClose={close}
                title={thread.opted_out ? text.regrantDialogTitle : text.dialogTitle}
                description={thread.opted_out ? text.regrantDescription : text.dialogDescription}
                closeLabel={text.close}
                closeOnBackdrop={false}
                footer={footer}
            >
                <OptInForm thread={thread} formId={formId} form={form} submit={submit} />
            </Dialog>
        </>
    );
}
