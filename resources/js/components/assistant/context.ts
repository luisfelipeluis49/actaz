import { usePage } from '@inertiajs/react';
import { createContext, useContext, useEffect, useMemo, useSyncExternalStore } from 'react';

import { currentPathOf } from '../../layouts/erp/NavList';
import { type AssistantLink, noLink } from './link';
import { contextOf, isOwnPage, type Screen, screenOf, type ScreenProps } from './screen';
import type { AssistantState, ScreenHint } from './state';
import type { AskContext } from './types';

export const AssistantContext = createContext<AssistantLink | null>(null);

export function useLink(): AssistantLink {
    return useContext(AssistantContext) ?? noLink();
}

/** One value of the store. `select` must return something the store holds, not a new object. */
export function useAssistantState<T>(select: (state: AssistantState) => T): T {
    const { store } = useLink();
    const read = () => select(store.get());
    return useSyncExternalStore(store.subscribe, read, read);
}

export const useActions = () => useLink().actions;

/** Whether the page behind is one of the Assistente pages, which show the cards themselves. */
export const useOnOwnPage = () => isOwnPage(currentPathOf(usePage().url));

/** The screen behind the assistant, and what a question asked from it is about. */
export function useScreen(): Screen & { context: AskContext | null } {
    const { url, props } = usePage<ScreenProps>();
    const hint = useAssistantState((state) => state.hint);
    const withoutContext = useAssistantState((state) => state.withoutContext);
    const path = currentPathOf(url);
    return useMemo(() => {
        const screen = screenOf(path, props, hint);
        return { ...screen, context: withoutContext === path ? null : contextOf(screen) };
    }, [path, props, hint, withoutContext]);
}

/**
 * Lets a page say what it is about when its address does not: the composer then offers this case or
 * contact as context and these three suggestions. Call it from the page component.
 */
export function useAssistantScreen(hint: ScreenHint): void {
    const { actions, available } = useLink();
    const said = JSON.stringify(hint);
    useEffect(() => {
        if (!available) return undefined;
        actions.hint(JSON.parse(said) as ScreenHint);
        return () => actions.hint(null);
    }, [actions, available, said]);
}

/**
 * The assistant for the rest of the app: its data and everything it can be asked to do. A task asked
 * for with an `origin` grows out of that element. `enabled` is false for users without the assistant
 * and while the firm has the AI switched off.
 */
export function useAssistant() {
    const { store, actions, available } = useLink();
    const state = useSyncExternalStore(store.subscribe, store.get, store.get);
    return { ...state, ...actions, available, enabled: available && state.aiEnabled === true };
}
