import { Head, Link, useForm, usePage } from '@inertiajs/react';
import { useEffect } from 'react';
import ContactInteractions, { type InteractionPage } from '../../../components/crm/ContactInteractions';
import ContactOpportunities, { type ContactOpportunity } from '../../../components/crm/ContactOpportunities';
import { crmButton } from '../../../components/crm/Fields';
import ContactFollowUps, { type FollowUp } from '../../../components/crm/FollowUps';
import type { ChecklistTemplateOption, IntakeChecklist } from '../../../components/crm/IntakeChecklists';
import { formatTimestampBR } from '../../../i18n/cases';
import { consentPurposeLabels, crm, type ConsentPurpose } from '../../../i18n/crm';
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
    };
    subject: string | null;
    description: string | null;
    consents: Consent[];
    can_revoke: boolean;
    interactions: InteractionPage;
    can_log_interactions: boolean;
    legal_interactions: boolean;
    opportunities: ContactOpportunity[];
    opportunity_members: { id: number; name: string }[];
    can_edit_opportunities: boolean;
    follow_ups: FollowUp[];
    can_manage_conflicts: boolean;
    checklists: IntakeChecklist[];
    checklist_templates: ChecklistTemplateOption[];
}

export default function ContactDetail({
    firm,
    contact,
    subject,
    description,
    consents,
    can_revoke,
    interactions,
    can_log_interactions,
    legal_interactions,
    opportunities,
    opportunity_members,
    can_edit_opportunities,
    follow_ups,
    can_manage_conflicts,
    checklists,
    checklist_templates,
}: Props) {
    const form = useForm({});
    const { url } = usePage();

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
        <ErpLayout firmName={firm.name} title={contact.name}>
            <Head title={contact.name} />
            <Link href="/erp/crm/contacts" className="mb-4 inline-block text-sm underline underline-offset-2">
                {crm.back}
            </Link>
            <div className="max-w-3xl space-y-4">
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
                <ContactOpportunities
                    contactId={contact.id}
                    opportunities={opportunities}
                    members={opportunity_members}
                    canEdit={can_edit_opportunities}
                    canManageConflicts={can_manage_conflicts}
                    checklists={checklists}
                    checklistTemplates={checklist_templates}
                    canManageChecklists={can_revoke}
                />
                <ContactFollowUps followUps={follow_ups} />
                <ContactInteractions
                    contactId={contact.id}
                    opportunities={opportunities}
                    page={interactions}
                    canLog={can_log_interactions}
                    legalAccess={legal_interactions}
                />
            </div>
        </ErpLayout>
    );
}
