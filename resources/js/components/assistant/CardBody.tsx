import type { ReactNode } from 'react';

import { cn } from '../ui/cn';
import { ActionList } from './ActionCard';
import { Answer } from './Answer';
import { CardFooter } from './CardFooter';
import { CardMeta } from './CardMeta';
import type { Place } from './places';
import { Parting, Room } from './rooms';
import { isActive, longRequestOf, stepsOf } from './runFacts';
import { Steps } from './Steps';
import { cardColumn, resultColumn, wideResultColumn } from './styles';
import type { AgentRun } from './types';
import { awaitedWords, endingWords } from './wording';

/** Why there is no answer, in full, and what to do next. The row above only has room for a few words. */
function Ending({ words, failed }: { words: string; failed: boolean }) {
    return (
        <p
            className={cn(
                'rounded-xl px-3 py-2 text-[0.8125rem] leading-5',
                failed ? 'bg-danger-subtle text-danger-emphasis' : 'bg-foreground/5 text-foreground',
            )}
        >
            {words}
        </p>
    );
}

/** What was asked and how it is being done. */
function Work({ run }: { run: AgentRun }) {
    const request = longRequestOf(run);
    /* The line that leads from the card's mark to its steps, or to the place where they will be. */
    const line = isActive(run) || stepsOf(run).length > 0 ? '' : undefined;
    return (
        <>
            {request && (
                <p
                    data-line={line}
                    className={`ax-trunk ${cardColumn} max-h-60 overflow-y-auto pb-1.5 text-[0.8125rem] leading-5 break-words whitespace-pre-line text-foreground`}
                >
                    {request}
                </p>
            )}
            <div data-line={line} className={`ax-trunk ${cardColumn} pb-1`}>
                <CardMeta run={run} />
            </div>
            <Steps run={run} />
        </>
    );
}

/** What came of it: the answer, the actions to decide, or why there is neither. */
function Result({ run, answer, column }: { run: AgentRun; answer: ReactNode; column: string }) {
    const ending = endingWords(run);
    return (
        <>
            {ending && (
                <Room className={column}>
                    <Ending words={ending} failed={run.status === 'failed'} />
                </Room>
            )}
            {answer}
            {run.proposals.length > 0 && (
                <Room build className={column}>
                    <ActionList run={run} />
                </Room>
            )}
        </>
    );
}

/** The answer's own place beside the steps. It is there from the start: nothing moves when the answer comes. */
function Sheet({ run }: { run: AgentRun }) {
    const awaited = awaitedWords(run);
    if (!run.answer && !awaited) return null;
    return (
        <Room className={cn(wideResultColumn, 'xl:flex xl:grow xl:flex-col', !run.answer && 'max-xl:hidden')}>
            <div
                className={cn(
                    'relative xl:flex xl:grow xl:flex-col xl:rounded-xl xl:bg-surface-subtle xl:px-5 xl:py-4',
                    awaited && 'xl:min-h-28',
                )}
            >
                {run.answer ? (
                    <Room build className="max-w-[46rem]">
                        <Answer run={run} />
                    </Room>
                ) : (
                    <Parting className="m-auto max-w-64 text-center text-[0.8125rem] leading-5 text-foreground-muted">
                        {awaited}
                    </Parting>
                )}
            </div>
        </Room>
    );
}

/** On a page there is width for both: the work on the left, what came of it on the right. */
function Columns({ run }: { run: AgentRun }) {
    return (
        <div className="xl:grid xl:grid-cols-[minmax(0,5fr)_minmax(0,7fr)]">
            <div className="min-w-0">
                <Work run={run} />
            </div>
            <div className="min-w-0 xl:flex xl:flex-col xl:gap-3">
                <Result run={run} answer={<Sheet run={run} />} column={wideResultColumn} />
            </div>
        </div>
    );
}

/** One column, as in the panel. */
function Column({ run }: { run: AgentRun }) {
    const answer = run.answer && (
        <Room build className={resultColumn}>
            <Answer run={run} />
        </Room>
    );
    return (
        <>
            <Work run={run} />
            <Result run={run} answer={answer} column={resultColumn} />
        </>
    );
}

/** Everything an unfolded card shows. Each part opens its own room when it joins later. */
export function CardBody({ run, place }: { run: AgentRun; place: Place }) {
    return (
        <>
            {place === 'panel' ? <Column run={run} /> : <Columns run={run} />}
            <CardFooter run={run} place={place} className={`${cardColumn} pt-3`} />
            <div className="h-3" />
        </>
    );
}
