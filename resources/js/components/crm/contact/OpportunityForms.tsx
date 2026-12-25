import { Form } from '@inertiajs/react';
import { useState } from 'react';

import { funnelText as text, practiceAreas, supervisionText as supervision } from '../../../i18n/crm';
import { Pop } from '../../motion';
import { Button, Dialog, FormField, Input, Select } from '../../ui';
import type { AssistantOption, ContactOpportunity, Member } from './opportunities';

const formOptions = { preserveScroll: true, preserveState: true };

type AssistantProps = { opportunity: ContactOpportunity; options: AssistantOption[] };

function AssistantField({ opportunity, options, error, busy }: AssistantProps & { error?: string; busy: boolean }) {
    const saved = String(opportunity.assistant_membership_id ?? '');
    const [chosen, setChosen] = useState(saved);
    return (
        <>
            <FormField
                id={`assistant-${opportunity.id}`}
                label={supervision.assistant}
                error={error}
                className="w-full max-w-64"
            >
                <Select
                    name="assistant_membership_id"
                    value={chosen}
                    placeholder={supervision.noAssistant}
                    options={options.map(({ id, name }) => ({ value: String(id), label: name }))}
                    onChange={(event) => setChosen(event.target.value)}
                />
            </FormField>
            {chosen !== saved && (
                <Pop>
                    <Button type="submit" variant="secondary" loading={busy}>
                        {supervision.save}
                    </Button>
                </Pop>
            )}
        </>
    );
}

/** Who assists on one opportunity. The button appears once another person is chosen. */
export function AssistantForm(props: AssistantProps) {
    const { opportunity } = props;
    return (
        <Form
            method="put"
            action={`/erp/crm/oportunidades/${opportunity.id}/assistente`}
            aria-label={`${supervision.assistant} · ${opportunity.title}`}
            className="flex items-end gap-2"
            errorBag={`assistant-${opportunity.id}`}
            options={formOptions}
            transform={(data) => ({
                assistant_membership_id: data.assistant_membership_id ? Number(data.assistant_membership_id) : null,
            })}
        >
            {({ processing, errors }) => (
                <AssistantField {...props} error={errors.assistant_membership_id} busy={processing} />
            )}
        </Form>
    );
}

/** Who may be chosen. A won or lost opportunity keeps its person, also one who has left, so that one stays on the list. */
function peopleFor(members: Member[], opportunity?: ContactOpportunity) {
    const options = members.map(({ id, name }) => ({ value: String(id), label: name }));
    const { responsible_member_id: stored, responsible_name: name } = opportunity ?? {};
    if (!stored || !name || members.some(({ id }) => id === stored)) return options;
    return [...options, { value: String(stored), label: name }];
}

type FieldsProps = { opportunity?: ContactOpportunity; members: Member[]; errors: Record<string, string> };

function OpportunityFields({ opportunity, members, errors }: FieldsProps) {
    return (
        <div className="space-y-4">
            <FormField label={text.opportunityTitle} hint={text.titleHelp} error={errors.title} required>
                <Input name="title" defaultValue={opportunity?.title} maxLength={80} />
            </FormField>
            <div className="grid gap-4 sm:grid-cols-2">
                <FormField label={text.practiceArea} error={errors.practice_area} required>
                    <Select
                        name="practice_area"
                        defaultValue={opportunity?.practice_area ?? 'outro'}
                        options={Object.entries(practiceAreas).map(([value, label]) => ({ value, label }))}
                    />
                </FormField>
                <FormField label={text.responsible} error={errors.responsible_member_id}>
                    <Select
                        name="responsible_member_id"
                        defaultValue={opportunity?.responsible_member_id ?? ''}
                        placeholder={text.unassigned}
                        options={peopleFor(members, opportunity)}
                    />
                </FormField>
            </div>
        </div>
    );
}

const transform = (data: Record<string, unknown>) => ({
    ...data,
    responsible_member_id: data.responsible_member_id ? Number(data.responsible_member_id) : null,
});

type FormDialogProps = {
    contactId: number;
    members: Member[];
    /** The opportunity to edit, `new` for another one, or nothing: the dialog is closed. */
    editing: ContactOpportunity | 'new' | null;
    onClose: () => void;
    onSaved: () => void;
};

const FORM_ID = 'opportunity-form';

function OpportunityForm({ contactId, members, editing, onSaved, onBusy }: FormDialogProps & { onBusy: Busy }) {
    const opportunity = editing === 'new' || !editing ? undefined : editing;
    return (
        <Form
            id={FORM_ID}
            action={
                opportunity
                    ? `/erp/crm/funil/oportunidades/${opportunity.id}`
                    : `/erp/crm/contacts/${contactId}/opportunities`
            }
            method={opportunity ? 'patch' : 'post'}
            errorBag={opportunity ? `opportunity-${opportunity.id}` : 'opportunity-create'}
            transform={transform}
            options={formOptions}
            onStart={() => onBusy(true)}
            onFinish={() => onBusy(false)}
            onSuccess={onSaved}
        >
            {({ errors }) => <OpportunityFields opportunity={opportunity} members={members} errors={errors} />}
        </Form>
    );
}

type Busy = (busy: boolean) => void;

/** Creates an opportunity or edits one. */
export function OpportunityFormDialog(props: FormDialogProps) {
    const { editing, onClose } = props;
    const [busy, setBusy] = useState(false);
    const title = editing === 'new' ? text.newOpportunity : text.editOpportunity;
    return (
        <Dialog
            open={editing !== null}
            onClose={onClose}
            closeOnBackdrop={false}
            title={title}
            footer={
                <>
                    <Button variant="secondary" onClick={onClose}>
                        {text.cancel}
                    </Button>
                    <Button type="submit" form={FORM_ID} loading={busy}>
                        {editing === 'new' ? text.createOpportunity : text.saveOpportunity}
                    </Button>
                </>
            }
        >
            <OpportunityForm {...props} onBusy={setBusy} />
        </Dialog>
    );
}
