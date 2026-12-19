import { Head, Link, usePage } from '@inertiajs/react';
import { useEffect } from 'react';
import ContactInteractions, { type InteractionPage } from '../../../components/crm/ContactInteractions';
import ContactMergeDialog from '../../../components/crm/ContactMergeDialog';
import ContactOpportunities, {
    type AssistantOption,
    type ContactOpportunity,
} from '../../../components/crm/ContactOpportunities';
import { ContactPortalAccess, type PortalAccess } from '../../../components/crm/ContactPortalAccess';
import {
    type Consent,
    ConsentList,
    ContactFacts,
    ErasureDialog,
    TriageEditForm,
} from '../../../components/crm/ContactSections';
import ContactFollowUps, { type FollowUp } from '../../../components/crm/FollowUps';
import type { ChecklistTemplateOption, IntakeChecklist } from '../../../components/crm/IntakeChecklists';
import { formatIsoDateBR } from '../../../i18n/cases';
import { crm, retentionText } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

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
    portal_access: PortalAccess;
    can_manage_portal: boolean;
}

// "Concluir e registrar interação" on a follow-up lands here with ?registrar=interacao.
function useInteractionFormFocus(url: string, canLog: boolean) {
    useEffect(() => {
        if (!canLog || new URL(url, window.location.origin).searchParams.get('registrar') !== 'interacao') return;
        const heading = document.getElementById('interaction-form');
        heading?.scrollIntoView({ block: 'start' });
        heading?.focus();
    }, [url, canLog]);
}

function RetentionHeader(props: Props) {
    const { contact, retention_due, can_erase } = props;
    const active = can_erase && !contact.anonymized_at;
    return (
        <>
            {contact.anonymized_at && <p className="text-sm text-foreground">{retentionText.anonymized}</p>}
            {retention_due && (
                <p className="text-sm text-foreground">
                    {retentionText[retention_due.basis]} · {formatIsoDateBR(retention_due.on)}
                </p>
            )}
            {active && (
                <div className="flex flex-wrap gap-2">
                    <ErasureDialog contactId={contact.id} />
                    <ContactMergeDialog contactId={contact.id} />
                </div>
            )}
        </>
    );
}

function OpportunitySection({ props, isAdministrator }: { props: Props; isAdministrator: boolean }) {
    return (
        <ContactOpportunities
            contactId={props.contact.id}
            opportunities={props.opportunities}
            members={props.opportunity_members}
            canEdit={props.can_edit_opportunities}
            assistantOptions={props.assistant_options}
            assistantManagerId={props.assistant_manager_id}
            isAdministrator={isAdministrator}
            showProposalLinks={!props.is_supervised}
            canManageConflicts={props.can_manage_conflicts}
            checklists={props.checklists}
            checklistTemplates={props.checklist_templates}
            canManageChecklists={props.can_revoke}
        />
    );
}

function InteractionSection(props: Props) {
    const { opportunities, assisted_ids, is_supervised } = props;
    return (
        <ContactInteractions
            contactId={props.contact.id}
            opportunities={is_supervised ? opportunities.filter(({ id }) => assisted_ids.includes(id)) : opportunities}
            page={props.interactions}
            canLog={props.can_log_interactions}
            requireOpportunity={is_supervised}
            legalAccess={props.legal_interactions}
        />
    );
}

export default function ContactDetail(props: Props) {
    const { firm, contact, subject, description, assisted_ids } = props;
    const { url, props: page } = usePage<{ auth?: { is_administrator?: boolean } }>();
    useInteractionFormFocus(url, props.can_log_interactions);
    const facts: [string, string | null][] = [
        [crm.email, contact.email],
        [crm.phone, contact.phone],
        [crm.subject, subject],
        [crm.description, description],
    ];

    return (
        <ErpLayout firmName={firm.name} title={contact.name} compact>
            <Head title={contact.name} />
            <Link
                href="/erp/crm/contacts"
                className="ax-focus-ring mb-4 inline-block rounded-sm text-sm text-foreground underline underline-offset-2"
            >
                {crm.back}
            </Link>
            <div className="max-w-3xl space-y-4">
                <RetentionHeader {...props} />
                <ContactFacts rows={facts} />
                <ConsentList contactId={contact.id} consents={props.consents} canRevoke={props.can_revoke} />
                {assisted_ids.length > 0 && !contact.anonymized_at && (
                    <TriageEditForm opportunityId={assisted_ids[0]} subject={subject} description={description} />
                )}
                <OpportunitySection props={props} isAdministrator={Boolean(page.auth?.is_administrator)} />
                <ContactFollowUps followUps={props.follow_ups} />
                <InteractionSection {...props} />
                {props.can_manage_portal && <ContactPortalAccess contact={contact} access={props.portal_access} />}
            </div>
        </ErpLayout>
    );
}
