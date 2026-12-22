import { type CSSProperties, type RefObject, useRef, useState } from 'react';

import { funnelText as text } from '../../../i18n/crm';
import { cn } from '../../ui';
import { FILL_HEIGHT, useFillHeight } from '../useFillHeight';
import { CardGap, FunnelCardItem } from './FunnelCard';
import { type LaneState, OpenLane, OutcomeLane } from './FunnelLane';
import type { FunnelCard, Stage } from './types';
import { type CardDrag, useCardDrag } from './useCardDrag';
import type { FunnelMove } from './useFunnelMove';

/** In rem: a folded lane, the space between two lanes and the least a card can be read in. */
const SPINE = 3.25;
const GAP = 0.625;
const NARROWEST = 9;

type BoardProps = {
    stages: Stage[];
    /** The cards the filters let through, in the server's order. */
    cards: FunnelCard[];
    /** Per outcome lane, what is too old to be on the board. */
    older: Map<number, number>;
    recentOutcomeDays: number;
    move: FunnelMove;
    /** The opportunity whose dialog is open. */
    openedCard: number | null;
    onOpen: (id: number) => void;
};

function stateOf(stage: Stage, drag: CardDrag | null): LaneState {
    if (!drag || stage.id === drag.card.stage_id) return 'rest';
    if (stage.id === drag.over) return 'under';
    return drag.targets.includes(stage.id) ? 'rest' : 'closed';
}

/** The dragged card counts, and leaves its gap, where it would land. */
function withDrag(cards: FunnelCard[], drag: CardDrag | null): FunnelCard[] {
    if (!drag) return cards;
    return cards.map((card) => (card.id === drag.card.id ? { ...card, stage_id: drag.over } : card));
}

function useDrag(board: RefObject<HTMLElement | null>, stages: Stage[], move: FunnelMove) {
    const { drag, press, endDrag } = useCardDrag({
        board,
        busy: move.processing,
        targetsOf: (card) => move.targetsOf(card).map((stage) => stage.id),
        onDrop: (card, id, flight) => {
            const to = stages.find((stage) => stage.id === id);
            endDrag();
            if (to) move.requestMove(card, to, { flight });
        },
    });
    return { drag, press };
}

type LaneProps = Omit<BoardProps, 'stages'> & {
    stage: Stage;
    drag: CardDrag | null;
    press: ReturnType<typeof useDrag>['press'];
    folded: boolean;
    onToggle: () => void;
};

function Lane({ stage, cards, drag, press, move, folded, onToggle, ...board }: LaneProps) {
    const own = cards.filter((card) => card.stage_id === stage.id);
    const items = own.map((card) =>
        card.id === drag?.card.id ? (
            <CardGap key="gap" height={drag.height} />
        ) : (
            <FunnelCardItem
                key={card.id}
                card={card}
                targets={move.targetsOf(card)}
                isOpen={card.id === board.openedCard}
                onOpen={board.onOpen}
                onMove={move.requestMove}
                onPress={press}
            />
        ),
    );
    const lane = { stage, count: own.length, state: stateOf(stage, drag), children: items };
    if (stage.kind === 'open') return <OpenLane {...lane} />;
    const note = text.recentOutcomes(board.recentOutcomeDays, board.older.get(stage.id) ?? 0);
    return <OutcomeLane {...lane} note={note} folded={folded} onToggle={onToggle} />;
}

/**
 * Lanes share what the folded ones leave. An outcome that opens has its content at that width from the
 * start, so nothing wraps anew while the lane widens.
 */
function lanesOf(stages: Stage[], opened: number | null): CSSProperties {
    const wide = stages.filter((stage) => stage.kind === 'open' || stage.id === opened).length;
    const folded = stages.length - wide;
    const taken = folded * SPINE + (stages.length - 1) * GAP;
    return {
        minWidth: `${wide * NARROWEST + taken}rem`,
        '--lane': `max(${NARROWEST}rem, calc((100cqi - ${taken}rem) / ${wide}))`,
    } as CSSProperties;
}

/**
 * One lane per stage, side by side over what is left of the window. A card moves by dragging or by its
 * menu, and always lands where the server will list it: newest first.
 */
export function FunnelBoard({ stages, ...props }: BoardProps) {
    const board = useRef<HTMLElement>(null);
    const [opened, setOpened] = useState<number | null>(null);
    useFillHeight(board);
    const { drag, press } = useDrag(board, stages, props.move);
    const cards = withDrag(props.cards, drag);
    return (
        <section
            ref={board}
            aria-label={text.board}
            className={cn(
                '@container overflow-x-auto overflow-y-hidden',
                FILL_HEIGHT,
                drag && '[&_*]:!cursor-grabbing',
            )}
        >
            <div className="flex h-full gap-2.5" style={lanesOf(stages, opened)}>
                {stages.map((stage) => (
                    <Lane
                        key={stage.id}
                        {...props}
                        {...{ stage, cards, drag, press }}
                        folded={stage.id !== opened}
                        onToggle={() => setOpened((last) => (last === stage.id ? null : stage.id))}
                    />
                ))}
            </div>
        </section>
    );
}
