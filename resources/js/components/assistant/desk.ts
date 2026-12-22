/** How the store takes in what the server says: changes one by one, reads only when they are current. */
import { assistantText as text } from '../../i18n/assistente';
import { type AssistantApi, assistantApi, RequestError } from './api';
import { createFlights, type Flights } from './flights';
import { isActive, isDraft } from './runFacts';
import { type AssistantState, initialState, remember, type Trouble, withPanel, withRun } from './state';
import { createStore, type Store } from './store';
import type { AgentRun, AskContext } from './types';

/** How a request ended. It never rejects: a refusal is something to show, not an exception. */
export type Outcome =
    | { ok: true; run: AgentRun }
    /** `field` is what the server refused, when it was one part of the request. */
    | { ok: false; status: number; message: string; field?: string };

/** Puts more than the run itself into the store in the same step, so nothing is drawn in between. */
type Prepare = (state: AssistantState, run: AgentRun) => Partial<AssistantState>;

/** What the shell knows and the store does not: where the person is. */
export type Surroundings = {
    /** Whether the person has the cards in front of them. */
    watched: () => boolean;
    /** The Assistente pages show the cards themselves, so the panel stays closed there. */
    onOwnPage: () => boolean;
    /** The case or contact on screen, unless the person removed it from the composer. */
    context: () => AskContext | null;
};

export type Desk = Surroundings & {
    api: AssistantApi;
    store: Store<AssistantState>;
    flights: Flights;
    /** Runs a request that changes data and takes in the run it answers with. */
    change: (request: () => Promise<{ run: AgentRun }>, prepare?: Prepare) => Promise<Outcome>;
    /** Reads while nothing is being changed: an answer from before a change would undo it on screen. */
    read: <T>(request: () => Promise<T>, apply: (data: T) => void) => Promise<void>;
};

const STATUS_WORDS: Record<number, string> = {
    0: text.errors.offline,
    401: text.errors.expired,
    403: text.errors.denied,
    404: text.errors.gone,
    409: text.errors.decided,
    413: text.errors.tooLarge,
    419: text.errors.expired,
};

/** The words for a refusal: the server's own for a field, ours for everything else. */
function wordsFor(error: RequestError): string {
    const field = Object.values(error.errors)[0]?.[0];
    const general = error.status === 422 ? error.message : '';
    return field || general || STATUS_WORDS[error.status] || text.errors.other;
}

/** The status of a refusal; anything else is a mistake of ours and must surface. */
function statusOf(error: unknown): number {
    if (error instanceof RequestError) return error.status;
    throw error;
}

function outcomeOf(error: unknown): Outcome {
    const status = statusOf(error);
    const refusal = error as RequestError;
    return { ok: false, status, message: wordsFor(refusal), field: Object.keys(refusal.errors)[0] };
}

function troubleOf(status: number): Trouble {
    if (status === 401 || status === 419) return 'expired';
    return status === 403 || status === 404 ? 'denied' : 'offline';
}

/** How often a read is repeated because a change overtook it. */
const READ_AGAIN = 3;

export function createDesk(surroundings: Surroundings, api: AssistantApi = assistantApi): Desk {
    const store = createStore(initialState());
    const inFlight = new Set<Promise<unknown>>();
    let changes = 0;
    const take = (run: AgentRun, prepare: Prepare = () => ({})) =>
        store.set((state) => {
            const prepared = prepare(state, run);
            return { ...prepared, ...withRun({ ...state, ...prepared }, run, surroundings.watched()) };
        });
    const change: Desk['change'] = async (request, prepare) => {
        changes += 1;
        const answer = request();
        inFlight.add(answer);
        try {
            const { run } = await answer;
            take(run, prepare);
            return { ok: true, run };
        } catch (error) {
            return outcomeOf(error);
        } finally {
            inFlight.delete(answer);
        }
    };
    const read: Desk['read'] = async (request, apply) => {
        for (let turn = 0; turn < READ_AGAIN; turn += 1) {
            await Promise.allSettled(inFlight);
            const before = changes;
            const data = await request();
            if (before === changes) return apply(data);
        }
    };
    return { ...surroundings, api, store, flights: createFlights(), change, read };
}

/** Loads the panel. A lost connection keeps what is on screen. */
export async function refresh({ api, store, read, watched }: Desk): Promise<void> {
    try {
        await read(api.panel, (panel) => store.set((state) => withPanel(state, panel, watched())));
        remember(store.get());
    } catch (error) {
        store.set({ trouble: troubleOf(statusOf(error)) });
    }
}

function takeAll({ store, watched }: Desk, runs: AgentRun[]) {
    store.set((state) =>
        runs.reduce<Partial<AssistantState>>(
            (change, run) => ({ ...change, ...withRun({ ...state, ...change }, run, watched()) }),
            {},
        ),
    );
}

/** Reads one run again, because it changed elsewhere. Returns it as it is now, if it still exists. */
export async function reread(desk: Desk, id: number): Promise<AgentRun | null> {
    try {
        await desk.read(
            () => desk.api.run(id),
            (run) => takeAll(desk, [run]),
        );
    } catch (error) {
        statusOf(error);
    }
    return desk.store.get().runs.find((run) => run.id === id) ?? null;
}

/** Asks only about the tasks that are running. A lost answer is asked for again at the next beat. */
export async function follow(desk: Desk): Promise<void> {
    const active = desk.store.get().runs.filter((run) => isActive(run) && !isDraft(run));
    try {
        await desk.read(
            () => Promise.all(active.map((run) => desk.api.run(run.id))),
            (runs) => takeAll(desk, runs),
        );
    } catch (error) {
        const status = statusOf(error);
        if (status === 404) return refresh(desk);
        if (status > 0 && status < 500) desk.store.set({ trouble: troubleOf(status) });
    }
}
