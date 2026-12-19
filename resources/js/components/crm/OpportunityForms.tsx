import { Form } from '@inertiajs/react';
import { funnelText as text, practiceAreas, supervisionText as supervision } from '../../i18n/crm';
import { Button } from '../ui';
import type { AssistantOption, ContactOpportunity, Member } from './ContactOpportunities';
import { CrmField, crmButton, crmField } from './Fields';
import { busyProps } from './focus';

type AssistantSelectProps = { id: string; opportunity: ContactOpportunity; options: AssistantOption[]; error?: string };

function AssistantSelect({ id, opportunity, options, error }: AssistantSelectProps) {
    return (
        <CrmField id={id} label={supervision.assistant} error={error}>
            <select
                key={opportunity.assistant_membership_id ?? 'none'}
                id={id}
                name="assistant_membership_id"
                className={crmField}
                defaultValue={opportunity.assistant_membership_id ?? ''}
                aria-invalid={Boolean(error)}
                aria-describedby={error ? `${id}-error` : undefined}
            >
                <option value="">{supervision.noAssistant}</option>
                {options.map(({ id, name }) => (
                    <option key={id} value={id}>
                        {name}
                    </option>
                ))}
            </select>
        </CrmField>
    );
}

/** "Assistente" select for one opportunity. Visible label, error linked (audited in #133). */
export function AssistantForm({
    opportunity,
    options,
}: {
    opportunity: ContactOpportunity;
    options: AssistantOption[];
}) {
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
                    <AssistantSelect
                        id={id}
                        opportunity={opportunity}
                        options={options}
                        error={errors.assistant_membership_id}
                    />
                    <button type="submit" disabled={processing} className={crmButton}>
                        {supervision.save}
                    </button>
                </>
            )}
        </Form>
    );
}

type FieldsProps = {
    prefix: string;
    opportunity?: ContactOpportunity;
    members: Member[];
    errors: Record<string, string>;
};

const invalid = (prefix: string, errors: Record<string, string>, field: string) => ({
    'aria-invalid': Boolean(errors[field]),
    'aria-describedby': errors[field] ? `${prefix}-${field}-error` : undefined,
});

function TitleField({ prefix, opportunity, errors }: Omit<FieldsProps, 'members'>) {
    return (
        <CrmField id={`${prefix}-title`} label={text.opportunityTitle} error={errors.title}>
            <p id={`${prefix}-title-help`} className="text-sm text-foreground-muted">
                {text.titleHelp}
            </p>
            <input
                id={`${prefix}-title`}
                name="title"
                className={crmField}
                defaultValue={opportunity?.title}
                required
                maxLength={80}
                aria-invalid={Boolean(errors.title)}
                aria-describedby={[`${prefix}-title-help`, errors.title && `${prefix}-title-error`]
                    .filter(Boolean)
                    .join(' ')}
            />
        </CrmField>
    );
}

function PracticeAreaSelect({ prefix, opportunity, errors }: Omit<FieldsProps, 'members'>) {
    return (
        <CrmField id={`${prefix}-practice_area`} label={text.practiceArea} error={errors.practice_area}>
            <select
                id={`${prefix}-practice_area`}
                name="practice_area"
                className={crmField}
                defaultValue={opportunity?.practice_area ?? 'outro'}
                required
                {...invalid(prefix, errors, 'practice_area')}
            >
                {Object.entries(practiceAreas).map(([value, label]) => (
                    <option key={value} value={value}>
                        {label}
                    </option>
                ))}
            </select>
        </CrmField>
    );
}

function OpportunityFields({ prefix, opportunity, members, errors }: FieldsProps) {
    return (
        <>
            <TitleField prefix={prefix} opportunity={opportunity} errors={errors} />
            <div className="grid gap-3 sm:grid-cols-2">
                <PracticeAreaSelect prefix={prefix} opportunity={opportunity} errors={errors} />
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
                        {...invalid(prefix, errors, 'responsible_member_id')}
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

type EditProps = { opportunity: ContactOpportunity; members: Member[]; onSaved: () => void; onCancel: () => void };

export function EditOpportunityForm({ opportunity, members, onSaved, onCancel }: EditProps) {
    return (
        <Form
            action={`/erp/crm/funil/oportunidades/${opportunity.id}`}
            method="patch"
            transform={transform}
            options={{ preserveScroll: true, preserveState: true }}
            errorBag={`opportunity-${opportunity.id}`}
            className="space-y-3 rounded-card border border-border bg-surface-subtle p-3"
            aria-label={`${text.editOpportunity} · ${opportunity.title}`}
            onSuccess={onSaved}
        >
            {({ errors, processing }) => (
                <>
                    <OpportunityFields
                        prefix={`opportunity-${opportunity.id}`}
                        opportunity={opportunity}
                        members={members}
                        errors={errors}
                    />
                    <div className="flex flex-wrap items-center gap-2">
                        <button type="submit" className={crmButton} {...busyProps(processing)}>
                            {text.save}
                        </button>
                        <Button variant="ghost" onClick={onCancel}>
                            {text.cancel}
                        </Button>
                    </div>
                </>
            )}
        </Form>
    );
}

type NewProps = { contactId: number; members: Member[]; onNotice: (notice: string) => void };

export function NewOpportunityForm({ contactId, members, onNotice }: NewProps) {
    return (
        <Form
            action={`/erp/crm/contacts/${contactId}/opportunities`}
            method="post"
            transform={transform}
            options={{ preserveScroll: true, preserveState: true }}
            resetOnSuccess
            errorBag="opportunity-create"
            className="space-y-3 border-t border-border pt-4"
            aria-labelledby="new-opportunity-heading"
            onStart={() => onNotice('')}
            onSuccess={() => onNotice(text.saved)}
        >
            {({ errors, processing }) => (
                <>
                    <h3 id="new-opportunity-heading" className="text-sm font-semibold text-foreground">
                        {text.newOpportunity}
                    </h3>
                    <OpportunityFields prefix="new-opportunity" members={members} errors={errors} />
                    <button type="submit" className={crmButton} {...busyProps(processing)}>
                        {text.newOpportunity}
                    </button>
                </>
            )}
        </Form>
    );
}
