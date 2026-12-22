import { type ReactNode, useLayoutEffect, useRef } from 'react';

import { funnelText as text } from '../../../i18n/crm';
import { arrive, Lively, Swap } from '../../motion';
import { land, lift } from '../../motion/surface';
import { cn } from '../../ui';
import { CrmIcon } from '../icons';
import type { Stage } from './types';

/** How a lane looks while a card is in the air. */
export type LaneState = 'rest' | 'under' | 'closed';

const LANE =
    'flex min-h-0 min-w-0 flex-col overflow-hidden rounded-card transition-[flex-grow,flex-basis,background-color,opacity] duration-(--ax-duration-move) ease-(--ax-ease-move)';
const STATES: Record<LaneState, string> = {
    rest: 'bg-surface-subtle',
    under: 'bg-gold-subtle',
    closed: 'bg-surface-subtle opacity-50',
};

type LaneProps = { stage: Stage; count: number; state: LaneState; children: ReactNode };

function Count({ value }: { value: number }) {
    return (
        <span
            data-count
            data-morph-origin
            className="shrink-0 rounded-pill bg-foreground/7 px-2 py-0.5 text-xs font-medium text-foreground-muted tabular-nums"
        >
            <Swap value={value}>{value}</Swap>
        </span>
    );
}

function Cards({ children }: { children: ReactNode }) {
    return (
        <div data-lane-scroll className="relative min-h-0 flex-1 overflow-y-auto overscroll-contain px-2 pt-1 pb-3">
            <Lively className="flex flex-col gap-2">{children}</Lively>
        </div>
    );
}

/** A stage in progress. The lanes share the board's width. */
export function OpenLane({ stage, count, state, children }: LaneProps) {
    const heading = `funnel-stage-${stage.id}`;
    return (
        <section aria-labelledby={heading} data-lane={stage.id} className={cn(LANE, 'flex-[1_1_0]', STATES[state])}>
            <header className="flex items-start justify-between gap-2 px-3.5 pt-3 pb-2">
                <h2
                    id={heading}
                    tabIndex={-1}
                    className="ax-focus-ring min-w-0 rounded-sm text-[0.8125rem] leading-5 font-semibold [overflow-wrap:anywhere] text-foreground"
                >
                    {stage.name}
                </h2>
                <Count value={count} />
            </header>
            <Cards>{children}</Cards>
            {count === 0 && <p className="px-3.5 pb-4 text-xs text-foreground-muted">{text.noCards}</p>}
        </section>
    );
}

/** What an outcome lane shows once it is open. As the lane folds, it fades where it was. */
function Outcome({ note, children }: { note: string; children: ReactNode }) {
    const ref = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        const body = ref.current;
        if (!body) return undefined;
        arrive(body);
        return () => {
            const copy = lift(body);
            if (copy) land(copy, null);
        };
    }, []);
    return (
        <div ref={ref} className="flex min-h-0 w-(--lane) flex-1 flex-col">
            <p className="px-3.5 pb-2 text-xs leading-relaxed text-foreground-muted">{note}</p>
            <Cards>{children}</Cards>
        </div>
    );
}

type OutcomeProps = LaneProps & { note: string; folded: boolean; onToggle: () => void };

/** The stage's name and count: along the top of an open lane, down the spine of a folded one. */
function Face({ stage, count, folded }: Pick<OutcomeProps, 'stage' | 'count' | 'folded'>) {
    const ref = useRef<HTMLSpanElement>(null);
    const shown = useRef(folded);
    useLayoutEffect(() => {
        if (shown.current !== folded && ref.current) arrive(ref.current);
        shown.current = folded;
    }, [folded]);
    return (
        <span
            ref={ref}
            className={cn(
                'flex min-w-0 flex-1 gap-2.5',
                folded ? 'flex-col-reverse items-center justify-end' : 'items-start justify-between',
            )}
        >
            <span className={cn('min-w-0 truncate', folded && '[writing-mode:vertical-rl]')}>{stage.name}</span>
            <span className="flex items-center gap-1.5">
                <Count value={count} />
                {!folded && <CrmIcon name="fold" className="size-4 text-foreground-muted" />}
            </span>
        </span>
    );
}

/** Ganho and Perdido: a spine with the count, which opens into a lane like the others. */
export function OutcomeLane({ stage, count, state, note, folded, onToggle, children }: OutcomeProps) {
    const heading = `funnel-stage-${stage.id}`;
    return (
        <section
            aria-labelledby={heading}
            data-lane={stage.id}
            className={cn(LANE, folded ? 'flex-[0_0_3.25rem]' : 'flex-[1_1_0]', STATES[state])}
        >
            <h2 className={cn('min-h-0', folded && 'flex-1')}>
                <button
                    type="button"
                    id={heading}
                    aria-expanded={!folded}
                    title={folded ? text.unfoldStage(stage.name) : text.foldStage(stage.name)}
                    onClick={onToggle}
                    className={cn(
                        'ax-focus-ring flex h-full cursor-pointer rounded-card px-3.5 pt-3 pb-2 text-[0.8125rem] leading-5 font-semibold text-foreground -outline-offset-2 transition-colors hover:bg-foreground/4',
                        folded ? 'w-full' : 'w-(--lane)',
                    )}
                >
                    <Face stage={stage} count={count} folded={folded} />
                </button>
            </h2>
            {!folded && <Outcome note={note}>{children}</Outcome>}
        </section>
    );
}
