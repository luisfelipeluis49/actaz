import { Link } from '@inertiajs/react';
import { useState } from 'react';
import { funnelText as text, lossReasons, opportunityStatuses, practiceAreas } from '../../i18n/crm';
import { proposalText } from '../../i18n/proposals';
import { usePendingFocus } from './focus';
import OpportunityChecklists, { type ChecklistTemplateOption, type IntakeChecklist } from './IntakeChecklists';
import OpportunityConflicts from './OpportunityConflicts';
import { AssistantForm, EditOpportunityForm, NewOpportunityForm } from './OpportunityForms';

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

export interface Member {
    id: number;
    name: string;
}

export interface AssistantOption extends Member {
    supervisor_membership_id: number;
}

interface Props {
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
}

const editButton = (id: number) => `opportunity-${id}-edit`;
const linkClass = 'ax-focus-ring rounded-sm text-foreground underline underline-offset-2';

function Summary({ opportunity }: { opportunity: ContactOpportunity }) {
    const rows = [
        [text.stage, opportunity.stage_name],
        [text.status, opportunityStatuses[opportunity.status]],
        [text.practiceArea, practiceAreas[opportunity.practice_area]],
        [text.responsible, opportunity.responsible_name ?? text.unassigned],
        ...(opportunity.loss_reason ? [[text.lossReason, lossReasons[opportunity.loss_reason]]] : []),
    ];
    return (
        <dl className="grid gap-x-4 gap-y-1 text-foreground-muted sm:grid-cols-2">
            {rows.map(([label, value]) => (
                <div key={label} className="flex flex-wrap gap-x-1">
                    <dt className="font-medium text-foreground">{label}:</dt>
                    <dd>{value}</dd>
                </div>
            ))}
        </dl>
    );
}

type Editing = {
    editing: number | null;
    setEditing: (id: number | null) => void;
    setNotice: (notice: string) => void;
    focusAfterRender: (ids: string[]) => void;
};

function EditToggle({
    opportunity,
    members,
    edit,
}: {
    opportunity: ContactOpportunity;
    members: Member[];
    edit: Editing;
}) {
    const close = (notice?: string) => {
        edit.setEditing(null);
        if (notice) edit.setNotice(notice);
        edit.focusAfterRender([editButton(opportunity.id)]);
    };
    if (edit.editing === opportunity.id) {
        return (
            <EditOpportunityForm
                opportunity={opportunity}
                members={members}
                onSaved={() => close(text.saved)}
                onCancel={() => close()}
            />
        );
    }
    return (
        <button
            type="button"
            id={editButton(opportunity.id)}
            className={`${linkClass} py-1 text-sm`}
            aria-label={`${text.editOpportunity} · ${opportunity.title}`}
            onClick={() => {
                edit.setNotice('');
                edit.setEditing(opportunity.id);
                edit.focusAfterRender([`opportunity-${opportunity.id}-title`]);
            }}
        >
            {text.edit}
        </button>
    );
}

function ProposalLink({ opportunity }: { opportunity: ContactOpportunity }) {
    return (
        <Link
            href={`/erp/crm/oportunidades/${opportunity.id}/propostas`}
            className={`${linkClass} inline-block`}
            aria-label={`${proposalText.title} · ${opportunity.title}`}
        >
            {proposalText.title}
        </Link>
    );
}

function canAssign(props: Props, opportunity: ContactOpportunity) {
    return props.isAdministrator || props.assistantManagerId === opportunity.responsible_member_id;
}

function OpportunityItem({
    opportunity,
    props,
    edit,
}: {
    opportunity: ContactOpportunity;
    props: Props;
    edit: Editing;
}) {
    const { assistantOptions } = props;
    return (
        <li className="space-y-2 py-3 text-sm [overflow-wrap:anywhere]">
            <h3 className="font-medium text-foreground">{opportunity.title}</h3>
            <Summary opportunity={opportunity} />
            {assistantOptions && canAssign(props, opportunity) && (
                <AssistantForm
                    opportunity={opportunity}
                    options={assistantOptions.filter(
                        (option) => option.supervisor_membership_id === opportunity.responsible_member_id,
                    )}
                />
            )}
            {props.canManageConflicts && (
                <OpportunityConflicts opportunityId={opportunity.id} title={opportunity.title} />
            )}
            <OpportunityChecklists
                opportunityId={opportunity.id}
                checklists={props.checklists.filter((checklist) => checklist.opportunity_id === opportunity.id)}
                templates={props.checklistTemplates}
                canManage={props.canManageChecklists}
            />
            {props.showProposalLinks && <ProposalLink opportunity={opportunity} />}
            {props.canEdit && <EditToggle opportunity={opportunity} members={props.members} edit={edit} />}
        </li>
    );
}

export default function ContactOpportunities(props: Props) {
    const [editing, setEditing] = useState<number | null>(null);
    const [notice, setNotice] = useState('');
    const focusAfterRender = usePendingFocus();
    const edit = { editing, setEditing, setNotice, focusAfterRender };

    return (
        <section
            className="space-y-4 rounded-card border border-border bg-surface p-5 text-foreground shadow-elev-1"
            aria-labelledby="contact-opportunities"
        >
            <div className="flex flex-wrap items-baseline justify-between gap-2">
                <h2 id="contact-opportunities" className="font-serif text-xl leading-tight text-foreground">
                    {text.opportunities}
                </h2>
                <Link href="/erp/crm/funil" className={`${linkClass} text-sm`}>
                    {text.viewBoard}
                </Link>
            </div>
            {props.opportunities.length === 0 ? (
                <p className="text-sm text-foreground-muted">{text.noOpportunities}</p>
            ) : (
                <ul className="divide-y divide-border">
                    {props.opportunities.map((opportunity) => (
                        <OpportunityItem key={opportunity.id} opportunity={opportunity} props={props} edit={edit} />
                    ))}
                </ul>
            )}
            {props.canEdit && (
                <NewOpportunityForm contactId={props.contactId} members={props.members} onNotice={setNotice} />
            )}
            <p role="status" className="text-sm text-foreground-muted">
                {notice}
            </p>
        </section>
    );
}
