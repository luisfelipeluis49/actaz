/** Every sentence the pill and the cards say about a task, from its data alone. */
import { assistantText as text, assistenteText } from '../../i18n/assistente';
import { relativeTimeBR } from '../../i18n/notifications';
import {
    groupOf,
    isActive,
    isConcluding,
    isDraft,
    isPlanned,
    isPlanning,
    pendingProposals,
    type Progress,
    progressOf,
    runningSteps,
    type Step,
    wasDeclined,
} from './runFacts';
import type { ActivityItem, AgentRun } from './types';

/** `about` says when the sentence itself changed: a clock ticking inside it is not news. */
export type Line = { about: string; words: string; working?: boolean };

export function toolWords({ tool, title }: Pick<ActivityItem, 'tool' | 'title'>): string {
    return title || text.tools[tool] || text.toolFallback;
}

export const outcomeWords = (outcome: string): string | null => text.outcomes[outcome] ?? null;

/** The server names a conversation after the first 80 characters of its first request, wherever they end. */
const NAME_CUT = 80;

/** The name of a conversation, never with half a word at its end. */
export function conversationName(title: string, limit = NAME_CUT): string {
    if (title.length < limit) return title;
    const cut = title.slice(0, limit);
    return `${cut.slice(0, cut.lastIndexOf(' ')).trimEnd() || cut}…`;
}

/** "há 5 min", "agora", or "em 19/12/2026 14:41" once it is old. */
export function agoWords(at: string | null, now: Date): string {
    const words = relativeTimeBR(at, now);
    return /^\d/.test(words) ? `em ${words}` : words;
}

/** "42 s", "3 min", "1 h 05": how long a step took. */
export function durationWords(from: string | null, to: string | null): string | null {
    if (!from || !to) return null;
    const seconds = Math.max(1, Math.round((Date.parse(to) - Date.parse(from)) / 1000));
    if (!Number.isFinite(seconds)) return null;
    if (seconds < 60) return `${seconds} s`;
    const minutes = Math.round(seconds / 60);
    if (minutes < 60) return `${minutes} min`;
    return `${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, '0')}`;
}

/** How long the work has been going on, or how long it took: the row above says when it ended. */
export function elapsed(run: AgentRun, now: Date): Line {
    const took = isActive(run) ? null : durationWords(run.started_at, run.finished_at);
    if (took) return { about: 'took', words: text.card.took(took) };
    if (run.started_at) return { about: run.started_at, words: text.card.started(agoWords(run.started_at, now)) };
    return { about: 'asked', words: text.card.asked(agoWords(run.created_at, now)) };
}

const lower = (words: string) => words.charAt(0).toLowerCase() + words.slice(1);

const working = (words: string): Line => ({ about: words, words, working: true });

/** What the agents at work finished last; before that, only that they work. */
function stepsLine(steps: Step[]): Line {
    const [{ agentLabel, activity }] = steps;
    const last = activity.at(-1);
    if (last) return working(text.card.action(agentLabel, lower(toolWords(last))));
    return working(steps.length > 1 ? text.card.several(steps.length) : text.card.working(agentLabel));
}

/** What a task does while none of its steps is at work. */
function betweenSteps(run: AgentRun): string {
    if (isDraft(run)) return text.card.sending;
    if (run.status === 'queued') return text.card.queued;
    if (isPlanning(run)) return text.card.planning;
    return isConcluding(run) ? text.card.concluding : text.card.starting;
}

function workingLine(run: AgentRun): Line {
    if (run.stalled) return { about: 'stalled', words: text.card.stalled };
    const steps = runningSteps(run);
    return steps.length > 0 ? stepsLine(steps) : working(betweenSteps(run));
}

function failureWords(run: AgentRun): string {
    return assistenteText.runErrors[run.error_code ?? ''] ?? assistenteText.runErrorFallback;
}

/** Why a run ended without an answer, and what to do next. */
export function endingWords(run: AgentRun): string | null {
    if (run.status === 'failed') return failureWords(run);
    if (run.status !== 'cancelled') return null;
    return wasDeclined(run) ? text.card.declined : text.card.interrupted;
}

/** Said in the answer's place while there is no answer yet. */
export function awaitedWords(run: AgentRun): string | null {
    if (isPlanned(run)) return text.card.answerAfterPlan;
    return isActive(run) ? text.card.answerSoon : null;
}

function endedLine(run: AgentRun, now: Date, open: boolean): Line {
    if (run.status === 'failed' && !open) return { about: 'failure', words: failureWords(run) };
    const how = wasDeclined(run) ? 'declined' : run.status;
    const ended = text.card.ended[how as keyof typeof text.card.ended] ?? text.card.ended.completed;
    return { about: how, words: `${ended} ${agoWords(run.finished_at, now)}` };
}

/** The card's second line: what is happening now. An open card tells the reason of a failure below. */
export function statusLine(run: AgentRun, now: Date, open = false): Line {
    if (isActive(run)) return workingLine(run);
    if (isPlanned(run)) return { about: 'plan', words: text.card.planReady };
    const pending = pendingProposals(run).length;
    if (pending > 0) return { about: `actions-${pending}`, words: text.card.actions(pending) };
    return endedLine(run, now, open);
}

export type PillState =
    | { kind: 'idle' }
    | { kind: 'working'; words: string; progress: Progress }
    | { kind: 'waiting'; words: string; count: number }
    | { kind: 'ready' | 'failed'; words: string };

/** The longest thing the pill says; beyond it only the agent is named. */
const PILL_LIMIT = 26;

function pillWork(run: AgentRun): string {
    if (run.stalled) return text.pill.stalled;
    const steps = runningSteps(run);
    if (steps.length === 0) return betweenSteps(run);
    if (steps.length > 1) return text.card.several(steps.length);
    const [{ agentLabel }] = steps;
    const words = text.pill.step(agentLabel);
    return words.length <= PILL_LIMIT ? words : `${agentLabel.slice(0, PILL_LIMIT - 1)}…`;
}

function workingPill(running: AgentRun[]): PillState {
    const progress = running
        .map(progressOf)
        .reduce((sum, { done, all }) => ({ done: sum.done + done, all: sum.all + all }), { done: 0, all: 0 });
    const words = running.length === 1 ? pillWork(running[0]) : text.pill.several(running.length);
    return { kind: 'working', words, progress };
}

/** What the whole assistant is doing, the most pressing first: a person waited for, work, news. */
export function pillState(runs: AgentRun[], unread: { failed: boolean } | null): PillState {
    const waiting = runs.filter((run) => groupOf(run) === 'waiting').length;
    if (waiting > 0) return { kind: 'waiting', words: text.pill.waiting(waiting), count: waiting };
    const running = runs.filter(isActive);
    if (running.length > 0) return workingPill(running);
    if (unread)
        return unread.failed ? { kind: 'failed', words: text.pill.failed } : { kind: 'ready', words: text.pill.ready };
    return { kind: 'idle' };
}
