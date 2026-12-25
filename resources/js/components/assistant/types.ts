/** The assistant's data as the panel endpoints send it (#393, #394). */
import type { AiOff } from '../../i18n/ai-off';
import type { AgentTypeOption, PlanStepItem, ProposalItem, RunItem, SubtaskItem } from '../assistente/session-types';

export type { AgentTypeOption, PlanStepItem };

/** One finished tool call of a step. `title` is the tool's name in Portuguese, when the server sends it. */
export type ActivityItem = { id: number; tool: string; title?: string; outcome: string; at: string };

export type AgentSubtask = SubtaskItem & {
    started_at: string | null;
    finished_at: string | null;
    activity: ActivityItem[];
};

export type AgentProposal = ProposalItem & { executed_url: string | null };

export type LinkedCase = { id: number; label: string; is_sealed: boolean };
export type LinkedContact = { id: number; label: string };

export type AgentRun = Omit<RunItem, 'subtasks' | 'proposals'> & {
    session_id: number;
    session_title: string;
    case: LinkedCase | null;
    contact: LinkedContact | null;
    started_at: string | null;
    stalled: boolean;
    can_stop: boolean;
    /** Not in the contract yet; shown when it is there. */
    routing_mode?: string | null;
    /** What happened to its plan. A run that was cancelled here never started. */
    plan_revisions?: { action: string }[];
    subtasks: AgentSubtask[];
    proposals: AgentProposal[];
};

export type AgentPanel = {
    ai_enabled: boolean;
    ai_off?: AiOff | null;
    counts: { running: number; waiting: number };
    runs: AgentRun[];
    agent_types: AgentTypeOption[];
};

/** What a request is about: the case or the contact on the screen behind the assistant. */
export type AskContext = { case?: LinkedCase | null; contact?: LinkedContact | null };

export type AskInput = {
    prompt: string;
    context?: AskContext | null;
    routingMode?: string;
    workflowKey?: string;
    files?: File[];
};

export type Decision = 'aprovar' | 'rejeitar';
