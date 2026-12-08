import { Form, Head, Link, useForm, usePage } from '@inertiajs/react';
import { type FormEvent, useEffect, useId, useRef } from 'react';
import ContactInteractions, { type InteractionPage } from '../../../components/crm/ContactInteractions';
import ContactMergeDialog from '../../../components/crm/ContactMergeDialog';
import ContactOpportunities, {
    type AssistantOption,
    type ContactOpportunity,
} from '../../../components/crm/ContactOpportunities';
import { CrmField, crmButton, crmField } from '../../../components/crm/Fields';
import ContactFollowUps, { type FollowUp } from '../../../components/crm/FollowUps';
import type { ChecklistTemplateOption, IntakeChecklist } from '../../../components/crm/IntakeChecklists';
import { formatIsoDateBR, formatTimestampBR } from '../../../i18n/cases';
import { consentPurposeLabels, crm, retentionText, supervisionText, type ConsentPurpose } from '../../../i18n/crm';
import { portalStrings } from '../../../i18n/portal';
import ErpLayout from '../../../layouts/ErpLayout';

interface Consent {
    purpose: ConsentPurpose;
    status: 'active' | 'revoked';
    revoked_at: string | null;
}

interface Props {
    firm: { name: string };
    contact: {
        id: number;
        name: string;
        email: string | null;
        phone: string | null;
        anonymized_at: string | null;
    };
    subject: string | null;
    description: string | null;
    consents: Consent[];
    can_revoke: boolean;
    can_erase: boolean;
    retention_due: { basis: 'lost_lead' | 'no_reply' | 'client_closed'; on: string } | null;
    interactions: InteractionPage;
    can_log_interactions: boolean;
    legal_interactions: boolean;
    opportunities: ContactOpportunity[];
    is_supervised: boolean;
    assisted_ids: number[];
    assistant_options: AssistantOption[] | null;
    assistant_manager_id: number;
    opportunity_members: { id: number; name: string }[];
    can_edit_opportunities: boolean;
    follow_ups: FollowUp[];
    can_manage_conflicts: boolean;
    checklists: IntakeChecklist[];
    checklist_templates: ChecklistTemplateOption[];
    portal_access: {
        status: string;
        invited_at: string | null;
        last_login_at: string | null;
    } | null;
    can_manage_portal: boolean;
}

export default function ContactDetail({
    firm,
    contact,
    subject,
    description,
    consents,
    can_revoke,
    can_erase,
    retention_due,
    interactions,
    can_log_interactions,
    legal_interactions,
    opportunities,
    is_supervised,
    assisted_ids,
    assistant_options,
    assistant_manager_id,
    opportunity_members,
    can_edit_opportunities,
    follow_ups,
    can_manage_conflicts,
    checklists,
    checklist_templates,
    portal_access,
    can_manage_portal,
}: Props) {
    const form = useForm({});
    const { url, props } = usePage<{ auth?: { is_administrator?: boolean } }>();

    // "Concluir e registrar interação" on a follow-up lands here with ?registrar=interacao.
    useEffect(() => {
        if (
            !can_log_interactions ||
            new URL(url, window.location.origin).searchParams.get('registrar') !== 'interacao'
        ) {
            return;
        }
        const heading = document.getElementById('interaction-form');
        heading?.scrollIntoView({ block: 'start' });
        heading?.focus();
    }, [url, can_log_interactions]);

    function revoke(purpose: ConsentPurpose) {
        const message =
            purpose === 'service_sensitive_data'
                ? `${crm.revokeConfirm}\n\n${crm.revokeSensitiveConfirm}`
                : crm.revokeConfirm;
        if (window.confirm(message)) {
            form.delete(`/erp/crm/contacts/${contact.id}/consents/${purpose}`, {
                preserveScroll: true,
            });
        }
    }

    return (
        <ErpLayout firmName={firm.name} title={contact.name} compact>
            <Head title={contact.name} />
            <Link href="/erp/crm/contacts" className="mb-4 inline-block text-sm underline underline-offset-2">
                {crm.back}
            </Link>
            <div className="max-w-3xl space-y-4">
                {contact.anonymized_at && <p className="text-sm">{retentionText.anonymized}</p>}
                {retention_due && (
                    <p className="text-sm">
                        {retentionText[retention_due.basis]} · {formatIsoDateBR(retention_due.on)}
                    </p>
                )}
                {can_erase && !contact.anonymized_at && <ErasureDialog contactId={contact.id} />}
                {can_erase && !contact.anonymized_at && <ContactMergeDialog contactId={contact.id} />}
                <dl className="space-y-3 rounded-lg border border-slate-200 bg-white p-5 text-sm">
                    {[
                        [crm.email, contact.email],
                        [crm.phone, contact.phone],
                        [crm.subject, subject],
                        [crm.description, description],
                    ].map(
                        ([label, value]) =>
                            value && (
                                <div key={label}>
                                    <dt className="font-medium">{label}</dt>
                                    <dd className="whitespace-pre-wrap [overflow-wrap:anywhere]">{value}</dd>
                                </div>
                            ),
                    )}
                </dl>
                <section className="rounded-lg border border-slate-200 bg-white p-5" aria-labelledby="contact-consents">
                    <h2 id="contact-consents" className="mb-2 font-semibold">
                        {crm.consents}
                    </h2>
                    {consents.length === 0 ? (
                        <p className="text-sm text-slate-700">{crm.noConsents}</p>
                    ) : (
                        <ul className="divide-y divide-slate-200">
                            {consents.map(({ purpose, status, revoked_at }) => (
                                <li
                                    key={purpose}
                                    className="flex flex-wrap items-center justify-between gap-3 py-3 text-sm"
                                >
                                    <div>
                                        <p className="font-medium">{consentPurposeLabels[purpose]}</p>
                                        <p role="status" className="text-slate-700">
                                            {revoked_at
                                                ? `${crm.consentRevoked} · ${formatTimestampBR(revoked_at)}`
                                                : crm.consentActive}
                                        </p>
                                    </div>
                                    {can_revoke && status === 'active' && (
                                        <button
                                            type="button"
                                            className={crmButton}
                                            disabled={form.processing}
                                            onClick={() => revoke(purpose)}
                                            aria-label={`${crm.revoke}: ${consentPurposeLabels[purpose]}`}
                                        >
                                            {crm.revoke}
                                        </button>
                                    )}
                                </li>
                            ))}
                        </ul>
                    )}
                </section>
                {assisted_ids.length > 0 && !contact.anonymized_at && (
                    <Form
                        method="patch"
                        action={`/erp/crm/oportunidades/${assisted_ids[0]}/triagem`}
                        aria-label={supervisionText.editTriage}
                        className="space-y-3 rounded-lg border border-slate-200 bg-white p-5"
                        options={{ preserveScroll: true }}
                    >
                        {({ errors, processing }) => (
                            <>
                                <h2 className="font-semibold">{supervisionText.editTriage}</h2>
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
                )}
                <ContactOpportunities
                    contactId={contact.id}
                    opportunities={opportunities}
                    members={opportunity_members}
                    canEdit={can_edit_opportunities}
                    assistantOptions={assistant_options}
                    assistantManagerId={assistant_manager_id}
                    isAdministrator={Boolean(props.auth?.is_administrator)}
                    showProposalLinks={!is_supervised}
                    canManageConflicts={can_manage_conflicts}
                    checklists={checklists}
                    checklistTemplates={checklist_templates}
                    canManageChecklists={can_revoke}
                />
                <ContactFollowUps followUps={follow_ups} />
                <ContactInteractions
                    contactId={contact.id}
                    opportunities={
                        is_supervised ? opportunities.filter(({ id }) => assisted_ids.includes(id)) : opportunities
                    }
                    page={interactions}
                    canLog={can_log_interactions}
                    requireOpportunity={is_supervised}
                    legalAccess={legal_interactions}
                />
                {can_manage_portal && (
                    <section
                        aria-labelledby="contact-portal-heading"
                        className="rounded-lg border border-slate-200 bg-white p-5 space-y-3"
                    >
                        <h2 id="contact-portal-heading" className="font-semibold">
                            {portalStrings.erp.contactTitle}
                        </h2>
                        {contact.anonymized_at ? (
                            <p className="text-sm text-slate-600">{portalStrings.erp.contactAnonymized}</p>
                        ) : !contact.email ? (
                            <p className="text-sm text-slate-600">{portalStrings.erp.contactNoEmail}</p>
                        ) : (
                            <>
                                {portal_access && (
                                    <div className="text-sm text-slate-700 space-y-1">
                                        <p>
                                            Situação:{' '}
                                            <strong>
                                                {portalStrings.erp.statusLabels[portal_access.status] ??
                                                    portal_access.status}
                                            </strong>
                                        </p>
                                        <p className="text-xs text-slate-500">
                                            {portalStrings.erp.lastLogin}:{' '}
                                            {portal_access.last_login_at
                                                ? formatTimestampBR(portal_access.last_login_at)
                                                : portalStrings.erp.neverLoggedIn}
                                        </p>
                                    </div>
                                )}
                                <div className="flex flex-wrap gap-2">
                                    <Form
                                        method="post"
                                        action={`/erp/crm/contacts/${contact.id}/portal/convite`}
                                        options={{ preserveScroll: true }}
                                    >
                                        <button type="submit" className={crmButton}>
                                            {portalStrings.erp.inviteButton}
                                        </button>
                                    </Form>
                                    {portal_access &&
                                        (portal_access.status === 'convidado' || portal_access.status === 'ativo') && (
                                            <Form
                                                method="post"
                                                action={`/erp/crm/contacts/${contact.id}/portal/suspender`}
                                                options={{ preserveScroll: true }}
                                            >
                                                <button type="submit" className={crmButton}>
                                                    {portalStrings.erp.suspendButton}
                                                </button>
                                            </Form>
                                        )}
                                    {portal_access && portal_access.status !== 'revogado' && (
                                        <Form
                                            method="post"
                                            action={`/erp/crm/contacts/${contact.id}/portal/revogar`}
                                            options={{ preserveScroll: true }}
                                        >
                                            <button type="submit" className={crmButton}>
                                                {portalStrings.erp.revokeButton}
                                            </button>
                                        </Form>
                                    )}
                                </div>
                            </>
                        )}
                    </section>
                )}
            </div>
        </ErpLayout>
    );
}

function ErasureDialog({ contactId }: { contactId: number }) {
    const dialog = useRef<HTMLDialogElement>(null);
    const titleId = useId();
    const form = useForm<{ erasure?: string }>({});

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        form.post(`/erp/crm/contatos/${contactId}/eliminacao`, { preserveScroll: true });
    }

    return (
        <>
            <button type="button" className={dangerButton} onClick={() => dialog.current?.showModal()}>
                {retentionText.erase}
            </button>
            <dialog
                ref={dialog}
                aria-labelledby={titleId}
                className="m-auto w-[calc(100%-2rem)] max-w-lg overscroll-contain rounded-xl bg-white p-5 text-slate-900 shadow-xl backdrop:bg-slate-950/60"
            >
                <h2 id={titleId} className="text-lg font-semibold">
                    {retentionText.erase}
                </h2>
                <p className="mt-3 text-sm">{retentionText.deleted}</p>
                <p className="mt-2 text-sm">{retentionText.retained}</p>
                <form onSubmit={submit} className="mt-5 space-y-3">
                    {form.errors.erasure && (
                        <p role="alert" className="text-sm text-red-800">
                            {form.errors.erasure}
                        </p>
                    )}
                    <div className="flex flex-wrap justify-end gap-2">
                        <button
                            type="button"
                            autoFocus
                            className="rounded-md border border-slate-400 px-3 py-2 text-sm"
                            onClick={() => dialog.current?.close()}
                        >
                            {retentionText.cancel}
                        </button>
                        <button type="submit" className={dangerButton} disabled={form.processing}>
                            {retentionText.confirm}
                        </button>
                    </div>
                </form>
            </dialog>
        </>
    );
}

const dangerButton =
    'rounded-md bg-red-800 px-3 py-2 text-sm font-semibold text-white hover:bg-red-900 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-red-800 disabled:opacity-60';
