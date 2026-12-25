import { Head, Link, router, usePage } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import { type ClientCase, ClientCases } from '../../../components/crm/contact/ClientCases';
import {
    type Consent,
    type Contact,
    ContactData,
    ContactPortal,
    ContactPrivacy,
    type Identity,
    type InvitationMail,
    type PortalAccess,
    type RetentionDue,
} from '../../../components/crm/contact/ContactAside';
import { type ContactTask, ErasureDialog, TriageDialog } from '../../../components/crm/contact/ContactDialogs';
import { ContactOpportunities } from '../../../components/crm/contact/ContactOpportunities';
import type { ChecklistTemplateOption, IntakeChecklist } from '../../../components/crm/contact/IntakeChecklists';
import { InteractionDialog } from '../../../components/crm/contact/InteractionForm';
import type { InteractionPage } from '../../../components/crm/contact/interactions';
import { InteractionTimeline } from '../../../components/crm/contact/InteractionTimeline';
import { MergeDialog } from '../../../components/crm/contact/MergeDialog';
import type { AssistantOption, ContactOpportunity, Member } from '../../../components/crm/contact/opportunities';
import { type InteractionLog, useInteractionLog } from '../../../components/crm/contact/useInteractionLog';
import { useTimeline } from '../../../components/crm/contact/useTimeline';
import { monthOf } from '../../../components/crm/dates';
import { ContactFollowUps } from '../../../components/crm/followups/ContactFollowUps';
import type { FollowUp } from '../../../components/crm/followups/types';
import FlashStatus from '../../../components/law/cases/FlashStatus';
import { Button, buttonClasses, Menu, Notice } from '../../../components/ui';
import { contactSources, contactTypes, retentionText } from '../../../i18n/crm';
import { clientCasesText, contactMergeText, contactText as text, interactionText } from '../../../i18n/crm-contact';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props extends Identity {
    firm: { name: string };
    can_edit: boolean;
    contact: Contact;
    subject: string | null;
    description: string | null;
    unreadable_texts: string[];
    consents: Consent[];
    can_view_cases?: boolean;
    client_cases?: ClientCase[];
    can_generate_documents?: boolean;
    can_revoke: boolean;
    can_erase: boolean;
    retention_due: RetentionDue;
    interactions: InteractionPage;
    can_log_interactions: boolean;
    legal_interactions: boolean;
    opportunities: ContactOpportunity[];
    is_supervised: boolean;
    assisted_ids: number[];
    assistant_options: AssistantOption[] | null;
    assistant_manager_id: number;
    opportunity_members: Member[];
    can_edit_opportunities: boolean;
    can_create_cases: boolean;
    follow_ups: FollowUp[];
    can_manage_conflicts: boolean;
    checklists: IntakeChecklist[];
    checklist_templates: ChecklistTemplateOption[];
    portal_access: PortalAccess;
    portal_invitation_mail?: InvitationMail;
    can_manage_portal: boolean;
}

/** "Concluir e registrar interação" on a follow-up lands here with ?registrar=interacao. */
function useAskedInteraction(canLog: boolean, open: InteractionLog['open']) {
    const { url } = usePage();
    const latest = useRef(open);
    useEffect(() => {
        latest.current = open;
    });
    useEffect(() => {
        const asked = new URL(url, window.location.origin).searchParams.get('registrar') === 'interacao';
        if (asked && canLog) latest.current('dialog');
    }, [url, canLog]);
}

function Actions({ props, log, onTask }: { props: Props; log: InteractionLog; onTask: (task: ContactTask) => void }) {
    const active = !props.contact.anonymized_at;
    const erasable = props.can_erase && active;
    return (
        <>
            <Menu
                label={text.moreLabel}
                trigger={<Button variant="secondary">{text.more}</Button>}
                items={[
                    props.can_generate_documents && {
                        label: clientCasesText.generate,
                        onSelect: () => router.visit(`/erp/juridico/modelos?contact_id=${props.contact.id}`),
                    },
                    props.assisted_ids.length > 0 &&
                        active && { label: text.editTriage, onSelect: () => onTask('triage') },
                    erasable && { label: contactMergeText.open, onSelect: () => onTask('merge') },
                    erasable && {
                        label: retentionText.erase,
                        tone: 'danger',
                        separated: true,
                        onSelect: () => onTask('erase'),
                    },
                ]}
            />
            {props.can_edit && (
                <Link href={`/erp/crm/contacts/${props.contact.id}/editar`} className={buttonClasses('secondary')}>
                    {text.edit}
                </Link>
            )}
            {props.can_log_interactions && <Button onClick={() => log.open('dialog')}>{interactionText.add}</Button>}
        </>
    );
}

function TaskDialogs({ props, task, onClose }: { props: Props; task: ContactTask | null; onClose: () => void }) {
    const { id } = props.contact;
    return (
        <>
            <TriageDialog
                open={task === 'triage'}
                onClose={onClose}
                opportunityId={props.assisted_ids[0]}
                subject={props.subject}
                description={props.description}
                unreadable={props.unreadable_texts}
            />
            <MergeDialog open={task === 'merge'} onClose={onClose} contactId={id} />
            <ErasureDialog open={task === 'erase'} onClose={onClose} contactId={id} />
        </>
    );
}

function Opportunities({ props }: { props: Props }) {
    const { auth } = usePage<{ auth?: { is_administrator?: boolean } }>().props;
    return (
        <ContactOpportunities
            contactId={props.contact.id}
            opportunities={props.opportunities}
            members={props.opportunity_members}
            canEdit={props.can_edit_opportunities}
            assistantOptions={props.assistant_options}
            assistantManagerId={props.assistant_manager_id}
            isAdministrator={Boolean(auth?.is_administrator)}
            showProposalLinks={!props.is_supervised}
            canCreateCases={props.can_create_cases}
            canManageConflicts={props.can_manage_conflicts}
            checklists={props.checklists}
            checklistTemplates={props.checklist_templates}
            canManageChecklists={props.can_revoke}
        />
    );
}

function Aside({ props, log }: { props: Props; log: InteractionLog }) {
    const { contact } = props;
    return (
        <div className="min-w-0 space-y-6">
            <ContactData
                contact={contact}
                identity={props}
                subject={props.subject}
                description={props.description}
                unreadable={props.unreadable_texts}
            />
            {props.follow_ups.length > 0 && (
                <ContactFollowUps followUps={props.follow_ups} onInteraction={() => log.open('dialog')} />
            )}
            <ContactPrivacy
                contactId={contact.id}
                consents={props.consents}
                canRevoke={props.can_revoke}
                retentionDue={props.retention_due}
            />
            {props.can_manage_portal && (
                <ContactPortal contact={contact} access={props.portal_access} mail={props.portal_invitation_mail} />
            )}
        </div>
    );
}

/** The history as read so far and the one form that adds to it. */
function useInteractions(props: Props) {
    const { opportunities, assisted_ids, is_supervised } = props;
    const timeline = useTimeline(props.interactions);
    const own = is_supervised ? opportunities.filter(({ id }) => assisted_ids.includes(id)) : opportunities;
    const log = useInteractionLog({
        contactId: props.contact.id,
        opportunities: own,
        requireOpportunity: is_supervised,
        onSaved: timeline.refreshOlder,
    });
    useAskedInteraction(props.can_log_interactions, log.open);
    const form = { log, opportunities: own, legalAccess: props.legal_interactions, requireOpportunity: is_supervised };
    return { timeline, log, form };
}

/** "Cliente desde 03/2024 · Formulário do site". */
function summaryOf({ contact_type, created_at, source }: Contact): string {
    const since = text.since(contactTypes[contact_type] ?? contact_type, monthOf(created_at));
    return [since, contactSources[source]].filter(Boolean).join(' · ');
}

export default function ContactDetail(props: Props) {
    const { firm, contact } = props;
    const [task, setTask] = useState<ContactTask | null>(null);
    const { timeline, log, form } = useInteractions(props);

    return (
        <ErpLayout
            firmName={firm.name}
            title={contact.name}
            description={<p>{summaryOf(contact)}</p>}
            actions={<Actions props={props} log={log} onTask={setTask} />}
        >
            <Head title={contact.name} />
            <FlashStatus className="mb-6" />
            {contact.anonymized_at && <Notice className="mb-6">{retentionText.anonymized}</Notice>}
            <div className="grid items-start gap-6 xl:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
                <div className="min-w-0 space-y-6">
                    <InteractionTimeline
                        {...form}
                        timeline={timeline}
                        canLog={props.can_log_interactions}
                        linked={props.opportunities}
                    />
                    {props.can_view_cases && (
                        <ClientCases
                            contact={contact}
                            cases={props.client_cases ?? []}
                            canCreate={props.can_create_cases}
                        />
                    )}
                    <Opportunities props={props} />
                </div>
                <Aside props={props} log={log} />
            </div>
            <InteractionDialog {...form} />
            <TaskDialogs props={props} task={task} onClose={() => setTask(null)} />
        </ErpLayout>
    );
}
