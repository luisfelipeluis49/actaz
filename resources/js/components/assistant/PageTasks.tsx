import { useMemo } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { NavIcon } from '../../layouts/erp/NavIcons';
import { EmptyState } from '../ui';
import { useActions, useAssistantState, useLink, useScreen } from './context';
import { fillIn } from './fillIn';
import { mainComposer } from './places';
import { RunList } from './RunList';
import { SuggestionChips } from './Suggestions';
import { TroubleLine } from './TroubleLine';

/** Nothing asked yet: what it is for, and three ways to begin. */
function FirstTask({ asking }: { asking: boolean }) {
    const { suggestions } = useScreen();
    const { write, openPanel } = useActions();
    const begin = (words: string) => {
        write({ text: words, error: null });
        openPanel();
        fillIn(mainComposer()?.querySelector('textarea') ?? null);
    };
    return (
        <EmptyState
            icon={<NavIcon name="sparkles" className="size-5" />}
            title={text.panel.emptyTitle}
            action={
                asking && (
                    <SuggestionChips items={suggestions} onPick={begin} className="mt-1 flex-wrap justify-center" />
                )
            }
        >
            {text.panel.empty}
        </EmptyState>
    );
}

/** The person's tasks on the Assistente page: the cards of the panel, as wide as the page. */
export function PageTasks({ asking }: { asking: boolean }) {
    const loaded = useAssistantState((state) => state.loaded);
    const trouble = useAssistantState((state) => state.trouble);
    const runs = useAssistantState((state) => state.runs);
    return (
        <div data-assistant="tasks">
            {trouble && <TroubleLine />}
            {runs.length > 0 && <RunList runs={runs} place="page" />}
            {runs.length === 0 && loaded && <FirstTask asking={asking} />}
            {runs.length === 0 && !loaded && !trouble && (
                <p className="ax-late text-sm text-foreground-muted">{text.panel.loading}</p>
            )}
        </div>
    );
}

/**
 * The conversations that have no card on the page. Null until the cards are known: a row must not be
 * shown only to go away.
 */
export function useOlder<T extends { id: number }>(sessions: T[]): T[] | null {
    const { available } = useLink();
    const known = useAssistantState((state) => state.loaded || state.trouble !== null);
    const runs = useAssistantState((state) => state.runs);
    return useMemo(() => {
        if (available && !known) return null;
        const shown = new Set(runs.map((run) => run.session_id));
        return sessions.filter(({ id }) => !shown.has(id));
    }, [available, known, runs, sessions]);
}
