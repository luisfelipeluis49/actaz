import { Link } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { formatIsoDateBR } from '../../i18n/cases';
import { checklistText, followUpText, funnelText as text, practiceAreas } from '../../i18n/crm';
import { proposalText } from '../../i18n/proposals';
import { crmButton, crmField } from './Fields';
import { busyProps } from './focus';
import type { Stage } from './FunnelStages';
import OpportunityConflicts, { ConflictResults } from './OpportunityConflicts';
import type { FunnelCard, FunnelMove } from './useFunnelMove';

export type CardDrag = { start: (card: FunnelCard) => void; end: () => void };

type CardProps = {
    card: FunnelCard;
    targets: Stage[];
    move: FunnelMove;
    drag: CardDrag;
    canManageConflicts: boolean;
};

function DragHandle({ card, drag }: { card: FunnelCard; drag: CardDrag }) {
    return (
        <span
            aria-hidden="true"
            title={text.drag}
            className="cursor-grab px-1 text-foreground-muted select-none active:cursor-grabbing"
            draggable
            onDragStart={(event) => {
                event.dataTransfer.effectAllowed = 'move';
                event.dataTransfer.setData('text/plain', String(card.id));
                drag.start(card);
            }}
            onDragEnd={drag.end}
        >
            ⠿
        </span>
    );
}

function FollowUpDetail({ card }: { card: FunnelCard }) {
    if (!card.next_follow_up_on) return null;
    return (
        <div>
            <dt className="sr-only">{followUpText.section}</dt>
            <dd className={card.follow_up_due ? 'font-medium text-warning-emphasis' : undefined}>
                {card.follow_up_due
                    ? followUpText.dueBadge
                    : followUpText.next(formatIsoDateBR(card.next_follow_up_on))}
            </dd>
        </div>
    );
}

// Badge colors, but wrapping: the card is ~190px wide and the pt-BR labels can be longer.
const wrappingTag = 'inline-block rounded-control px-2 text-xs font-medium';

function CardDetails({ card }: { card: FunnelCard }) {
    return (
        <dl className="space-y-1 text-foreground-muted">
            <div className="flex flex-wrap items-baseline gap-x-1">
                <dt className="sr-only">{text.practiceArea}</dt>
                <dd className={`${wrappingTag} bg-neutral-subtle text-neutral-emphasis`}>
                    {practiceAreas[card.practice_area]}
                </dd>
            </div>
            <div>
                <dt className="sr-only">{text.responsible}</dt>
                <dd>{card.responsible_name ?? text.unassigned}</dd>
            </div>
            <FollowUpDetail card={card} />
            {card.required_checklist_pending_count > 0 && (
                <div>
                    <dt className="sr-only">{checklistText.checklists}</dt>
                    <dd className={`${wrappingTag} bg-warning-subtle text-warning-emphasis`}>
                        {checklistText.requiredPending(card.required_checklist_pending_count)}
                    </dd>
                </div>
            )}
        </dl>
    );
}

function DestinationSelect({ card, targets }: { card: FunnelCard; targets: Stage[] }) {
    return (
        <div className="space-y-1">
            <label htmlFor={`move-${card.id}`} className="block text-xs font-medium text-foreground">
                {text.moveTo}
                <span className="sr-only">
                    {' '}
                    {card.title} · {card.contact_name}
                </span>
            </label>
            <select id={`move-${card.id}`} name="destination" className={`${crmField} px-2`} defaultValue="" required>
                <option value="" disabled>
                    {text.moveTo}
                </option>
                {targets.map((to) => (
                    <option key={to.id} value={to.id}>
                        {to.name}
                    </option>
                ))}
            </select>
        </div>
    );
}

function MoveForm({ card, targets, move }: Pick<CardProps, 'card' | 'targets' | 'move'>) {
    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        const id = new FormData(event.currentTarget).get('destination');
        const to = targets.find((target) => String(target.id) === id);
        if (to) move.requestMove(card, to);
    }
    return (
        <form className="space-y-2" onSubmit={submit}>
            <DestinationSelect card={card} targets={targets} />
            <button
                type="submit"
                id={`move-${card.id}-submit`}
                className={`${crmButton} px-2`}
                {...busyProps(move.processing)}
            >
                {text.move}
            </button>
        </form>
    );
}

function CardLinks({ card }: { card: FunnelCard }) {
    return (
        <div className="flex flex-col items-start gap-1">
            <Link
                href={`/erp/crm/contacts/${card.contact_id}`}
                className="ax-focus-ring inline-flex min-h-6 items-center rounded-sm text-foreground underline underline-offset-2"
            >
                {card.contact_name}
            </Link>
            <Link
                href={`/erp/crm/oportunidades/${card.id}/propostas`}
                aria-label={`${proposalText.title} · ${card.title} · ${card.contact_name}`}
                className="ax-focus-ring inline-flex min-h-6 items-center rounded-sm font-medium text-foreground underline underline-offset-2"
            >
                {proposalText.title}
            </Link>
        </div>
    );
}

function CardConflicts({ card, move, canManageConflicts }: Omit<CardProps, 'targets' | 'drag'>) {
    const { conflict, setConflict } = move;
    return (
        <>
            {conflict?.cardId === card.id && (
                <div id={`conflict-${card.id}`} tabIndex={-1}>
                    <ConflictResults report={conflict.report} message={conflict.report.message} />
                </div>
            )}
            {canManageConflicts && (
                <OpportunityConflicts
                    opportunityId={card.id}
                    title={`${card.title} · ${card.contact_name}`}
                    onChecked={() => setConflict((current) => (current?.cardId === card.id ? null : current))}
                />
            )}
        </>
    );
}

/** One opportunity on the funnel board. Always a solid card (it lives in a scrolling column). */
export function FunnelCardItem(props: CardProps) {
    const { card, targets, move, drag } = props;
    return (
        <li className="space-y-3 rounded-card border border-border bg-surface p-3 text-sm text-foreground shadow-elev-1 [overflow-wrap:anywhere]">
            <div className="flex items-start justify-between gap-2">
                <h3 tabIndex={-1} id={`opportunity-${card.id}`} className="font-semibold text-foreground">
                    {card.title}
                </h3>
                {targets.length > 0 && !move.processing && <DragHandle card={card} drag={drag} />}
            </div>
            <CardLinks card={card} />
            <CardDetails card={card} />
            <p className="text-xs text-foreground-muted">{text.age(Math.max(0, card.age_days))}</p>
            <CardConflicts card={card} move={move} canManageConflicts={props.canManageConflicts} />
            {targets.length > 0 && <MoveForm card={card} targets={targets} move={move} />}
        </li>
    );
}
