import type { CitationItem } from './session-types';
import type { WorkflowRunFields } from './WorkflowRunBadge';

export type { CitationItem };

export interface PlanStepAudit {
    agent_type: string;
    agent_label: string;
    objective: string | null;
}

export interface PlanRevisionAudit {
    id: number;
    revision: number;
    action: string;
    user_id: number;
    created_at: string;
}

export interface ProposalAudit {
    id: number;
    subtask_id: number;
    agent_type: string;
    kind: string;
    status: string;
    legal_case_id: number | null;
    decided_by_id: number | null;
    decided_at: string | null;
    executed_record_type: string | null;
    executed_record_id: number | null;
    created_at: string;
}

export interface LlmCallAudit {
    id: number;
    role: string;
    subtask_id: number | null;
    tier: string | null;
    requested_tier: string | null;
    routing_purpose: string | null;
    routing_reason_code: string | null;
    routing_capped: boolean;
    routing_degraded: boolean;
    routing_escalated: boolean;
    fallback_used: boolean;
    provider: string | null;
    model: string | null;
    finish_reason: string | null;
    input_tokens: number | null;
    output_tokens: number | null;
    thought_tokens: number | null;
    total_tokens: number | null;
    latency_ms: number | null;
    request_id: string | null;
    created_at: string;
}

export interface ToolCallAudit {
    id: number;
    subtask_id: number;
    tool_name: string;
    argument_ids: Record<string, unknown>;
    cited_refs: string[];
    touched_case_ids: number[];
    outcome: string;
    created_at: string;
}

export interface RunAuditView extends WorkflowRunFields {
    id: number;
    status: string;
    legal_case_id: number | null;
    prompt: string | null;
    plan: PlanStepAudit[];
    plan_unreadable: boolean;
    plan_auto_approved: boolean;
    plan_revisions: PlanRevisionAudit[];
    proposals: ProposalAudit[];
    llm_calls: LlmCallAudit[];
    tool_calls: ToolCallAudit[];
    answer: string | null;
    citations: CitationItem[];
    has_uncited_claims: boolean;
    fabricated_citations: string[];
    citation_verification_unavailable: boolean;
    error_code: string | null;
    token_budget: number;
    tokens_used: number;
    started_at: string | null;
    finished_at: string | null;
    created_at: string;
}
