import { useForm } from '@inertiajs/react';
import { type FormEvent, useId, useState } from 'react';

import { contactTypeLabels, watchlistBasePath, watchlistText } from '../../../i18n/publicationWatchlists';
import { Button, Dialog, FormField, Select } from '../../ui';
import { ErrorText } from './ErrorText';
import { type CaseOption, type ContactOption, firstError, httpErrorMessage, type WatchlistHit } from './types';

const text = watchlistText.linkDialog;

interface LinkData {
    homonym_confirmed: boolean;
    contact_id: string;
    legal_case_id: string;
}

function HomonymConfirm({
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
            <label
                htmlFor={id}
                className="flex items-start gap-2 rounded-card border border-warning bg-warning-subtle px-4 py-3 text-sm font-medium text-warning-emphasis"
            >
                <input
                    id={id}
                    type="checkbox"
                    required
                    checked={checked}
                    onChange={(e) => onChange(e.target.checked)}
                    aria-invalid={error ? true : undefined}
                    aria-describedby={error ? `${id}-error` : undefined}
                    className="ax-focus-ring mt-0.5 size-4 accent-primary"
                    data-homonym-confirm
                />
                <span>{text.confirm}</span>
            </label>
            {error && (
                <p id={`${id}-error`} role="alert" className="text-sm font-medium text-danger">
                    {error}
                </p>
            )}
        </div>
    );
}

function useLinkForm(hit: WatchlistHit, onDone: () => void) {
    const form = useForm<LinkData>({
        homonym_confirmed: false,
        contact_id: hit.contact_id ? String(hit.contact_id) : '',
        legal_case_id: hit.legal_case_id ? String(hit.legal_case_id) : '',
    });
    const [serverError, setServerError] = useState('');
    function submit(event: FormEvent) {
        event.preventDefault();
        form.clearErrors();
        setServerError('');
        if (!form.data.homonym_confirmed) return form.setError('homonym_confirmed', text.confirmRequired);
        if (!form.data.contact_id && !form.data.legal_case_id) return form.setError('contact_id', text.targetRequired);
        // The revision is read from the live prop at submit time, so a reload never posts a stale one.
        form.transform((data) => ({
            homonym_confirmed: true,
            contact_id: data.contact_id ? Number(data.contact_id) : null,
            legal_case_id: data.legal_case_id ? Number(data.legal_case_id) : null,
            revision: hit.revision,
        }));
        form.post(`${watchlistBasePath}/resultados/${hit.id}/vincular`, {
            preserveScroll: true,
            onSuccess: onDone,
            onHttpException: (response) => {
                setServerError(httpErrorMessage(response, text.failed));
                return false;
            },
        });
    }
    return { form, submit, serverError };
}

type LinkState = ReturnType<typeof useLinkForm>;

function TargetFields({
    form,
    contacts,
    cases,
}: {
    form: LinkState['form'];
    contacts: ContactOption[];
    cases: CaseOption[];
}) {
    const contactOptions = contacts.map((c) => ({
        value: String(c.id),
        label: `${c.name} (${contactTypeLabels[c.contact_type] ?? c.contact_type})`,
    }));
    const caseOptions = cases.map((c) => ({
        value: String(c.id),
        label: c.case_number ? `${c.title} — ${c.case_number}` : c.title,
    }));
    return (
        <>
            <FormField label={text.contactLabel} hint={text.targetHint} error={form.errors.contact_id}>
                <Select
                    options={contactOptions}
                    placeholder={text.contactPlaceholder}
                    value={form.data.contact_id}
                    onChange={(e) => form.setData('contact_id', e.target.value)}
                    data-link-contact
                />
            </FormField>
            <FormField label={text.caseLabel} error={form.errors.legal_case_id}>
                <Select
                    options={caseOptions}
                    placeholder={text.casePlaceholder}
                    value={form.data.legal_case_id}
                    onChange={(e) => form.setData('legal_case_id', e.target.value)}
                    data-link-case
                />
            </FormField>
        </>
    );
}

function LinkForm({
    formId,
    contacts,
    cases,
    form,
    submit,
    serverError,
}: {
    formId: string;
    contacts: ContactOption[];
    cases: CaseOption[];
} & LinkState) {
    const otherError = serverError || firstError(form.errors, ['homonym_confirmed', 'contact_id', 'legal_case_id']);
    return (
        <form id={formId} onSubmit={submit} noValidate className="space-y-4" aria-busy={form.processing || undefined}>
            <HomonymConfirm
                checked={form.data.homonym_confirmed}
                error={form.errors.homonym_confirmed}
                onChange={(v) => form.setData('homonym_confirmed', v)}
            />
            <TargetFields form={form} contacts={contacts} cases={cases} />
            <ErrorText message={otherError} data-link-error />
        </form>
    );
}

/** "Vincular resultado": explicit homonym confirmation, then a contact and/or case. */
export function LinkHitDialog({
    hit,
    contacts,
    cases,
    onClose,
}: {
    hit: WatchlistHit;
    contacts: ContactOption[];
    cases: CaseOption[];
    onClose: () => void;
}) {
    const state = useLinkForm(hit, onClose);
    const formId = `watchlist-link-${hit.id}`;
    return (
        <Dialog
            open
            onClose={onClose}
            title={text.title}
            description={text.description}
            closeLabel={text.close}
            closeOnBackdrop={false}
            footer={
                <>
                    <Button variant="ghost" onClick={onClose}>
                        {text.cancel}
                    </Button>
                    <Button type="submit" form={formId} loading={state.form.processing}>
                        {text.submit}
                    </Button>
                </>
            }
        >
            <LinkForm formId={formId} contacts={contacts} cases={cases} {...state} />
        </Dialog>
    );
}
