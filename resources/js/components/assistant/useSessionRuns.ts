import { useMemo } from 'react';

import { useAssistantState } from './context';
import type { AgentRun } from './types';

/**
 * The tasks of one conversation, newest first: those the page came with, as the shell knows them now,
 * and those asked for since. The shell already follows whatever is running, so the page does not.
 */
export function useSessionRuns(session: number, sent: AgentRun[]): AgentRun[] {
    const known = useAssistantState((state) => state.runs);
    return useMemo(() => {
        const current = known.filter((run) => run.session_id === session);
        const ids = new Set(current.map((run) => run.id));
        return [...current, ...sent.filter((run) => !ids.has(run.id))].sort((a, b) => b.id - a.id);
    }, [known, session, sent]);
}
