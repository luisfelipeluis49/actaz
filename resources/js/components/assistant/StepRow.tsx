import { useRef } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { Swap } from '../motion';
import { AgentGlyph } from './AgentGlyph';
import { AgentName, Objective, StepControls, type StepEditing } from './PlanFields';
import { Alive, Parting, Room, useJoining, useLife } from './rooms';
import type { Step } from './runFacts';
import { StepMark } from './StateMark';
import { StepActivity } from './StepActivity';
import { durationWords } from './wording';

function StepName({ step, editing }: { step: Step; editing?: StepEditing }) {
    const took = durationWords(step.startedAt, step.finishedAt);
    return (
        <div className="relative flex h-5 items-center gap-2">
            <Swap value={step.agentType}>
                <AgentGlyph type={step.agentType} />
            </Swap>
            <AgentName label={step.agentLabel} editing={editing} />
            {editing && (
                <Parting className="ml-auto">
                    <StepControls {...editing} />
                </Parting>
            )}
            {took && <Parting className="ml-auto shrink-0 text-xs text-foreground-muted tabular-nums">{took}</Parting>}
        </div>
    );
}

/** What an agent does, in the place where the card said that its steps were coming. */
function StepBody({ step, editing }: { step: Step; editing?: StepEditing }) {
    return (
        <>
            <Parting>
                <StepName step={step} editing={editing} />
            </Parting>
            <Room className="pt-1">
                <Objective words={step.objective} editing={editing} />
            </Room>
            {!editing && <StepActivity step={step} />}
        </>
    );
}

/**
 * One step on the line of its card. The row is the same one from the plan to the finished step: its
 * fields settle into words, its mark fills, and what it did gathers under it. Without a step it is
 * the place where the first one will be.
 */
export function StepRow({ step, editing }: { step?: Step; editing?: StepEditing }) {
    const ref = useRef<HTMLLIElement>(null);
    const life = useLife();
    useJoining(ref);
    return (
        <li ref={ref} data-step={step?.status ?? 'coming'} className="ax-step list-none pt-2 pr-3 pb-1 pl-[2.625rem]">
            <Alive life={life}>
                <div className="flex gap-2.5">
                    <StepMark status={step?.status} className="mt-0.5 size-4" />
                    <div className="relative min-w-0 flex-1">
                        {step ? (
                            <StepBody step={step} editing={editing} />
                        ) : (
                            <Parting className="text-[0.8125rem] leading-5 text-foreground-muted">
                                {text.card.stepsSoon}
                            </Parting>
                        )}
                    </div>
                </div>
            </Alive>
        </li>
    );
}
