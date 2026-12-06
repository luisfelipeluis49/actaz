import { proposalText } from '../../i18n/proposals';
import { Form, Link } from '@inertiajs/react';
import { useState } from 'react';
import {
    funnelText as text,
    lossReasons,
    opportunityStatuses,
    practiceAreas,
    supervisionText as supervision,
} from '../../i18n/crm';
import OpportunityConflicts from './OpportunityConflicts';
import { CrmField, crmButton, crmField } from './Fields';
import OpportunityChecklists, { type ChecklistTemplateOption, type IntakeChecklist } from './IntakeChecklists';
import { busyProps, usePendingFocus } from './focus';

export interface ContactOpportunity {
    id: number;
    title: string;
    practice_area: keyof typeof practiceAreas;
    responsible_member_id: number | null;
    assistant_membership_id: number | null;
    responsible_name: string | null;
    status: keyof typeof opportunityStatuses;
    loss_reason: keyof typeof lossReasons | null;
    stage_name: string;
}

interface Member {
    id: number;
    name: string;
}

export interface AssistantOption extends Member {
    supervisor_membership_id: number;
}

function AssistantForm({ opportunity, options }: { opportunity: ContactOpportunity; options: AssistantOption[] }) {
    const id = `assistant-${opportunity.id}`;
    return (
        <Form
            method="put"
            action={`/erp/crm/oportunidades/${opportunity.id}/assistente`}
            aria-label={`${supervision.assistant} · ${opportunity.title}`}
            className="flex flex-wrap items-end gap-2"
            errorBag={id}
            options={{ preserveScroll: true }}
            transform={(data) => ({
                assistant_membership_id: data.assistant_membership_id ? Number(data.assistant_membership_id) : null,
            })}
        >
            {({ processing, errors }) => (
                <>
                    <CrmField id={id} label={supervision.assistant} error={errors.assistant_membership_id}>
                        <select
                            key={opportunity.assistant_membership_id ?? 'none'}
                            id={id}
                            name="assistant_membership_id"
                            className={crmField}
                            defaultValue={opportunity.assistant_membership_id ?? ''}
                            aria-invalid={Boolean(errors.assistant_membership_id)}
                            aria-describedby={errors.assistant_membership_id ? `${id}-error` : undefined}
                        >
                            <option value="">{supervision.noAssistant}</option>
                            {options.map(({ id, name }) => (
                                <option key={id} value={id}>
                                    {name}
                                </option>
                            ))}
                        </select>
                    </CrmField>
                    <button type="submit" disabled={processing} className={crmButton}>
                        {supervision.save}
                    </button>
                </>
            )}
        </Form>
    );
}

function OpportunityFields({
    prefix,
    opportunity,
    members,
    errors,
}: {
    prefix: string;
    opportunity?: ContactOpportunity;
    members: Member[];
    errors: Record<string, string>;
}) {
    const invalid = (field: string) => ({
        'aria-invalid': Boolean(errors[field]),
        'aria-describedby': errors[field] ? `${prefix}-${field}-error` : undefined,
    });
    return (
        <>
            <CrmField id={`${prefix}-title`} label={text.opportunityTitle} error={errors.title}>
                <p id={`${prefix}-title-help`} className="text-sm text-slate-700">
                    {text.titleHelp}
                </p>
                <input
                    id={`${prefix}-title`}
                    name="title"
                    className={crmField}
                    defaultValue={opportunity?.title}
                    required
                    maxLength={80}
                    {...invalid('title')}
                    aria-describedby={[`${prefix}-title-help`, errors.title && `${prefix}-title-error`]
                        .filter(Boolean)
                        .join(' ')}
                />
            </CrmField>
            <div className="grid gap-3 sm:grid-cols-2">
                <CrmField id={`${prefix}-practice_area`} label={text.practiceArea} error={errors.practice_area}>
                    <select
                        id={`${prefix}-practice_area`}
                        name="practice_area"
                        className={crmField}
                        defaultValue={opportunity?.practice_area ?? 'outro'}
                        required
                        {...invalid('practice_area')}
                    >
                        {Object.entries(practiceAreas).map(([value, label]) => (
                            <option key={value} value={value}>
                                {label}
                            </option>
                        ))}
                    </select>
                </CrmField>
                <CrmField
                    id={`${prefix}-responsible_member_id`}
                    label={text.responsible}
                    error={errors.responsible_member_id}
                >
                    <select
                        id={`${prefix}-responsible_member_id`}
                        name="responsible_member_id"
                        className={crmField}
                        defaultValue={opportunity?.responsible_member_id ?? ''}
                        {...invalid('responsible_member_id')}
                    >
                        <option value="">{text.unassigned}</option>
                        {members.map(({ id, name }) => (
                            <option key={id} value={id}>
                                {name}
                            </option>
                        ))}
                    </select>
                </CrmField>
            </div>
        </>
    );
}

const transform = (data: Record<string, unknown>) => ({
    ...data,
    responsible_member_id: data.responsible_member_id ? Number(data.responsible_member_id) : null,
});

export default function ContactOpportunities({
    contactId,
    opportunities,
    members,
    canEdit,
    assistantOptions,
    assistantManagerId,
    isAdministrator,
    showProposalLinks,
    canManageConflicts,
    checklists,
    checklistTemplates,
    canManageChecklists,
}: {
    contactId: number;
    opportunities: ContactOpportunity[];
    members: Member[];
    canEdit: boolean;
    assistantOptions: AssistantOption[] | null;
    assistantManagerId: number;
    isAdministrator: boolean;
    showProposalLinks: boolean;
    canManageConflicts: boolean;
    checklists: IntakeChecklist[];
    checklistTemplates: ChecklistTemplateOption[];
    canManageChecklists: boolean;
}) {
    const [editing, setEditing] = useState<number | null>(null);
    const [notice, setNotice] = useState('');
    const focusAfterRender = usePendingFocus();
    const editButton = (id: number) => `opportunity-${id}-edit`;

    return (
        <section
            className="space-y-4 rounded-lg border border-slate-200 bg-white p-5"
            aria-labelledby="contact-opportunities"
        >
            <div className="flex flex-wrap items-baseline justify-between gap-2">
                <h2 id="contact-opportunities" className="font-semibold">
                    {text.opportunities}
                </h2>
                <Link href="/erp/crm/funil" className="text-sm underline underline-offset-2">
                    {text.viewBoard}
                </Link>
            </div>
            {opportunities.length === 0 ? (
                <p className="text-sm text-slate-700">{text.noOpportunities}</p>
            ) : (
                <ul className="divide-y divide-slate-200">
                    {opportunities.map((opportunity) => (
                        <li key={opportunity.id} className="space-y-2 py-3 text-sm [overflow-wrap:anywhere]">
                            <h3 className="font-medium">{opportunity.title}</h3>
                            <dl className="grid gap-x-4 gap-y-1 text-slate-700 sm:grid-cols-2">
                                {[
                                    [text.stage, opportunity.stage_name],
                                    [text.status, opportunityStatuses[opportunity.status]],
                                    [text.practiceArea, practiceAreas[opportunity.practice_area]],
                                    [text.responsible, opportunity.responsible_name ?? text.unassigned],
                                    ...(opportunity.loss_reason
                                        ? [[text.lossReason, lossReasons[opportunity.loss_reason]]]
                                        : []),
                                ].map(([label, value]) => (
                                    <div key={label} className="flex flex-wrap gap-x-1">
                                        <dt className="font-medium text-slate-900">{label}:</dt>
                                        <dd>{value}</dd>
                                    </div>
                                ))}
                            </dl>
                            {assistantOptions &&
                                (isAdministrator || assistantManagerId === opportunity.responsible_member_id) && (
                                    <AssistantForm
                                        opportunity={opportunity}
                                        options={assistantOptions.filter(
                                            (option) =>
                                                option.supervisor_membership_id === opportunity.responsible_member_id,
                                        )}
                                    />
                                )}
                            {canManageConflicts && (
                                <OpportunityConflicts opportunityId={opportunity.id} title={opportunity.title} />
                            )}
                            <OpportunityChecklists
                                opportunityId={opportunity.id}
                                checklists={checklists.filter(
                                    (checklist) => checklist.opportunity_id === opportunity.id,
                                )}
                                templates={checklistTemplates}
                                canManage={canManageChecklists}
                            />
                            {showProposalLinks && (
                                <Link
                                    href={`/erp/crm/oportunidades/${opportunity.id}/propostas`}
                                    className="inline-block underline underline-offset-2"
                                    aria-label={`${proposalText.title} · ${opportunity.title}`}
                                >
                                    {proposalText.title}
                                </Link>
                            )}
                            {canEdit &&
                                (editing === opportunity.id ? (
                                    <Form
                                        action={`/erp/crm/funil/oportunidades/${opportunity.id}`}
                                        method="patch"
                                        transform={transform}
                                        options={{ preserveScroll: true, preserveState: true }}
                                        errorBag={`opportunity-${opportunity.id}`}
                                        className="space-y-3 rounded-lg border border-slate-200 p-3"
                                        aria-label={`${text.editOpportunity} · ${opportunity.title}`}
                                        onSuccess={() => {
                                            setEditing(null);
                                            setNotice(text.saved);
                                            focusAfterRender([editButton(opportunity.id)]);
                                        }}
                                    >
                                        {({ errors, processing }) => (
                                            <>
                                                <OpportunityFields
                                                    prefix={`opportunity-${opportunity.id}`}
                                                    opportunity={opportunity}
                                                    members={members}
                                                    errors={errors}
                                                />
                                                <div className="flex flex-wrap items-center gap-4">
                                                    <button
                                                        type="submit"
                                                        className={crmButton}
                                                        {...busyProps(processing)}
                                                    >
                                                        {text.save}
                                                    </button>
                                                    <button
                                                        type="button"
                                                        className="text-sm underline underline-offset-2"
                                                        onClick={() => {
                                                            setEditing(null);
                                                            focusAfterRender([editButton(opportunity.id)]);
                                                        }}
                                                    >
                                                        {text.cancel}
                                                    </button>
                                                </div>
                                            </>
                                        )}
                                    </Form>
                                ) : (
                                    <button
                                        type="button"
                                        id={editButton(opportunity.id)}
                                        className="py-1 text-sm underline underline-offset-2"
                                        aria-label={`${text.editOpportunity} · ${opportunity.title}`}
                                        onClick={() => {
                                            setNotice('');
                                            setEditing(opportunity.id);
                                            focusAfterRender([`opportunity-${opportunity.id}-title`]);
                                        }}
                                    >
                                        {text.edit}
                                    </button>
                                ))}
                        </li>
                    ))}
                </ul>
            )}
            {canEdit && (
                <Form
                    action={`/erp/crm/contacts/${contactId}/opportunities`}
                    method="post"
                    transform={transform}
                    options={{ preserveScroll: true, preserveState: true }}
                    resetOnSuccess
                    errorBag="opportunity-create"
                    className="space-y-3 border-t border-slate-200 pt-4"
                    aria-labelledby="new-opportunity-heading"
                    onStart={() => setNotice('')}
                    onSuccess={() => setNotice(text.saved)}
                >
                    {({ errors, processing }) => (
                        <>
                            <h3 id="new-opportunity-heading" className="text-sm font-semibold">
                                {text.newOpportunity}
                            </h3>
                            <OpportunityFields prefix="new-opportunity" members={members} errors={errors} />
                            <button type="submit" className={crmButton} {...busyProps(processing)}>
                                {text.newOpportunity}
                            </button>
                        </>
                    )}
                </Form>
            )}
            <p role="status" className="text-sm text-slate-700">
                {notice}
            </p>
        </section>
    );
}
