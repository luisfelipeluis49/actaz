import type { PointerEvent } from 'react';

import { checklistText, followUpText, funnelText as text, practiceAreas } from '../../../i18n/crm';
import { proposalText } from '../../../i18n/proposals';
import { Avatar, Badge, cn, Menu } from '../../ui';
import type { FunnelCard, Stage } from './types';

type CardProps = {
    card: FunnelCard;
    /** The lanes this person may move it to. */
    targets: Stage[];
    /** Its dialog is open: the card has become the dialog. */
    isOpen: boolean;
    onOpen: (id: number) => void;
    onMove: (card: FunnelCard, to: Stage) => void;
    onPress: (event: PointerEvent<HTMLElement>, card: FunnelCard) => void;
};

/** What asks for attention on this opportunity; nothing when nothing does. */
function Flags({ card }: { card: FunnelCard }) {
    const pending = card.required_checklist_pending_count;
    if (!card.follow_up_due && pending === 0) return null;
    return (
        <span className="mt-2 flex flex-wrap gap-1">
            {card.follow_up_due && (
                <Badge tone="warning" className="px-2">
                    {followUpText.dueBadge}
                </Badge>
            )}
            {pending > 0 && (
                <Badge tone="warning" className="px-2" title={checklistText.requiredPending(pending)}>
                    {checklistText.pendingBadge(pending)}
                </Badge>
            )}
        </span>
    );
}

/** Initials of who answers for it, or an empty seat. */
function Responsible({ name }: { name: string | null }) {
    if (name) return <Avatar name={name} named />;
    return (
        <span
            role="img"
            aria-label={text.unassigned}
            title={text.unassigned}
            className="size-[1.625rem] shrink-0 rounded-full border border-dashed border-border-strong/70"
        />
    );
}

function Face({ card }: { card: FunnelCard }) {
    return (
        <>
            <span className="block text-sm leading-snug font-medium text-foreground">
                {/* Only the first line makes room for the menu. */}
                <span aria-hidden="true" className="float-right h-5 w-6" />
                {card.title}
            </span>
            <span className="mt-0.5 block truncate text-xs text-foreground-muted">{card.contact_name}</span>
            <Flags card={card} />
            <span className="mt-2.5 flex items-center justify-between gap-2">
                <Badge className="min-w-0 px-2 font-medium">
                    <span className="truncate">{practiceAreas[card.practice_area]}</span>
                </Badge>
                <Responsible name={card.responsible_name} />
            </span>
        </>
    );
}

function CardMenu({ card, targets, onMove }: Pick<CardProps, 'card' | 'targets' | 'onMove'>) {
    const moves = targets.map((to) => ({
        label: text.moveToStage(to.name, to.kind === 'lost'),
        onSelect: () => onMove(card, to),
    }));
    const links = [
        { label: text.openContact, href: `/erp/crm/contacts/${card.contact_id}`, separated: moves.length > 0 },
        { label: proposalText.title, href: `/erp/crm/oportunidades/${card.id}/propostas` },
    ];
    return <Menu label={text.cardActions(card.title)} items={[...moves, ...links]} />;
}

/**
 * One opportunity on the board. The card itself is the button, so what it opens grows out of the
 * whole card; the menu sits over it, beside the button and not inside it.
 */
export function FunnelCardItem({ card, targets, isOpen, onOpen, onMove, onPress }: CardProps) {
    return (
        <li data-card={card.id} className="relative rounded-control">
            <button
                type="button"
                id={`opportunity-${card.id}`}
                aria-haspopup="dialog"
                onClick={() => onOpen(card.id)}
                onPointerDown={(event) => onPress(event, card)}
                className="ax-focus-ring block w-full cursor-pointer rounded-control border border-border bg-surface p-3 text-left shadow-elev-1 transition-[background-color,border-color,box-shadow] duration-150 select-none [overflow-wrap:anywhere] hover:border-border-strong/60 hover:shadow-elev-2"
            >
                <Face card={card} />
            </button>
            <span className={cn('absolute top-1.5 right-1.5 transition-opacity', isOpen && 'opacity-0')}>
                <CardMenu card={card} targets={targets} onMove={onMove} />
            </span>
        </li>
    );
}

/** The room a dragged card would take: the others slide apart to open it. */
export function CardGap({ height }: { height: number }) {
    return (
        <li
            inert
            aria-hidden="true"
            data-gap
            style={{ height }}
            className="shrink-0 rounded-control border border-dashed border-accent/60 bg-surface/50"
        />
    );
}
