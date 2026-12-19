import { type DragEvent, useState } from 'react';
import { funnelText as text } from '../../i18n/crm';
import { cn } from '../ui';
import { type CardDrag, FunnelCardItem } from './FunnelCard';
import type { Stage } from './FunnelStages';
import type { FunnelCard, FunnelMove } from './useFunnelMove';

type BoardProps = {
    stages: Stage[];
    byStage: Map<number, FunnelCard[]>;
    olderByStage: Map<number, number>;
    recentOutcomeDays: number;
    move: FunnelMove;
    canManageConflicts: boolean;
};

type DragState = {
    dragged: FunnelCard | null;
    dropTarget: number | null;
    setDragged: (card: FunnelCard | null) => void;
    setDropTarget: (id: number | null) => void;
};

type ColumnProps = Omit<BoardProps, 'byStage' | 'olderByStage'> & {
    stage: Stage;
    cards: FunnelCard[];
    older: number;
    dnd: DragState;
};

function dropHandlers({ stage, stages, move, dnd }: ColumnProps) {
    const { dragged, setDragged, setDropTarget } = dnd;
    const from = dragged && stages.find((entry) => entry.id === dragged.stage_id);
    const acceptsDrop = Boolean(dragged && from && move.canMove(dragged, from, stage));
    return {
        onDragOver: (event: DragEvent<HTMLElement>) => {
            if (!acceptsDrop) return;
            event.preventDefault();
            event.dataTransfer.dropEffect = 'move';
            setDropTarget(stage.id);
        },
        onDragLeave: (event: DragEvent<HTMLElement>) => {
            if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDropTarget(null);
        },
        onDrop: (event: DragEvent<HTMLElement>) => {
            event.preventDefault();
            if (acceptsDrop && dragged) move.requestMove(dragged, stage);
            setDragged(null);
            setDropTarget(null);
        },
    };
}

function ColumnHeading({ stage, count }: { stage: Stage; count: number }) {
    return (
        <h2
            id={`funnel-stage-${stage.id}`}
            tabIndex={-1}
            className="flex items-start justify-between gap-2 text-sm font-semibold text-foreground"
        >
            <span className="[overflow-wrap:anywhere]">{stage.name}</span>
            <span className="rounded-pill border border-border bg-surface px-2 text-foreground-muted tabular-nums">
                {count}
            </span>
        </h2>
    );
}

function cardDrag(dnd: DragState): CardDrag {
    return {
        start: (card) => dnd.setDragged(card),
        end: () => {
            dnd.setDragged(null);
            dnd.setDropTarget(null);
        },
    };
}

function StageColumn(props: ColumnProps) {
    const { stage, stages, cards, older, move, dnd } = props;
    const drag = cardDrag(dnd);
    return (
        <section
            aria-labelledby={`funnel-stage-${stage.id}`}
            className={cn(
                'w-60 space-y-3 rounded-card border p-3',
                dnd.dropTarget === stage.id ? 'border-info bg-info-subtle' : 'border-border bg-surface-subtle',
            )}
            {...dropHandlers(props)}
        >
            <ColumnHeading stage={stage} count={cards.length} />
            {stage.kind !== 'open' && (
                <p className="text-xs text-foreground-muted">
                    {text.recentOutcomes(props.recentOutcomeDays)}
                    {older > 0 && ` ${text.olderOutcomes(older)}`}
                </p>
            )}
            {cards.length === 0 && <p className="text-sm text-foreground-muted">{text.noCards}</p>}
            <ul className="space-y-3">
                {cards.map((card) => (
                    <FunnelCardItem
                        key={card.id}
                        card={card}
                        targets={stages.filter((to) => move.canMove(card, stage, to))}
                        move={move}
                        drag={drag}
                        canManageConflicts={props.canManageConflicts}
                    />
                ))}
            </ul>
        </section>
    );
}

/** Kanban board: one solid column per stage, drag-and-drop plus a keyboard "move to" form per card. */
export function FunnelBoard({ byStage, olderByStage, ...props }: BoardProps) {
    const [dragged, setDragged] = useState<FunnelCard | null>(null);
    const [dropTarget, setDropTarget] = useState<number | null>(null);
    const dnd = { dragged, setDragged, dropTarget, setDropTarget };
    return (
        <section aria-label={text.board} className="relative overflow-x-auto px-1 pb-4">
            <div className="flex min-w-max items-start gap-3">
                {props.stages.map((stage) => (
                    <StageColumn
                        key={stage.id}
                        {...props}
                        stage={stage}
                        cards={byStage.get(stage.id) ?? []}
                        older={olderByStage.get(stage.id) ?? 0}
                        dnd={dnd}
                    />
                ))}
            </div>
        </section>
    );
}
