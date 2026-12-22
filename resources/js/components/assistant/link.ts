/** Puts the assistant together: one store, its requests and what the person may do with it. */
import { type AssistantActions, createActions } from './actions';
import { type AssistantApi, assistantApi, RequestError } from './api';
import { createDesk, type Surroundings } from './desk';
import type { Flights } from './flights';
import type { AssistantState } from './state';
import type { Store } from './store';

/** The assistant of a shell. `available` is false for users without it: they see and ask nothing. */
export type AssistantLink = {
    available: boolean;
    store: Store<AssistantState>;
    actions: AssistantActions;
    flights: Flights;
    /** The last call for the cursor (`calls` of the state) that a composer has answered. */
    answered: { current: number };
};

/** Answers for people without the assistant, without asking the server. */
const deniedApi = Object.fromEntries(
    Object.keys(assistantApi).map((name) => [name, () => Promise.reject(new RequestError(403))]),
) as unknown as AssistantApi;

export function createLink(surroundings: Surroundings, available: boolean): AssistantLink {
    const desk = createDesk(surroundings, available ? assistantApi : deniedApi);
    if (!available) desk.store.set({ open: false, aiEnabled: false });
    return {
        available,
        store: desk.store,
        flights: desk.flights,
        actions: createActions(desk),
        answered: { current: 0 },
    };
}

let nowhere: AssistantLink | null = null;

/** Outside the shell (a page drawn on its own) there is no assistant either. */
export function noLink(): AssistantLink {
    nowhere ??= createLink({ watched: () => false, onOwnPage: () => false, context: () => null }, false);
    return nowhere;
}
