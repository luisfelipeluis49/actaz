import { useMemo, useRef } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { unreadableText } from '../../i18n/unreadable';
import { Lively } from '../motion';
import { useActions, useAssistantState } from './context';
import { addStep, agentOptions, editStep, MAX_STEPS, moveStep, planOf, removeStep, stepKey } from './plan';
import type { StepEditing } from './PlanFields';
import { Room } from './rooms';
import { isActive, isPlanned, stepsOf } from './runFacts';
import { StateMark } from './StateMark';
import type { DraftStep, PlanDraft } from './state';
import { StepRow } from './StepRow';
import type { AgentRun } from './types';

/** The plan of a run as it stands on this screen, edited or not. */
export function usePlan(run: AgentRun): PlanDraft {
    const draft = useAssistantState((state) => state.plans[run.id]);
    return useMemo(() => planOf(run, draft), [run, draft]);
}

function useEditing(run: AgentRun, plan: PlanDraft) {
    const actions = useActions();
    const types = useAssistantState((state) => state.agentTypes);
    const save = (next: PlanDraft) => actions.editPlan(run.id, next);
    const of = (step: DraftStep, i: number): StepEditing => ({
        step,
        position: i + 1,
        count: plan.steps.length,
        agents: agentOptions(run, types, step),
        change: (change) => save(editStep(plan, i, change)),
        move: (by) => save(moveStep(plan, i, by)),
        remove: () => save(removeStep(plan, i)),
    });
    const add = () => {
        const last = plan.steps[plan.steps.length - 1];
        const [first] = agentOptions(run, types, last);
        save(addStep(plan, first));
    };
    return { of, add };
}

/** The last branch of the line, where another step can grow. */
function AddStep({ onAdd }: { onAdd: () => void }) {
    return (
        <Room className="ax-step pt-2 pb-1 pl-[2.625rem]">
            <button
                type="button"
                onClick={onAdd}
                className="ax-focus-ring group -my-1 inline-flex h-7 cursor-pointer items-center gap-2.5 rounded-lg pr-2 text-[0.8125rem] font-medium text-foreground-muted transition-colors duration-150 hover:text-foreground"
            >
                <StateMark mark="add" className="size-4 group-hover:[--ax-mark-color:var(--ax-foreground)]" />
                {text.plan.add}
            </button>
        </Room>
    );
}

/** The new step is drawn in this same press; its objective is what the person writes next. */
function focusNewStep(box: HTMLElement | null) {
    requestAnimationFrame(() => {
        const fields = box?.querySelectorAll('textarea') ?? [];
        fields[fields.length - 1]?.focus({ preventScroll: true });
    });
}

function LostPlan() {
    return (
        <p role="status" className="text-[0.8125rem] text-danger">
            {unreadableText.plan}
        </p>
    );
}

/** The run's steps on a line that comes down from the card's mark. Before it starts they are fields. */
export function Steps({ run }: { run: AgentRun }) {
    const box = useRef<HTMLDivElement>(null);
    const plan = usePlan(run);
    const editing = useEditing(run, plan);
    const reviewing = isPlanned(run);
    const steps = stepsOf(reviewing ? { ...run, plan: plan.steps } : run);
    /* Until there are steps, their first row says that they are coming, and then becomes the first step. */
    const rows = steps.length === 0 && isActive(run) ? [undefined] : steps;
    const roomLeft = reviewing && !run.plan_unreadable && plan.steps.length < MAX_STEPS;
    const add = () => {
        editing.add();
        focusNewStep(box.current);
    };
    return (
        <div ref={box}>
            <Lively
                as="ol"
                aria-label={text.card.stepsLabel}
                data-continued={roomLeft || undefined}
                className="ax-steps relative"
            >
                {rows.map((step, i) => (
                    <StepRow
                        key={stepKey(plan, i)}
                        step={step}
                        editing={reviewing ? editing.of(plan.steps[i], i) : undefined}
                    />
                ))}
            </Lively>
            {roomLeft && <AddStep onAdd={add} />}
            {reviewing && run.plan_unreadable && <LostPlan />}
        </div>
    );
}
