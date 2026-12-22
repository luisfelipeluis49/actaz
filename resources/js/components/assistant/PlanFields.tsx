import { type MouseEvent, type RefObject, useRef } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { SmoothHeight } from '../motion';
import { cn } from '../ui/cn';
import { IconButton } from './IconButton';
import { Icon } from './icons';
import { passOver } from './passOver';
import type { DraftStep } from './state';
import type { AgentTypeOption } from './types';

/** The longest objective the server takes. */
const OBJECTIVE_MAX = 2000;

/** What the person can do to one step of a plan. */
export type StepEditing = {
    step: DraftStep;
    position: number;
    count: number;
    agents: AgentTypeOption[];
    change: (change: Partial<DraftStep>) => void;
    move: (by: 1 | -1) => void;
    remove: () => void;
};

function AgentChoice({ step, position, agents, change }: StepEditing) {
    const choose = (value: string) => {
        const agent = agents.find((option) => option.value === value);
        if (agent) change({ agent_type: agent.value, agent_label: agent.label });
    };
    return (
        <select
            value={step.agent_type}
            aria-label={text.plan.agent(position)}
            onChange={(event) => choose(event.target.value)}
            className="ax-focus-ring h-7 max-w-full appearance-none rounded-lg bg-transparent pr-6 pl-1.5 transition-colors duration-150 hover:bg-foreground/6"
        >
            {agents.map(({ value, label }) => (
                <option key={value} value={value}>
                    {label}
                </option>
            ))}
        </select>
    );
}

/** The agent's name. In a plan it is also where another agent is chosen: only the arrow comes and goes. */
export function AgentName({ label, editing }: { label: string; editing?: StepEditing }) {
    return (
        <span className="relative -my-1 -ml-1.5 inline-flex min-w-0 items-center text-[0.8125rem] font-medium text-foreground">
            {editing ? (
                <AgentChoice {...editing} />
            ) : (
                <span className="h-7 truncate pr-6 pl-1.5 leading-7">{label}</span>
            )}
            <Icon
                name="chevron"
                className={cn(
                    'pointer-events-none absolute right-1.5 size-3.5 text-foreground-muted transition-opacity duration-200',
                    !editing && 'opacity-0',
                )}
            />
        </span>
    );
}

const small = 'size-7 [&_svg]:size-3.5';

export function StepControls({ position, count, move, remove }: StepEditing) {
    const moveBy = (by: 1 | -1) => (event: MouseEvent<HTMLElement>) => {
        passOver(event.currentTarget.closest<HTMLElement>('[data-step]'));
        move(by);
    };
    return (
        <span className="-my-1 -mr-1 ml-auto flex shrink-0">
            <IconButton
                icon="up"
                label={text.plan.up(position)}
                off={position === 1}
                onClick={moveBy(-1)}
                className={small}
            />
            <IconButton
                icon="down"
                label={text.plan.down(position)}
                off={position === count}
                onClick={moveBy(1)}
                className={small}
            />
            <IconButton
                icon="close"
                label={text.plan.remove(position)}
                off={count === 1}
                onClick={remove}
                className={small}
            />
        </span>
    );
}

/** Reads as a sentence until it is pressed: the field shows itself around the same words. */
export function ObjectiveField({
    step,
    position,
    change,
    field,
}: StepEditing & { field: RefObject<HTMLTextAreaElement | null> }) {
    return (
        <textarea
            ref={field}
            rows={1}
            value={step.objective}
            maxLength={OBJECTIVE_MAX}
            aria-label={text.plan.objective(position)}
            placeholder={text.plan.objectivePlaceholder}
            onChange={(event) => change({ objective: event.target.value })}
            className="ax-growing-field -mx-1.5 -my-1 block w-[calc(100%+0.75rem)] rounded-lg bg-transparent px-1.5 py-1 text-[0.8125rem] leading-5 text-foreground-muted outline-none transition-colors duration-200 placeholder:text-foreground-muted hover:bg-foreground/5 hover:text-foreground focus-visible:bg-input focus-visible:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
        />
    );
}

/** What the step is for: at most two lines once it runs, and a field with all of it before that. */
export function Objective({ words, editing }: { words: string; editing?: StepEditing }) {
    const field = useRef<HTMLTextAreaElement>(null);
    return (
        <SmoothHeight>
            {editing ? (
                <div className="py-px">
                    <ObjectiveField {...editing} field={field} />
                </div>
            ) : (
                <p className="line-clamp-2 py-px text-[0.8125rem] leading-5 text-foreground-muted">{words}</p>
            )}
        </SmoothHeight>
    );
}
