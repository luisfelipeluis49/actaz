import { type KeyboardEvent, memo, type RefObject, useId, useLayoutEffect, useRef } from 'react';

import { cn } from '../ui/cn';
import { CardBody } from './CardBody';
import { CardRow } from './CardRow';
import { useActions, useAssistantState, useLink } from './context';
import { keepInSight } from './keepInSight';
import { cardKey, isFromList, isUnfolded, type Place } from './places';
import { Alive, Room, useLife } from './rooms';
import { markOf } from './runFacts';
import type { AgentRun } from './types';
import { rowOf } from './useKeptFocus';

/** A card that was just asked for flies in from what was pressed. */
function useArrival(ref: RefObject<HTMLLIElement | null>, row: string) {
    const { flights } = useLink();
    useLayoutEffect(() => {
        if (ref.current) flights.arrive(row, ref.current);
    }, [ref, flights, row]);
}

/** What the person unfolds stays in sight; a card that unfolds by itself moves nothing. */
function useShownWhole(ref: RefObject<HTMLLIElement | null>, room: string, open: boolean) {
    const pressed = useRef(false);
    useLayoutEffect(() => {
        const opening = open && pressed.current;
        pressed.current = false;
        if (!opening) return;
        /* Its room is measured in the commit that follows this one (rooms.tsx). */
        queueMicrotask(() => {
            const inside = document.getElementById(room);
            if (ref.current && inside) keepInSight(ref.current, inside);
        });
    }, [ref, room, open]);
    return pressed;
}

type TaskCardProps = { run: AgentRun; row: string; place: Place };

/**
 * One request, from the plan to the answer (#394). Folded it is two lines; unfolded it opens its own
 * room under them. It is drawn again only when its run changes.
 */
export const TaskCard = memo(function TaskCard({ run, row, place }: TaskCardProps) {
    const ref = useRef<HTMLLIElement>(null);
    const room = useId();
    const life = useLife();
    const { choose } = useActions();
    const open = useAssistantState((state) => isUnfolded(state, run, place));
    useArrival(ref, row);
    const pressed = useShownWhole(ref, room, open);
    const toggle = () => {
        pressed.current = true;
        choose(cardKey(place, run), !open);
    };
    const fold = (event: KeyboardEvent) => {
        if (event.key !== 'Escape' || !open || event.defaultPrevented || isFromList(event.target)) return;
        event.stopPropagation();
        choose(cardKey(place, run), false);
        rowOf(ref.current)?.focus({ preventScroll: true });
    };
    return (
        <li
            ref={ref}
            data-card={run.id}
            data-state={markOf(run)}
            onKeyDown={fold}
            className={cn(
                'list-none rounded-card bg-surface shadow-elev-1',
                place === 'panel' && 'ring-1 ring-border/60',
            )}
        >
            <Alive life={life}>
                <CardRow run={run} open={open} controls={room} onToggle={toggle} />
                {open && (
                    <Room id={room} build>
                        <CardBody run={run} place={place} />
                    </Room>
                )}
            </Alive>
        </li>
    );
});
