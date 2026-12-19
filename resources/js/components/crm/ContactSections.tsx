import { Form, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';
import { formatTimestampBR } from '../../i18n/cases';
import { consentPurposeLabels, crm, retentionText, supervisionText, type ConsentPurpose } from '../../i18n/crm';
import { Button, buttonClasses, Dialog } from '../ui';
import { CrmField, crmButton, crmField } from './Fields';

export interface Consent {
    purpose: ConsentPurpose;
    status: 'active' | 'revoked';
    revoked_at: string | null;
}

const dangerButton = buttonClasses('danger');
const sectionClass = 'rounded-card border border-border bg-surface p-5 text-foreground shadow-elev-1';
const headingClass = 'font-serif text-xl leading-tight text-foreground';

/** LGPD erasure: confirm in a modal; Cancelar gets initial focus (the safe choice). */
export function ErasureDialog({ contactId }: { contactId: number }) {
    const [open, setOpen] = useState(false);
    const form = useForm<{ erasure?: string }>({});

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        form.post(`/erp/crm/contatos/${contactId}/eliminacao`, { preserveScroll: true });
    }

    return (
        <>
            <button type="button" className={dangerButton} onClick={() => setOpen(true)}>
                {retentionText.erase}
            </button>
            <Dialog open={open} onClose={() => setOpen(false)} title={retentionText.erase}>
                <p className="text-sm">{retentionText.deleted}</p>
                <p className="mt-2 text-sm">{retentionText.retained}</p>
                <form onSubmit={submit} className="mt-5 space-y-3">
                    {form.errors.erasure && (
                        <p role="alert" className="text-sm font-medium text-danger">
                            {form.errors.erasure}
                        </p>
                    )}
                    <div className="flex flex-wrap justify-end gap-2">
                        <Button variant="secondary" data-autofocus onClick={() => setOpen(false)}>
                            {retentionText.cancel}
                        </Button>
                        <button type="submit" className={dangerButton} disabled={form.processing}>
                            {retentionText.confirm}
                        </button>
                    </div>
                </form>
            </Dialog>
        </>
    );
}

export function ContactFacts({ rows }: { rows: [string, string | null][] }) {
    return (
        <dl className={`space-y-3 text-sm ${sectionClass}`}>
            {rows.map(
                ([label, value]) =>
                    value && (
                        <div key={label}>
                            <dt className="font-medium">{label}</dt>
                            <dd className="whitespace-pre-wrap [overflow-wrap:anywhere]">{value}</dd>
                        </div>
                    ),
            )}
        </dl>
    );
}

function revokeMessage(purpose: ConsentPurpose) {
    return purpose === 'service_sensitive_data'
        ? `${crm.revokeConfirm}\n\n${crm.revokeSensitiveConfirm}`
        : crm.revokeConfirm;
}

function ConsentRow({
    consent,
    canRevoke,
    busy,
    onRevoke,
}: {
    consent: Consent;
    canRevoke: boolean;
    busy: boolean;
    onRevoke: () => void;
}) {
    const { purpose, status, revoked_at } = consent;
    return (
        <li className="flex flex-wrap items-center justify-between gap-3 py-3 text-sm">
            <div>
                <p className="font-medium">{consentPurposeLabels[purpose]}</p>
                <p role="status" className="text-foreground-muted">
                    {revoked_at ? `${crm.consentRevoked} · ${formatTimestampBR(revoked_at)}` : crm.consentActive}
                </p>
            </div>
            {canRevoke && status === 'active' && (
                <button
                    type="button"
                    className={crmButton}
                    disabled={busy}
                    onClick={onRevoke}
                    aria-label={`${crm.revoke}: ${consentPurposeLabels[purpose]}`}
                >
                    {crm.revoke}
                </button>
            )}
        </li>
    );
}

export function ConsentList({
    contactId,
    consents,
    canRevoke,
}: {
    contactId: number;
    consents: Consent[];
    canRevoke: boolean;
}) {
    const form = useForm({});
    function revoke(purpose: ConsentPurpose) {
        if (!window.confirm(revokeMessage(purpose))) return;
        form.delete(`/erp/crm/contacts/${contactId}/consents/${purpose}`, { preserveScroll: true });
    }
    return (
        <section className={sectionClass} aria-labelledby="contact-consents">
            <h2 id="contact-consents" className={`mb-2 ${headingClass}`}>
                {crm.consents}
            </h2>
            {consents.length === 0 ? (
                <p className="text-sm text-foreground-muted">{crm.noConsents}</p>
            ) : (
                <ul className="divide-y divide-border">
                    {consents.map((consent) => (
                        <ConsentRow
                            key={consent.purpose}
                            consent={consent}
                            canRevoke={canRevoke}
                            busy={form.processing}
                            onRevoke={() => revoke(consent.purpose)}
                        />
                    ))}
                </ul>
            )}
        </section>
    );
}

type TriageProps = { opportunityId: number; subject: string | null; description: string | null };

export function TriageEditForm({ opportunityId, subject, description }: TriageProps) {
    return (
        <Form
            method="patch"
            action={`/erp/crm/oportunidades/${opportunityId}/triagem`}
            aria-label={supervisionText.editTriage}
            className={`space-y-3 ${sectionClass}`}
            options={{ preserveScroll: true }}
        >
            {({ errors, processing }) => (
                <>
                    <h2 className={headingClass}>{supervisionText.editTriage}</h2>
                    <CrmField id="triage-subject" label={crm.subject} error={errors.subject}>
                        <input
                            id="triage-subject"
                            name="subject"
                            defaultValue={subject ?? ''}
                            maxLength={200}
                            className={crmField}
                        />
                    </CrmField>
                    <CrmField id="triage-description" label={crm.description} error={errors.description}>
                        <textarea
                            id="triage-description"
                            name="description"
                            defaultValue={description ?? ''}
                            maxLength={5000}
                            className={crmField}
                        />
                    </CrmField>
                    <button type="submit" className={crmButton} disabled={processing}>
                        {supervisionText.save}
                    </button>
                </>
            )}
        </Form>
    );
}
