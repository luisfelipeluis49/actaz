/** What a run's data says: its group, its steps, how far it is. Plain functions, no wording. */
import type { ActivityItem, AgentProposal, AgentRun, AgentSubtask, PlanStepItem } from './types';

export type Group = 'waiting' | 'working' | 'finished';

/** What the round mark of a card or a step shows. */
export type Mark = 'queued' | 'working' | 'stalled' | 'waiting' | 'done' | 'partial' | 'failed' | 'stopped';

/** `stalled` has not answered for a while; `stopped` was cut short by the person; `skipped` never began. */
export type StepStatus = 'planned' | 'queued' | 'running' | 'stalled' | 'done' | 'failed' | 'stopped' | 'skipped';

export type Step = {
    agentType: string;
    agentLabel: string;
    objective: string;
    status: StepStatus;
    activity: ActivityItem[];
    error: string | null;
    startedAt: string | null;
    finishedAt: string | null;
};

/** The service was busy, or the task stopped answering: asked again, it may well work. */
const PASSING = new Set(['provider_unavailable', 'timeout']);

export const isActive = (run: AgentRun) => run.status === 'queued' || run.status === 'running';

export const isPlanned = (run: AgentRun) => run.status === 'aguardando_aprovacao';

/** A plan that was turned down shares its status with a stopped run; only its history tells them apart. */
export const wasDeclined = (run: AgentRun) =>
    run.status === 'cancelled' && Boolean(run.plan_revisions?.some(({ action }) => action === 'cancelled'));

/** A request on its way to the server: it has a card already, but no address yet. */
export const isDraft = (run: AgentRun) => run.id < 0;

/** It ended because of something that passes. Its files are gone from here, so with them it is not the same request. */
export const canRetry = (run: AgentRun) =>
    run.status === 'failed' && PASSING.has(run.error_code ?? '') && !run.attachments?.length;

/** A newer task already asks the same: one repetition is enough. */
export const wasRepeated = (runs: AgentRun[], run: AgentRun) =>
    runs.some((other) => other.id > run.id && other.prompt === run.prompt);

export function pendingProposals(run: AgentRun): AgentProposal[] {
    return run.proposals.filter((proposal) => proposal.status === 'pending');
}

/** Same rule as the server's counts: what still runs is working, whatever it has proposed so far. */
export function groupOf(run: AgentRun): Group {
    if (isActive(run)) return 'working';
    return isPlanned(run) || pendingProposals(run).length > 0 ? 'waiting' : 'finished';
}

const MARKS: Record<AgentRun['status'], Mark> = {
    queued: 'queued',
    aguardando_aprovacao: 'waiting',
    running: 'working',
    completed: 'done',
    partial: 'partial',
    failed: 'failed',
    cancelled: 'stopped',
};

export function markOf(run: AgentRun): Mark {
    if (groupOf(run) === 'waiting') return 'waiting';
    return isActive(run) && run.stalled ? 'stalled' : (MARKS[run.status] ?? 'queued');
}

function plannedStep(step: PlanStepItem): Step {
    return {
        agentType: step.agent_type,
        agentLabel: step.agent_label ?? '',
        objective: step.objective,
        status: 'planned',
        activity: [],
        error: null,
        startedAt: null,
        finishedAt: null,
    };
}

/** Stopping a run closes its open steps as failed, at the very moment it ends. Nothing failed there. */
const wasCut = (run: AgentRun, { status, finished_at: ended }: AgentSubtask) =>
    run.status === 'cancelled' && status === 'failed' && ended === run.finished_at;

/** Nothing may look alive that is not: a step of a run that ended, or that does not answer, is still. */
function stepStatus(run: AgentRun, subtask: AgentSubtask): StepStatus {
    const { status, started_at: started } = subtask;
    if (wasCut(run, subtask)) return started ? 'stopped' : 'skipped';
    if (status === 'done' || status === 'failed') return status;
    if (!isActive(run)) return 'skipped';
    return status === 'running' && run.stalled ? 'stalled' : status;
}

/** The steps as they run, or as they are planned while nothing has started. */
export function stepsOf(run: AgentRun): Step[] {
    if (run.subtasks.length === 0) return run.plan.map(plannedStep);
    return run.subtasks.map((subtask) => ({
        agentType: subtask.agent_type,
        agentLabel: subtask.agent_label,
        objective: subtask.objective,
        status: stepStatus(run, subtask),
        activity: subtask.activity ?? [],
        error: wasCut(run, subtask) ? null : subtask.error_message,
        startedAt: subtask.started_at ?? null,
        finishedAt: subtask.finished_at ?? null,
    }));
}

export type Progress = { done: number; all: number };

/** Steps that ended while the run works; once it is over, only those that worked count. */
export function progressOf(run: AgentRun): Progress {
    const steps = stepsOf(run);
    const ended = isActive(run) ? ['done', 'failed'] : ['done'];
    return { done: steps.filter((step) => ended.includes(step.status)).length, all: steps.length };
}

/** The steps at work: some run side by side. The one that did something last comes first. */
export function runningSteps(run: AgentRun): Step[] {
    const lastNews = (step: Step) => step.activity.at(-1)?.at ?? '';
    const running = stepsOf(run).filter((step) => step.status === 'running');
    return running.sort((a, b) => lastNews(b).localeCompare(lastNews(a)));
}

/** The first seconds of a task: it is at work, and nobody knows its steps yet. */
export const isPlanning = (run: AgentRun) => run.status === 'running' && stepsOf(run).length === 0;

/** All steps have ended and the run has not: the answer is being put together. */
export function isConcluding(run: AgentRun): boolean {
    const { done, all } = progressOf(run);
    return run.status === 'running' && all > 0 && done === all;
}

/** The longest request that is a title as it stands. */
const TITLE_MAX = 160;
/** What the server keeps of a longer one to name a conversation. */
const TITLE_CUT = 80;

const oneLine = (words: string) => words.trim().replace(/\s+/g, ' ');

/**
 * What the person asked. A conversation is named after its first question, so the title and the
 * request are the same words there; a later question goes by its own.
 */
export function titleOf(run: AgentRun): string {
    const [name, request] = [oneLine(run.session_title), oneLine(run.prompt)];
    if (request === '') return name;
    if (request.length <= TITLE_MAX) return request;
    return `${Array.from(request).slice(0, TITLE_CUT).join('').trimEnd()}…`;
}

/** The whole request, when the title is not all of it. */
export function longRequestOf(run: AgentRun): string | null {
    return run.prompt.trim() === titleOf(run) ? null : run.prompt.trim();
}
