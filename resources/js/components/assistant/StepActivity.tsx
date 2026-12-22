import { useRef, useState } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { Room, useJoining } from './rooms';
import type { Step } from './runFacts';
import type { ActivityItem } from './types';
import { outcomeWords, toolWords } from './wording';

/** What a step shows at once; a longer list opens on demand. */
const SHOWN = 3;

/** One finished action. It opens its own room when it joins a card that is being watched. */
function Action({ action }: { action: ActivityItem }) {
    const ref = useRef<HTMLLIElement>(null);
    useJoining(ref);
    const outcome = outcomeWords(action.outcome);
    return (
        <li ref={ref} data-activity={action.id} className="flex gap-2 pt-1">
            <span aria-hidden="true" className="mt-2 size-1 shrink-0 rounded-full bg-foreground/35" />
            <span className="min-w-0">
                {toolWords(action)}
                {outcome && <span className="font-medium text-foreground"> · {outcome}</span>}
            </span>
        </li>
    );
}

/** The step's finished actions, and one neutral line while it works on the next. */
export function StepActivity({ step }: { step: Step }) {
    const [all, setAll] = useState(false);
    const hidden = all ? 0 : Math.max(0, step.activity.length - SHOWN);
    const running = step.status === 'running';
    return (
        <div className="text-xs leading-5 text-foreground-muted">
            {hidden > 0 && (
                <Room className="pt-1">
                    <button
                        type="button"
                        onClick={() => setAll(true)}
                        className="ax-focus-ring cursor-pointer rounded-sm underline decoration-foreground/25 underline-offset-3 hover:text-foreground"
                    >
                        {text.card.moreActions(hidden)}
                    </button>
                </Room>
            )}
            {step.activity.length > 0 && (
                <ul>
                    {step.activity.slice(hidden).map((action) => (
                        <Action key={action.id} action={action} />
                    ))}
                </ul>
            )}
            {step.error && <p className="pt-1 text-danger">{step.error}</p>}
            {running && (
                <Room className="pt-1">
                    <span className="ax-working-words">{text.card.stepWorking}</span>
                </Room>
            )}
        </div>
    );
}
