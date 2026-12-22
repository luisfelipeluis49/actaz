import { Link } from '@inertiajs/react';

import { formatIsoDateBR } from '../../../i18n/cases';
import { checklistText, followUpText, funnelText as text, practiceAreas } from '../../../i18n/crm';
import { Avatar, Badge, buttonClasses, Dialog, Facts, Notice } from '../../ui';
import { ConflictEditor } from '../ConflictEditor';
import { ConflictResults } from '../ConflictResults';
import type { CardConflict, FunnelCard, Stage } from './types';

function Responsible({ name }: { name: string }) {
    return (
        <span className="flex items-center gap-2">
            <Avatar name={name} />
            {name}
        </span>
    );
}

function NextFollowUp({ card }: { card: FunnelCard }) {
    return (
        <span className="flex flex-wrap items-center gap-2 tabular-nums">
            {formatIsoDateBR(card.next_follow_up_on ?? '')}
            {card.follow_up_due && <Badge tone="warning">{followUpText.dueBadge}</Badge>}
        </span>
    );
}

function CardFacts({ card, stage }: { card: FunnelCard; stage?: Stage }) {
    return (
        <Facts
            columns={3}
            missing={false}
            items={[
                { label: text.stage, value: stage?.name },
                { label: text.practiceArea, value: practiceAreas[card.practice_area] },
                {
                    label: text.responsible,
                    value: card.responsible_name ? <Responsible name={card.responsible_name} /> : text.unassigned,
                },
                { label: text.created, value: text.age(Math.max(0, card.age_days)) },
                card.next_follow_up_on !== null && {
                    label: followUpText.nextLabel,
                    value: <NextFollowUp card={card} />,
                },
            ]}
        />
    );
}

function PendingChecklist({ card }: { card: FunnelCard }) {
    const pending = card.required_checklist_pending_count;
    if (pending === 0) return null;
    return (
        <Notice
            tone="warning"
            title={checklistText.requiredPending(pending)}
            action={
                <Link
                    href={`/erp/crm/contacts/${card.contact_id}#opportunity-${card.id}`}
                    className={buttonClasses('secondary', 'sm')}
                >
                    {checklistText.open}
                </Link>
            }
        />
    );
}

type DialogProps = {
    /** The opportunity on screen; without one the dialog is closed. */
    card: FunnelCard | null;
    stage?: Stage;
    /** Why the server refused to win it, until the conflicts are checked again. */
    conflict: CardConflict;
    canManageConflicts: boolean;
    onChecked: (id: number) => void;
    onClose: () => void;
};

function Conflicts({ card, conflict, canManageConflicts, onChecked }: Omit<DialogProps, 'stage'>) {
    if (!card) return null;
    const refused = conflict?.cardId === card.id ? conflict.report : null;
    if (canManageConflicts) {
        return <ConflictEditor opportunityId={card.id} refused={refused} onChecked={() => onChecked(card.id)} />;
    }
    return refused && <ConflictResults report={refused} message={refused.message} />;
}

function Links({ card }: { card: FunnelCard }) {
    return (
        <>
            <Link href={`/erp/crm/contacts/${card.contact_id}`} className={buttonClasses('secondary')}>
                {text.openContact}
            </Link>
            <Link href={`/erp/crm/oportunidades/${card.id}/propostas`} className={buttonClasses('primary')}>
                {text.openProposals}
            </Link>
        </>
    );
}

/** Everything about one opportunity without leaving the board. It grows out of the card. */
export function OpportunityDialog({ card, stage, ...conflicts }: DialogProps) {
    return (
        <Dialog
            open={card !== null}
            onClose={conflicts.onClose}
            title={card?.title}
            description={card?.contact_name}
            size="lg"
            footer={card && <Links card={card} />}
        >
            {card && (
                <div className="space-y-6">
                    <CardFacts card={card} stage={stage} />
                    <PendingChecklist card={card} />
                    <Conflicts card={card} {...conflicts} />
                </div>
            )}
        </Dialog>
    );
}
