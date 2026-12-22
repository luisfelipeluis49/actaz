/** A request that has a card before the server answers: same card, same data shape, no address yet. */
import type { AgentRun, AskContext } from './types';

let last = 0;

export function draftRun(prompt: string, context?: AskContext | null): AgentRun {
    last -= 1;
    return {
        id: last,
        session_id: 0,
        /* The server names a session the same way. */
        session_title: Array.from(prompt).slice(0, 80).join(''),
        prompt,
        status: 'queued',
        plan_revision: 0,
        plan: [],
        subtasks: [],
        proposals: [],
        answer: null,
        citations: [],
        has_uncited_claims: false,
        error_code: null,
        tokens_used: 0,
        token_budget: 0,
        created_at: new Date().toISOString(),
        started_at: null,
        finished_at: null,
        stalled: false,
        can_stop: false,
        case: context?.case ?? null,
        contact: context?.contact ?? null,
    };
}
