/** A plan while the person edits it. The keys follow each step into the run, so its row never changes hands. */
import type { DraftStep, PlanDraft } from './state';
import type { AgentRun, AgentTypeOption } from './types';

export const MAX_STEPS = 4;

/** These agents belong to the specialised workflows: the server refuses them in a free question. */
const WORKFLOW_AGENTS = new Set(['revisao_contratual', 'resposta_lgpd', 'resumo_publicacoes']);

export const stepKey = (plan: PlanDraft | undefined, index: number) => plan?.steps[index]?.key ?? `step-${index}`;

/** The plan as the person left it, or the server's when that is a newer one. */
export function planOf(run: AgentRun, draft: PlanDraft | undefined): PlanDraft {
    if (draft && draft.revision === run.plan_revision) return draft;
    const steps = run.plan.map((step, i) => ({
        agent_type: step.agent_type,
        agent_label: step.agent_label,
        objective: step.objective,
        key: stepKey(draft, i),
    }));
    return { revision: run.plan_revision, steps, changed: false };
}

const withSteps = (plan: PlanDraft, steps: DraftStep[]): PlanDraft => ({ ...plan, steps, changed: true });

export function editStep(plan: PlanDraft, index: number, change: Partial<DraftStep>): PlanDraft {
    return withSteps(
        plan,
        plan.steps.map((step, i) => (i === index ? { ...step, ...change } : step)),
    );
}

export function moveStep(plan: PlanDraft, index: number, by: 1 | -1): PlanDraft {
    const target = index + by;
    if (target < 0 || target >= plan.steps.length) return plan;
    const steps = [...plan.steps];
    [steps[index], steps[target]] = [steps[target], steps[index]];
    return withSteps(plan, steps);
}

export function removeStep(plan: PlanDraft, index: number): PlanDraft {
    if (plan.steps.length <= 1) return plan;
    return withSteps(
        plan,
        plan.steps.filter((_, i) => i !== index),
    );
}

export function addStep(plan: PlanDraft, agent: AgentTypeOption): PlanDraft {
    if (plan.steps.length >= MAX_STEPS) return plan;
    const key = `new-${plan.steps.reduce((most, step) => Math.max(most, Number(step.key.split('-')[1]) || 0), 0) + 1}`;
    return withSteps(plan, [...plan.steps, { agent_type: agent.value, agent_label: agent.label, objective: '', key }]);
}

/** The agents this run may use. The current one is always offered, even when the list does not know it. */
export function agentOptions(run: AgentRun, types: AgentTypeOption[], current: DraftStep): AgentTypeOption[] {
    const allowed = types.filter(({ value }) =>
        run.workflow_key ? value === run.workflow_key : !WORKFLOW_AGENTS.has(value),
    );
    if (allowed.some(({ value }) => value === current.agent_type)) return allowed;
    return [{ value: current.agent_type, label: current.agent_label || current.agent_type }, ...allowed];
}
