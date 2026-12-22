import { Link } from '@inertiajs/react';
import { useState } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { Button } from '../ui';
import { AskMore } from './AskMore';
import { useActions, useAssistantState } from './context';
import { ErrorLine } from './ErrorLine';
import { Morph, MORPH_CONTROL } from './Morph';
import type { Place } from './places';
import { PlanActions } from './PlanActions';
import { Parting, Room } from './rooms';
import { canRetry, isActive, isDraft, isPlanned, wasRepeated } from './runFacts';
import { ASSISTANT_HREF } from './screen';
import type { AgentRun } from './types';
import { type CardRequest, useRequest } from './useRequest';

type RunProps = { run: AgentRun };

function StopButton({ run, request: { busy, start } }: RunProps & { request: CardRequest }) {
    const actions = useActions();
    return (
        <Parting>
            <Button
                size="sm"
                variant="secondary"
                loading={busy === 'stop'}
                onClick={() => void start('stop', () => actions.stop(run))}
            >
                {busy === 'stop' ? text.card.stopping : text.card.stop}
            </Button>
        </Parting>
    );
}

/** The new card grows out of the button; this one keeps what happened. */
function RetryButton({ run, request: { busy, start } }: RunProps & { request: CardRequest }) {
    const actions = useActions();
    return (
        <Parting>
            <Button
                size="sm"
                variant="secondary"
                loading={busy === 'retry'}
                onClick={({ currentTarget }) => void start('retry', () => actions.retry(run, currentTarget))}
            >
                {text.card.retry}
            </Button>
        </Parting>
    );
}

function SessionLink({ run }: RunProps) {
    return (
        <Link
            href={`${ASSISTANT_HREF}/${run.session_id}`}
            className="ax-focus-ring -mr-2.5 ml-auto inline-flex h-8 items-center rounded-pill px-2.5 text-[0.8125rem] font-medium text-foreground-muted transition-colors duration-150 hover:bg-foreground/8 hover:text-foreground"
        >
            {text.card.openSession}
        </Link>
    );
}

type Control = 'plan' | 'stop' | 'retry' | 'ask';

/** What the person can do now: answer the plan, stop the work, or go on from how it ended. */
function controlOf(run: AgentRun, place: Place, repeated: boolean): Control | null {
    if (isPlanned(run)) return 'plan';
    if (run.can_stop) return 'stop';
    if (canRetry(run) && !repeated) return 'retry';
    /* A conversation has its own composer at the top of its page. */
    return isActive(run) || place === 'session' ? null : 'ask';
}

/**
 * One row for what can be done with the whole task. Its first control follows the state of the run in
 * the same place; the way to the conversation stays where it is.
 */
export function CardFooter({ run, place, className }: RunProps & { place: Place; className?: string }) {
    const [asking, setAsking] = useState(false);
    const request: CardRequest = useRequest();
    const repeated = useAssistantState((state) => wasRepeated(state.runs, run));
    const control = controlOf(run, place, repeated);
    if (isDraft(run) || (place === 'session' && !control)) return null;
    const row = (
        <div className="relative flex min-h-8 flex-wrap items-center gap-y-1">
            {control === 'plan' && <PlanActions run={run} request={request} />}
            {control === 'stop' && <StopButton run={run} request={request} />}
            {control === 'retry' && <RetryButton run={run} request={request} />}
            {control === 'ask' && (
                <Parting>
                    <Button size="sm" variant="secondary" onClick={() => setAsking(true)} {...MORPH_CONTROL}>
                        {text.card.askMore}
                    </Button>
                </Parting>
            )}
            {place !== 'session' && <SessionLink run={run} />}
        </div>
    );
    return (
        <Room className={className}>
            <ErrorLine words={request.error} className="pb-2" />
            <Morph open={asking} closed={row}>
                <AskMore run={run} onDone={() => setAsking(false)} />
            </Morph>
        </Room>
    );
}
