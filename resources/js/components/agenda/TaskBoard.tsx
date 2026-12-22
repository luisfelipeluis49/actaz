import type { CSSProperties } from 'react';

import { Lively, SmoothHeight, Swap } from '../motion';
import { cn } from '../ui';
import { LANES, TaskCard } from './board/TaskCard';
import { useCardDrag } from './board/useCardDrag';
import { useMoves } from './board/useMoves';
import { agendaStrings as t } from './strings';
import type { TaskCard as Task, TaskStatus } from './types';

type Lane = { status: TaskStatus; column: number; tasks: Task[] };

/** Where something stands on the board. One column on a narrow window, so the place applies from `lg` up. */
const at = (column: number, row: number) => ({ '--column': column, '--row': row }) as CSSProperties;
const PLACED = 'lg:col-start-(--column) lg:row-start-(--row)';
/** Titles in the first row, then rows as tall as the tallest card, so the columns stay even. */
const GRID = 'relative grid gap-x-10 gap-y-2.5 p-3 lg:auto-rows-fr lg:grid-cols-3 lg:grid-rows-[auto]';

/** The columns themselves, behind the cards: the one that would take the card warms up. */
function Lanes({ over }: { over: TaskStatus | null }) {
    return (
        <div aria-hidden="true" className="absolute inset-0 hidden grid-cols-3 gap-4 lg:grid">
            {LANES.map((status) => (
                <div
                    key={status}
                    data-lane={status}
                    className={cn(
                        'rounded-card border transition-colors duration-300',
                        over === status ? 'border-success/40 bg-success-subtle/60' : 'border-border bg-surface-subtle',
                    )}
                />
            ))}
        </div>
    );
}

function LaneTitle({ lane: { status, column, tasks } }: { lane: Lane }) {
    return (
        <h2
            data-lane={status}
            style={at(column, 1)}
            className={cn('flex items-baseline justify-between px-1 pt-1 text-sm font-semibold', PLACED)}
        >
            {t.statuses[status]}{' '}
            <Swap value={tasks.length} className="font-normal text-foreground-muted tabular-nums">
                {tasks.length}
            </Swap>
        </h2>
    );
}

function EmptyLane({ lane: { status, column } }: { lane: Lane }) {
    return (
        <p
            data-lane={status}
            style={at(column, 2)}
            className={cn(
                'grid min-h-24 place-items-center rounded-card border border-dashed border-border-strong px-4 text-center text-[0.8125rem] text-foreground-muted',
                PLACED,
            )}
        >
            {t.board.empty[status]}
        </p>
    );
}

type Props = {
    tasks: Task[];
    today: string;
    showArea: boolean;
    canManage: boolean;
    onOpen: (task: Task) => void;
};

/**
 * Tasks in three columns. All cards are children of one list, so a card that changes column is the same
 * card on its way there. It moves by drag and drop or from its menu.
 */
export default function TaskBoard({ tasks, ...card }: Props) {
    const { shown, move, last, news } = useMoves(tasks);
    const { drag, cardProps, boardProps } = useCardDrag(move);
    const statusOf = (task: Task) => (drag?.over && drag.task.id === task.id ? drag.over : task.status);

    const laneOf = (status: TaskStatus, i: number) => {
        const lane = { status, column: i + 1, tasks: shown.filter((task) => statusOf(task) === status) };
        const cards = lane.tasks.map((task, row) => {
            const held = drag?.task.id === task.id;
            return (
                <TaskCard
                    key={task.id}
                    data-lane={status}
                    style={at(lane.column, row + 2)}
                    className={cn('relative', PLACED, (held || last === task.id) && 'z-10')}
                    task={{ ...task, status }}
                    held={held}
                    onMove={move}
                    {...card}
                    {...(card.canManage && cardProps(task))}
                />
            );
        });
        const empty = cards.length === 0 && <EmptyLane key={`empty-${status}`} lane={lane} />;
        return [<LaneTitle key={status} lane={lane} />, empty, ...cards];
    };

    return (
        <SmoothHeight {...boardProps} className="relative lg:min-h-[calc(100dvh-20rem)]">
            <Lanes over={drag?.over ?? null} />
            <Lively as="div" className={GRID}>
                {LANES.flatMap(laneOf)}
            </Lively>
            <p role="status" className="sr-only">
                {news}
            </p>
        </SmoothHeight>
    );
}
