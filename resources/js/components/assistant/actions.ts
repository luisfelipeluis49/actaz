/** What the person can ask of the assistant. The functions never change, so they can be passed around. */
import { assistantText as text } from '../../i18n/assistente';
import { type Desk, follow, type Outcome, refresh, reread } from './desk';
import { draftRun } from './drafts';
import type { Origin } from './flights';
import { PANEL_ID } from './places';
import { contextOf } from './screen';
import {
    type AssistantState,
    type ComposerDraft,
    EMPTY_DRAFT,
    type PlanDraft,
    remember,
    type ScreenHint,
} from './state';
import type { AgentRun, AskInput, Decision } from './types';

export type AskOptions = Omit<AskInput, 'prompt'> & {
    /** What was pressed: the new card grows out of it. */
    origin?: Origin;
};

/** The last tasks this window started; older ones follow the rule for everyone's cards. */
const own = (state: AssistantState, id: number) => [...state.own.filter((known) => known !== id), id].slice(-20);

/** Sends from a composer: its text becomes the card only once the server has taken it. */
async function send(desk: Desk, prompt: string, options: AskOptions, session?: number): Promise<Outcome> {
    const { api, change, flights } = desk;
    const input = { prompt, ...options };
    const result = await change(
        async () => {
            const answer = await (session === undefined ? api.ask(input) : api.followUp(session, input));
            flights.leave(String(answer.run.id), options.origin);
            return answer;
        },
        (state, run) => ({
            own: own(state, run.id),
            draft: state.draft.text.trim() === prompt ? { ...EMPTY_DRAFT, mode: state.draft.mode } : state.draft,
        }),
    );
    /* No answer in time does not mean it was not taken. */
    if (!result.ok && result.status === 0) void refresh(desk);
    return result;
}

/** The same request once more. The server starts a workflow only in a conversation of its own. */
function retry(desk: Desk, run: AgentRun, origin: Origin): Promise<Outcome> {
    const options = { routingMode: run.routing_mode ?? undefined, origin };
    if (!run.workflow_key) return send(desk, run.prompt.trim(), options, run.session_id);
    return send(desk, run.prompt.trim(), { ...options, workflowKey: run.workflow_key, context: contextOf(run) });
}

const withoutDraft = (state: AssistantState, draft: AgentRun) => state.runs.filter((run) => run.id !== draft.id);

/** Sends from anywhere else: the pressed control becomes a card at once, and the server fills it in. */
async function handOff(desk: Desk, prompt: string, options: AskOptions): Promise<Outcome> {
    const { api, change, store, flights } = desk;
    const context = options.context === undefined ? desk.context() : options.context;
    const draft = draftRun(prompt, context);
    flights.leave(String(draft.id), options.origin);
    store.set((state) => ({
        runs: [draft, ...state.runs],
        own: own(state, draft.id),
        open: state.open || !desk.onOwnPage(),
        unread: null,
    }));
    remember(store.get());
    const answer = async () => {
        try {
            return await api.ask({ prompt, ...options, context });
        } finally {
            await flights.landed(String(draft.id));
        }
    };
    const result = await change(answer, (state, run) => ({
        runs: withoutDraft(state, draft),
        own: own(state, run.id),
        rows: { ...state.rows, [run.id]: String(draft.id) },
    }));
    if (!result.ok) {
        const kept = { ...EMPTY_DRAFT, text: prompt, error: result.message };
        store.set((state) => ({ runs: withoutDraft(state, draft), draft: kept, calls: state.calls + 1 }));
    }
    return result;
}

/** A plan that someone else changed meanwhile: shows the current one and says so. */
async function withCurrentPlan(desk: Desk, run: AgentRun, outcome: Outcome): Promise<Outcome> {
    if (outcome.ok || outcome.status !== 422) return outcome;
    const current = await reread(desk, run.id);
    const moved = current && (current.plan_revision !== run.plan_revision || current.status !== run.status);
    return moved ? { ...outcome, message: text.plan.stale } : outcome;
}

/** Saves the steps when they were edited, then approves with the revision the server gave back. */
async function approve(desk: Desk, run: AgentRun, plan?: PlanDraft): Promise<Outcome> {
    const { api, change } = desk;
    let current = run;
    if (plan?.changed) {
        const saved = await change(() => api.savePlan(run, plan.steps));
        if (!saved.ok) return withCurrentPlan(desk, run, saved);
        current = saved.run;
    }
    const outcome = await change(
        () => api.approvePlan(current),
        (state) => ({ own: own(state, run.id) }),
    );
    return withCurrentPlan(desk, current, outcome);
}

/** Someone may have decided in another window: what the server has now settles it. */
async function decide(desk: Desk, run: AgentRun, proposal: number, decision: Decision): Promise<Outcome> {
    const outcome = await desk.change(() => desk.api.decide(run, proposal, decision));
    if (!outcome.ok && [404, 409, 422].includes(outcome.status)) await reread(desk, run.id);
    return outcome;
}

async function stop(desk: Desk, run: AgentRun): Promise<Outcome> {
    const outcome = await desk.change(() => desk.api.stop(run));
    if (!outcome.ok && outcome.status === 422) await reread(desk, run.id);
    return outcome;
}

type OpenOptions = {
    /** Put the cursor in the composer. */
    focus?: boolean;
    /** What was pressed, when it is not the pill: the panel grows out of it. */
    origin?: Origin;
};

/** The screen's own controls: nothing here talks to the server. */
function createViewActions({ store, flights, onOwnPage }: Desk) {
    const setOpen = (open: boolean) => {
        store.set(open ? { open, unread: null } : { open });
        remember(store.get());
    };
    return {
        /** On the Assistente pages, which have a composer of their own, only the cursor goes there. */
        openPanel: ({ focus = true, origin }: OpenOptions = {}) => {
            if (focus) store.set((state) => ({ calls: state.calls + 1 }));
            if (onOwnPage() || store.get().open) return;
            flights.leave(PANEL_ID, origin);
            setOpen(true);
        },
        closePanel: () => setOpen(false),
        choose: (card: string, open: boolean) =>
            store.set((state) => ({ choices: { ...state.choices, [card]: open } })),
        editPlan: (run: number, plan: PlanDraft) => store.set((state) => ({ plans: { ...state.plans, [run]: plan } })),
        write: (draft: Partial<ComposerDraft>) => store.set((state) => ({ draft: { ...state.draft, ...draft } })),
        hint: (hint: ScreenHint | null) => store.set({ hint }),
        dropContext: (screen: string) => store.set({ withoutContext: screen }),
    };
}

export type AssistantActions = ReturnType<typeof createActions>;

export function createActions(desk: Desk) {
    const { api, change } = desk;
    return {
        ...createViewActions(desk),
        refresh: () => refresh(desk),
        follow: () => follow(desk),
        /** From a button, a page or the command menu. Opens the panel. */
        ask: (prompt: string, options: AskOptions = {}) => handOff(desk, prompt.trim(), options),
        /** From a composer, which shows its own spinner and refusal. */
        send: (prompt: string, options: AskOptions = {}) => send(desk, prompt.trim(), options),
        /** Another task about the case or contact of an earlier one. */
        followUp: (session: number, prompt: string, options: AskOptions = {}) =>
            send(desk, prompt.trim(), options, session),
        retry: (run: AgentRun, origin: Origin) => retry(desk, run, origin),
        approvePlan: (run: AgentRun, plan?: PlanDraft) => approve(desk, run, plan),
        savePlan: async (run: AgentRun, plan: PlanDraft) =>
            withCurrentPlan(desk, run, await change(() => api.savePlan(run, plan.steps))),
        cancelPlan: async (run: AgentRun) => withCurrentPlan(desk, run, await change(() => api.cancelPlan(run))),
        stop: (run: AgentRun) => stop(desk, run),
        decide: (run: AgentRun, proposal: number, decision: Decision) => decide(desk, run, proposal, decision),
    };
}
