import { usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import { checklistText, funnelText as text, lossReasons, practiceAreas } from '../../../i18n/crm';
import { proposalText } from '../../../i18n/proposals';
import { Lively, Reveal } from '../../motion';
import { Badge, type BadgeTone, Button, cn, Menu, Section } from '../../ui';
import { ConflictEditor } from '../ConflictEditor';
import { CrmIcon } from '../icons';
import { type ChecklistTemplateOption, type IntakeChecklist, IntakeChecklists, pendingIn } from './IntakeChecklists';
import type { AssistantOption, ContactOpportunity, Member } from './opportunities';
import { AssistantForm, OpportunityFormDialog } from './OpportunityForms';

type OpportunitiesProps = {
    contactId: number;
    opportunities: ContactOpportunity[];
    members: Member[];
    canEdit: boolean;
    assistantOptions: AssistantOption[] | null;
    /** The viewer's membership: a responsible lawyer chooses the assistant of their own opportunities. */
    assistantManagerId: number;
    isAdministrator: boolean;
    showProposalLinks: boolean;
    canCreateCases: boolean;
    canManageConflicts: boolean;
    checklists: IntakeChecklist[];
    checklistTemplates: ChecklistTemplateOption[];
    canManageChecklists: boolean;
};

type ItemProps = {
    opportunity: ContactOpportunity;
    props: OpportunitiesProps;
    open: boolean;
    onToggle: () => void;
    onEdit: () => void;
};

const STAGE_TONES: Record<ContactOpportunity['status'], BadgeTone> = { open: 'gold', won: 'success', lost: 'neutral' };

function assistantsOf(props: OpportunitiesProps, opportunity: ContactOpportunity): AssistantOption[] | null {
    const allowed = props.isAdministrator || props.assistantManagerId === opportunity.responsible_member_id;
    if (!allowed || !props.assistantOptions) return null;
    return props.assistantOptions.filter(
        (option) => option.supervisor_membership_id === opportunity.responsible_member_id,
    );
}

const checklistsOf = (props: OpportunitiesProps, { id }: ContactOpportunity) =>
    props.checklists.filter((checklist) => checklist.opportunity_id === id);

/** Everything about one opportunity that is not on its line. */
function Details({ opportunity, props }: Pick<ItemProps, 'opportunity' | 'props'>) {
    const assistants = assistantsOf(props, opportunity);
    return (
        <div className="space-y-6 px-3 pt-4 pb-2">
            {assistants && (
                <AssistantForm
                    key={opportunity.assistant_membership_id ?? 'none'}
                    opportunity={opportunity}
                    options={assistants}
                />
            )}
            {props.canManageConflicts && <ConflictEditor opportunityId={opportunity.id} />}
            <IntakeChecklists
                opportunityId={opportunity.id}
                checklists={checklistsOf(props, opportunity)}
                templates={props.checklistTemplates}
                canManage={props.canManageChecklists}
            />
        </div>
    );
}

function Line({ opportunity, props, open, onToggle }: Omit<ItemProps, 'onEdit'>) {
    const pending = pendingIn(checklistsOf(props, opportunity));
    const { loss_reason } = opportunity;
    const facts = [
        practiceAreas[opportunity.practice_area],
        opportunity.responsible_name ?? text.unassigned,
        loss_reason && text.lossReasonShown(lossReasons[loss_reason]),
    ];
    return (
        <button
            type="button"
            aria-expanded={open}
            onClick={onToggle}
            className="ax-focus-ring flex min-w-0 flex-1 cursor-pointer items-center gap-3 rounded-control px-3 py-2 text-left transition-colors hover:bg-foreground/4"
        >
            <span className="min-w-0 flex-1">
                <span className="block text-sm font-medium [overflow-wrap:anywhere] text-foreground">
                    {opportunity.title}
                </span>
                <span className="mt-0.5 block text-xs text-foreground-muted">{facts.filter(Boolean).join(' · ')}</span>
            </span>
            {pending > 0 && <Badge tone="warning">{checklistText.pendingBadge(pending)}</Badge>}
            <Badge tone={STAGE_TONES[opportunity.status]}>{opportunity.stage_name}</Badge>
            <CrmIcon
                name="chevron"
                className={cn('size-4 shrink-0 text-foreground-muted transition-transform', open && 'rotate-180')}
            />
        </button>
    );
}

function OpportunityItem(item: ItemProps) {
    const { opportunity, props, open, onEdit } = item;
    return (
        <li id={`opportunity-${opportunity.id}`} className="scroll-mt-20 py-2 first:pt-0 last:pb-0">
            <div className="flex items-center gap-1">
                <Line {...item} />
                <Menu
                    label={text.cardActions(opportunity.title)}
                    items={[
                        props.showProposalLinks && {
                            label: proposalText.title,
                            href: `/erp/crm/oportunidades/${opportunity.id}/propostas`,
                        },
                        props.canCreateCases &&
                            opportunity.status === 'won' && {
                                label: text.createCase,
                                href: `/erp/juridico/processos/novo?oportunidade=${opportunity.id}`,
                            },
                        props.canEdit && { label: text.editOpportunity, onSelect: onEdit },
                    ]}
                />
            </div>
            {open && (
                <Reveal>
                    <Details opportunity={opportunity} props={props} />
                </Reveal>
            )}
        </li>
    );
}

/** The funnel links to one opportunity of a contact by its address. */
function useAskedOpportunity(): number | null {
    const { url } = usePage();
    const [asked] = useState(() => /#opportunity-(\d+)/.exec(`${url}${window.location.hash}`));
    return asked && Number(asked[1]);
}

function useOpportunityEditor() {
    const [editing, setEditing] = useState<ContactOpportunity | 'new' | null>(null);
    const [notice, setNotice] = useState('');
    const start = (opportunity: ContactOpportunity | 'new') => {
        setNotice('');
        setEditing(opportunity);
    };
    const saved = () => {
        setEditing(null);
        setNotice(text.saved);
    };
    return { editing, notice, start, saved, close: () => setEditing(null) };
}

function Empty({ children }: { children: ReactNode }) {
    return <p className="text-sm text-foreground-muted">{children}</p>;
}

/** What the contact may hire the firm for. Each line opens into its assistant, conflicts and checklists. */
export function ContactOpportunities(props: OpportunitiesProps) {
    const [opened, setOpened] = useState(useAskedOpportunity());
    const editor = useOpportunityEditor();
    const create = (
        <Button size="sm" variant="secondary" onClick={() => editor.start('new')}>
            {text.newOpportunity}
        </Button>
    );
    return (
        <Section title={text.opportunities} actions={props.canEdit && create}>
            {props.opportunities.length === 0 ? (
                <Empty>{text.noOpportunities}</Empty>
            ) : (
                <Lively className="-mx-3 divide-y divide-border">
                    {props.opportunities.map((opportunity) => (
                        <OpportunityItem
                            key={opportunity.id}
                            opportunity={opportunity}
                            props={props}
                            open={opportunity.id === opened}
                            onToggle={() => setOpened((last) => (last === opportunity.id ? null : opportunity.id))}
                            onEdit={() => editor.start(opportunity)}
                        />
                    ))}
                </Lively>
            )}
            <OpportunityFormDialog
                contactId={props.contactId}
                members={props.members}
                editing={editor.editing}
                onClose={editor.close}
                onSaved={editor.saved}
            />
            <p role="status" className="sr-only">
                {editor.notice}
            </p>
        </Section>
    );
}
