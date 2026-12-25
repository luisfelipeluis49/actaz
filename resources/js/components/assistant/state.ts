/** Everything the shell knows about the assistant, and what it remembers between visits. */
import type { AiOff } from '../../i18n/ai-off';
import { assistantText as text } from '../../i18n/assistente';
import { keepSame } from './merge';
import { groupOf, isActive, isDraft, isPlanned, titleOf } from './runFacts';
import type { AgentPanel, AgentRun, AgentTypeOption, AskContext, PlanStepItem } from './types';

/** A step of a plan being edited. Its key follows it through moves, the approval and the run itself. */
export type DraftStep = PlanStepItem & { key: string };

export type PlanDraft = {
    /** The server's revision these steps started from. */
    revision: number;
    steps: DraftStep[];
    changed: boolean;
};

export type ComposerDraft = { text: string; mode: string; files: File[]; error: string | null };

export const EMPTY_DRAFT: ComposerDraft = { text: '', mode: 'automatico', files: [], error: null };

/** What a page says about itself, over what its address and props already tell. */
export type ScreenHint = AskContext & { suggestions?: string[] };

/** Why there is nothing to show: no answer yet, no connection, or no session. */
export type Trouble = 'offline' | 'expired' | 'denied';

export type AssistantState = {
    loaded: boolean;
    trouble: Trouble | null;
    aiEnabled: boolean | null;
    /** Why it is off, once the server has said. */
    aiOff: AiOff | null;
    agentTypes: AgentTypeOption[];
    /** Newest first; requests still on their way come before all. */
    runs: AgentRun[];
    open: boolean;
    /** Counts the requests to put the cursor in the composer. */
    calls: number;
    /** A task that ended while nobody was looking. */
    unread: { id: number; failed: boolean } | null;
    /** The task that ended last: the only finished card that starts unfolded. */
    spotlight: number | null;
    /** Tasks this window started or approved: they stay unfolded while they work. */
    own: number[];
    /** Cards the person folded or unfolded, by place and run. */
    choices: Record<string, boolean>;
    /** The row a run took over from its draft, so the card on screen stays the same one. */
    rows: Record<number, string>;
    plans: Record<number, PlanDraft>;
    draft: ComposerDraft;
    hint: ScreenHint | null;
    /** The screen whose context the person removed from the composer. */
    withoutContext: string | null;
    news: { id: number; words: string } | null;
};

const STORAGE_KEY = 'actaz:assistant';

type Remembered = { open: boolean; ai: boolean | null };

function remembered(): Remembered {
    try {
        const saved = JSON.parse(window.localStorage.getItem(STORAGE_KEY) ?? '{}') as Partial<Remembered>;
        return { open: saved.open === true, ai: typeof saved.ai === 'boolean' ? saved.ai : null };
    } catch {
        return { open: false, ai: null };
    }
}

export function remember({ open, aiEnabled }: AssistantState): void {
    try {
        window.localStorage.setItem(STORAGE_KEY, JSON.stringify({ open, ai: aiEnabled }));
    } catch {
        /* storage unavailable: the choice lasts for this visit only */
    }
}

export function initialState(): AssistantState {
    const { open, ai } = remembered();
    return {
        loaded: false,
        trouble: null,
        aiEnabled: ai,
        aiOff: null,
        agentTypes: [],
        runs: [],
        open,
        calls: 0,
        unread: null,
        spotlight: null,
        own: [],
        choices: {},
        rows: {},
        plans: {},
        draft: EMPTY_DRAFT,
        hint: null,
        withoutContext: null,
        news: null,
    };
}

/** What a change of status means to someone who is not looking at the card. */
function newsOf(run: AgentRun): string | null {
    const title = titleOf(run);
    if (run.status === 'aguardando_aprovacao') return text.news.plan(title);
    if (run.status === 'completed' || run.status === 'partial') return text.news.done(title);
    return run.status === 'failed' ? text.news.failed(title) : null;
}

/** The consequences of one run going from `before` to `after`, both seen by this window. */
function turnOf(state: AssistantState, before: AgentRun, after: AgentRun, watched: boolean): Partial<AssistantState> {
    const change: Partial<AssistantState> = {};
    const ended = groupOf(before) !== 'finished' && groupOf(after) === 'finished';
    /* A plan that was turned down has nothing to show: its card folds. */
    if (ended && !(isPlanned(before) && after.status === 'cancelled')) change.spotlight = after.id;
    if (before.status === after.status) return change;
    if (ended && isActive(before) && after.status !== 'cancelled' && !watched) {
        change.unread = { id: after.id, failed: after.status === 'failed' };
    }
    const words = newsOf(after);
    if (words) change.news = { id: (state.news?.id ?? 0) + 1, words };
    return change;
}

/** Newest first. Drafts count down from -1, so the latest one leads. */
function inOrder(runs: AgentRun[]): AgentRun[] {
    const place = (run: AgentRun) => (isDraft(run) ? 1e15 - run.id : run.id);
    return [...runs].sort((a, b) => place(b) - place(a));
}

function withRuns(state: AssistantState, incoming: AgentRun[], watched: boolean, runs: AgentRun[]) {
    let change: Partial<AssistantState> = {};
    for (const run of incoming) {
        const before = state.runs.find((known) => known.id === run.id);
        if (before) change = { ...change, ...turnOf({ ...state, ...change }, before, run, watched) };
    }
    return { ...change, runs: keepSame(state.runs, inOrder(runs)) };
}

/** One run as it is now: takes the place of the one known, or joins the list. */
export function withRun(state: AssistantState, run: AgentRun, watched: boolean): Partial<AssistantState> {
    return withRuns(state, [run], watched, [run, ...state.runs.filter((known) => known.id !== run.id)]);
}

/** The whole panel as the server sees it, plus the drafts it does not know yet. */
export function withPanel(state: AssistantState, panel: AgentPanel, watched: boolean): Partial<AssistantState> {
    const drafts = state.runs.filter(isDraft);
    return {
        ...withRuns(state, panel.runs, watched, [...drafts, ...panel.runs]),
        loaded: true,
        trouble: null,
        aiEnabled: panel.ai_enabled,
        aiOff: keepSame(state.aiOff, panel.ai_off ?? null),
        agentTypes: keepSame(state.agentTypes, panel.agent_types),
    };
}
