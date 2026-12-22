import { type AnimationEvent, useState } from 'react';

import { cn } from '../ui/cn';
import type { Mark, Progress, StepStatus } from './runFacts';

/**
 * The mark of a card, or of one of its steps: `coming` stands where steps will be, `planned` is not
 * certain yet, `resting` has its turn later and `crossed` has failed.
 */
type Sign = Mark | 'coming' | 'planned' | 'resting' | 'crossed' | 'add';

/** 20 px grid. A check is drawn in one stroke; a half one stops on the way up. */
const SIGNS: Partial<Record<Sign, string>> = {
    waiting: 'M8 7.25v5.5M12 7.25v5.5',
    done: 'm6.6 10.3 2.3 2.3 4.5-5',
    partial: 'm6.6 10.3 2.3 2.3 1.9-2.1',
    failed: 'M10 6v4.6M10 13.6v.1',
    crossed: 'm7.5 7.5 5 5M12.5 7.5l-5 5',
    add: 'M10 6.6v6.8M6.6 10h6.8',
};

type Props = {
    mark: Sign;
    /** How much of the ring is filled while it works, from 0 to 1. */
    filled?: number;
    /** Draw the sign as it appears, not only when the mark changes. */
    drawn?: boolean;
    className?: string;
};

type Turn = { now: Sign; before: Sign | null; drawing: boolean };

/**
 * One sign giving way to the next. Once it is drawn nothing of that is left on the element: a card
 * that changes place is put into the page again, and would draw its old signs a second time.
 */
function useTurn(mark: Sign, drawn: boolean) {
    const [turn, setTurn] = useState<Turn>({ now: mark, before: null, drawing: drawn });
    const current = turn.now === mark ? turn : { now: mark, before: turn.now, drawing: true };
    if (current !== turn) setTurn(current);
    const settle = ({ animationName }: AnimationEvent) => {
        const goneFirst = animationName === 'ax-gone' && (SIGNS[mark] || mark === 'stopped');
        if (!goneFirst) setTurn({ now: mark, before: null, drawing: false });
    };
    return { ...current, settle };
}

/**
 * One drawing for every state, so a state turns into the next in front of the reader: the ring
 * fills as steps end, closes, and the check is drawn inside it. Decorative; the words beside it say
 * the same.
 */
export function StateMark({ mark, filled = 0, drawn = false, className }: Props) {
    const { before, drawing, settle } = useTurn(mark, drawn);
    const sign = SIGNS[mark];
    const leaving = before ? SIGNS[before] : undefined;
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 20 20"
            data-mark={mark}
            data-changed={drawing || undefined}
            onAnimationEnd={settle}
            className={cn('ax-mark shrink-0', className)}
            style={{ '--ax-filled': filled } as React.CSSProperties}
        >
            <circle className="ax-mark-disc" cx="10" cy="10" r="9.25" />
            <circle className="ax-mark-track" cx="10" cy="10" r="8" pathLength="1" />
            <circle className="ax-mark-sweep" cx="10" cy="10" r="8" pathLength="1" />
            <circle className="ax-mark-arc" cx="10" cy="10" r="8" pathLength="1" />
            {leaving && <path key={`${before}-gone`} className="ax-mark-gone" d={leaving} />}
            {sign && <path key={mark} className="ax-mark-sign" d={sign} pathLength="1" />}
            {mark === 'stopped' && (
                <rect key="stopped" className="ax-mark-stop" x="7" y="7" width="6" height="6" rx="1.25" />
            )}
        </svg>
    );
}

export const shareOf = ({ done, all }: Progress) => (all === 0 ? 0 : done / all);

const STEP_MARKS: Record<StepStatus, Sign> = {
    planned: 'planned',
    queued: 'resting',
    running: 'working',
    stalled: 'stalled',
    done: 'done',
    failed: 'crossed',
    stopped: 'stopped',
    skipped: 'resting',
};

export function StepMark({ status, className }: { status?: StepStatus; className?: string }) {
    return <StateMark mark={status ? STEP_MARKS[status] : 'coming'} className={className} />;
}
