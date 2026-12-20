import { useForm } from '@inertiajs/react';
import { type FormEvent, useId, useState } from 'react';

import { contactTypeLabels, watchlistBasePath, watchlistText } from '../../../i18n/publicationWatchlists';
import { Button, Dialog, FormField, Input, Select, Textarea } from '../../ui';
import { ErrorText } from './ErrorText';
import { type ContactOption, firstError, httpErrorMessage } from './types';

const text = watchlistText.add;
const MIN_CHARS = 5;

type Mode = 'contact' | 'custom_term';

interface FormData {
    kind: Mode;
    contact_id: string;
    term: string;
    purpose_note: string;
}

function ModeOption({
    mode,
    current,
    label,
    hint,
    onSelect,
}: {
    mode: Mode;
    current: Mode;
    label: string;
    hint: string;
    onSelect: (m: Mode) => void;
}) {
    const id = useId();
    return (
        <label
            htmlFor={id}
            className="flex flex-1 items-start gap-2 rounded-control border border-border-strong bg-surface p-3 text-sm"
        >
            <input
                id={id}
                type="radio"
                name="watchlist-kind"
                value={mode}
                checked={current === mode}
                onChange={() => onSelect(mode)}
                className="ax-focus-ring mt-0.5 size-4 accent-primary"
            />
            <span>
                <span className="block font-medium text-foreground">{label}</span>
                <span className="block text-foreground-muted">{hint}</span>
            </span>
        </label>
    );
}

function ModeSelector({ current, onSelect }: { current: Mode; onSelect: (m: Mode) => void }) {
    return (
        <fieldset className="space-y-2">
            <legend className="mb-2 text-sm font-medium text-foreground">{text.modeLegend}</legend>
            <div className="flex flex-col gap-2 sm:flex-row">
                <ModeOption
                    mode="contact"
                    current={current}
                    label={text.modeContact}
                    hint={text.modeContactHint}
                    onSelect={onSelect}
                />
                <ModeOption
                    mode="custom_term"
                    current={current}
                    label={text.modeTerm}
                    hint={text.modeTermHint}
                    onSelect={onSelect}
                />
            </div>
        </fieldset>
    );
}

function validate(data: FormData): Partial<Record<keyof FormData, string>> | null {
    if (data.kind === 'contact') {
        return data.contact_id ? null : { contact_id: text.contactRequired };
    }
    const errors: Partial<Record<keyof FormData, string>> = {};
    if (data.term.trim().length < MIN_CHARS) errors.term = text.termTooShort;
    if (data.purpose_note.trim().length < MIN_CHARS) errors.purpose_note = text.purposeTooShort;
    return Object.keys(errors).length > 0 ? errors : null;
}

/** What the server receives: a contact watchlist never carries a term (derived from the contact's name, LGPD). */
function payload(data: FormData) {
    if (data.kind === 'contact') {
        return { kind: 'contact', contact_id: Number(data.contact_id), term: null, purpose_note: null };
    }
    return { kind: 'custom_term', contact_id: null, term: data.term.trim(), purpose_note: data.purpose_note.trim() };
}

function useAddForm(onDone: () => void) {
    const form = useForm<FormData>({
        kind: 'contact',
        contact_id: '',
        term: '',
        purpose_note: '',
    });
    const [serverError, setServerError] = useState('');
    function submit(event: FormEvent) {
        event.preventDefault();
        form.clearErrors();
        setServerError('');
        const errors = validate(form.data);
        if (errors) return form.setError(errors);
        form.transform(payload);
        form.post(watchlistBasePath, {
            preserveScroll: true,
            onSuccess: () => {
                form.reset();
                onDone();
            },
            onHttpException: (response) => {
                setServerError(httpErrorMessage(response, text.failed));
                return false;
            },
        });
    }
    return { form, submit, serverError };
}

function ContactFields({
    contacts,
    value,
    error,
    onChange,
}: {
    contacts: ContactOption[];
    value: string;
    error?: string;
    onChange: (v: string) => void;
}) {
    if (contacts.length === 0) {
        return <p className="text-sm text-foreground-muted">{text.noContacts}</p>;
    }
    const options = contacts.map((c) => ({
        value: String(c.id),
        label: `${c.name} (${contactTypeLabels[c.contact_type] ?? c.contact_type})`,
    }));
    return (
        <FormField label={text.contactLabel} hint={text.modeContactHint} error={error} required>
            <Select
                options={options}
                placeholder={text.contactPlaceholder}
                value={value}
                onChange={(e) => onChange(e.target.value)}
            />
        </FormField>
    );
}

type AddForm = ReturnType<typeof useAddForm>['form'];

function TermFields({ form }: { form: AddForm }) {
    return (
        <>
            <FormField label={text.termLabel} hint={text.termHint} error={form.errors.term} required>
                <Input maxLength={200} value={form.data.term} onChange={(e) => form.setData('term', e.target.value)} />
            </FormField>
            <FormField label={text.purposeLabel} hint={text.purposeHint} error={form.errors.purpose_note} required>
                <Textarea
                    rows={3}
                    maxLength={500}
                    value={form.data.purpose_note}
                    onChange={(e) => form.setData('purpose_note', e.target.value)}
                />
            </FormField>
        </>
    );
}

type AddFormProps = { formId: string; contacts: ContactOption[] } & ReturnType<typeof useAddForm>;

function AddWatchlistForm({ formId, contacts, form, submit, serverError }: AddFormProps) {
    const otherError = serverError || firstError(form.errors, ['contact_id', 'term', 'purpose_note']);
    const contactTermError = form.data.kind === 'contact' ? form.errors.term : undefined;
    return (
        <form id={formId} onSubmit={submit} noValidate className="space-y-4" aria-busy={form.processing || undefined}>
            <p className="rounded-card border border-info bg-info-subtle px-4 py-3 text-sm text-info-emphasis">
                {watchlistText.lgpd}
            </p>
            <ModeSelector current={form.data.kind} onSelect={(m) => form.setData('kind', m)} />
            {form.data.kind === 'contact' ? (
                <ContactFields
                    contacts={contacts}
                    value={form.data.contact_id}
                    error={form.errors.contact_id ?? contactTermError}
                    onChange={(v) => form.setData('contact_id', v)}
                />
            ) : (
                <TermFields form={form} />
            )}
            <ErrorText message={otherError} />
        </form>
    );
}

/** "Adicionar monitoramento" button and its dialog (managers only). */
export function AddWatchlistControl({ contacts }: { contacts: ContactOption[] }) {
    const [open, setOpen] = useState(false);
    const state = useAddForm(() => setOpen(false));
    const formId = 'publication-watchlist-add';
    return (
        <>
            <Button onClick={() => setOpen(true)} data-watchlist-add="open">
                {text.open}
            </Button>
            <Dialog
                open={open}
                onClose={() => setOpen(false)}
                title={text.title}
                description={text.description}
                closeLabel={text.close}
                closeOnBackdrop={false}
                footer={
                    <>
                        <Button variant="ghost" onClick={() => setOpen(false)}>
                            {text.cancel}
                        </Button>
                        <Button type="submit" form={formId} loading={state.form.processing}>
                            {text.submit}
                        </Button>
                    </>
                }
            >
                <AddWatchlistForm formId={formId} contacts={contacts} {...state} />
            </Dialog>
        </>
    );
}
