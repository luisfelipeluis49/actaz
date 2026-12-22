import { type CSSProperties, useRef } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { Swap } from '../motion';
import { cn } from '../ui/cn';
import { AgentStack, stackWidth } from './AgentGlyph';
import { Icon } from './icons';
import { Parting } from './rooms';
import { markOf, type Progress, progressOf, stepsOf, titleOf } from './runFacts';
import { shareOf, StateMark } from './StateMark';
import type { AgentRun } from './types';
import { useEndRoom } from './useEndRoom';
import { useNow } from './useNow';
import { useOwnHeight } from './useOwnHeight';
import { Words } from './Words';
import { statusLine } from './wording';

/** What the count takes from the end of its line, and the gap before anything that stands there. */
const SHARE_PX = 92;
const GAP_PX = 10;

/** What was asked, on one line; unfolded, on as many as it takes. */
function Title({ words, open, end }: { words: string; open: boolean; end: number }) {
    const ref = useRef<HTMLSpanElement>(null);
    useOwnHeight(ref, open, { whiteSpace: 'normal' });
    const style = useEndRoom(ref, end, open);
    return (
        <span
            ref={ref}
            style={style}
            className={cn(
                'block min-w-0 text-sm leading-5 font-medium text-foreground',
                open ? 'overflow-hidden break-words' : 'truncate',
            )}
        >
            {words}
        </span>
    );
}

/** Its own component: the clock it reads redraws one line, not the card. */
function StatusLine({ run, open, end }: { run: AgentRun; open: boolean; end: number }) {
    const ref = useRef<HTMLSpanElement>(null);
    const style = useEndRoom(ref, end);
    const { about, words, working } = statusLine(run, useNow(), open);
    return (
        <span ref={ref} style={style} className="col-start-2 flex min-w-0 overflow-x-clip">
            <Words about={about} working={working} className="text-[0.8125rem] leading-5 text-foreground-muted">
                {words}
            </Words>
        </span>
    );
}

/**
 * How far the task is. It stands beside the title, and beside the status once the title needs all of
 * its line: the text of an open card must not move because a task goes on.
 */
function Share({ progress, open }: { progress: Progress; open: boolean }) {
    const { done, all } = progress;
    return (
        <Parting
            as="span"
            data-open={open || undefined}
            className="ax-progress-place absolute right-[2.375rem] bottom-3 flex h-5 items-center gap-2 whitespace-nowrap"
        >
            <span aria-hidden="true" className="h-1 w-14 overflow-hidden rounded-full bg-foreground/10">
                <span
                    className="ax-progress block h-full rounded-full bg-accent"
                    style={{ '--ax-filled': shareOf(progress) } as CSSProperties}
                />
            </span>
            <span className="text-xs text-foreground-muted tabular-nums">
                <span aria-hidden="true">
                    <Swap value={done}>{done}</Swap>/{all}
                </span>
                <span className="sr-only">{text.card.steps(done, all)}</span>
            </span>
        </Parting>
    );
}

/** One step alone, or a task that ended well, needs no count. */
function hasShare(run: AgentRun, { all }: Progress): boolean {
    return all > 1 && ['running', 'queued', 'partial', 'cancelled'].includes(run.status);
}

type RowProps = { run: AgentRun; open: boolean; controls: string; onToggle: () => void };

/** The folded card: two lines, one button. Unfolded, its agents stand at their steps instead. */
export function CardRow({ run, open, controls, onToggle }: RowProps) {
    const progress = progressOf(run);
    const types = stepsOf(run).map((step) => step.agentType);
    const share = hasShare(run, progress);
    const besideStatus = types.length > 0 ? stackWidth(types) + GAP_PX : 0;
    return (
        <button
            type="button"
            data-card-row
            aria-expanded={open}
            aria-controls={open ? controls : undefined}
            onClick={onToggle}
            className="ax-focus-ring group relative grid w-full cursor-pointer grid-cols-[1.25rem_minmax(0,1fr)_1rem] gap-x-2.5 gap-y-0.5 rounded-card p-3 text-left -outline-offset-2"
        >
            <StateMark mark={markOf(run)} filled={shareOf(progress)} className="size-5" />
            <Title words={titleOf(run)} open={open} end={share && !open ? SHARE_PX : 0} />
            <Icon
                name="chevron"
                className={cn(
                    'mt-0.5 text-foreground-muted transition-[rotate,color] duration-200 ease-standard group-hover:text-foreground',
                    open && 'rotate-180',
                )}
            />
            <StatusLine run={run} open={open} end={open ? (share ? SHARE_PX : 0) : besideStatus} />
            {types.length > 0 && (
                <AgentStack types={types} hidden={open} className="absolute right-[2.375rem] bottom-3" />
            )}
            {share && <Share progress={progress} open={open} />}
        </button>
    );
}
