import type { WorkflowRunFields } from './WorkflowRunBadge';

export function payloadText(value: unknown, fallback = '—'): string {
    if (typeof value === 'string') {
        return value;
    }
    if (typeof value === 'number' || typeof value === 'boolean') {
        return String(value);
    }
    return fallback;
}

export interface CitationItem {
    ref_key: string;
    kind: string;
    id: number;
    label: string;
    href: string;
    /** Official-source provenance, sent for STF/STJ authorities (#215) and federal legislation (#216). */
    source_url?: string;
    retrieved_at?: string;
    validity_status?:
        | 'vigente'
        | 'cancelada'
        | 'superada'
        | 'revogada'
        | 'parcialmente_revogada'
        | 'nao_verificada'
        | (string & {});
    validity_checked_at?: string | null;
    validity_warning?: string | null;
}

export interface SubtaskItem {
    id: number;
    agent_type: string;
    agent_label: string;
    status: 'queued' | 'running' | 'done' | 'failed';
    objective: string;
    output: string | null;
    error_message: string | null;
    steps_used: number;
    tokens_used: number;
}

export interface PlanStepItem {
    agent_type: string;
    agent_label?: string;
    objective: string;
}

/** Deterministic pt-BR editorial checklist rules (#219); advisory hints only. */
export type DraftLintRuleId =
    | 'chatbot_residue'
    | 'filler_disclaimer'
    | 'decorative_markdown'
    | 'forced_triad'
    | 'repeated_reexplaining';

export interface DraftLintHint {
    rule_id: DraftLintRuleId | (string & {});
    rule_label: string;
    explanation: string;
    start: number;
    end: number;
    line: number;
    excerpt: string;
}

export interface ProposalItem {
    id: number;
    agent_type: string;
    agent_label: string;
    kind: string;
    status: 'pending' | 'approved' | 'rejected';
    title: string;
    legal_case_id: number | null;
    payload: Record<string, unknown>;
    draft_lint_hints?: DraftLintHint[];
    executed_record_type: string | null;
    executed_record_id: number | null;
    created_at: string;
    decided_at: string | null;
}

export interface AttachmentItem {
    id: number;
    vault_document_id: number;
    mime_type: string;
    size_bytes: number;
}

export interface RunItem extends WorkflowRunFields {
    id: number;
    status: 'queued' | 'aguardando_aprovacao' | 'running' | 'completed' | 'partial' | 'failed' | 'cancelled';
    prompt: string;
    plan_revision: number;
    plan: PlanStepItem[];
    proposals: ProposalItem[];
    answer: string | null;
    draft_lint_hints?: DraftLintHint[];
    citations: CitationItem[];
    has_uncited_claims: boolean;
    fabricated_citations?: string[];
    error_code: string | null;
    tokens_used: number;
    token_budget: number;
    created_at: string;
    finished_at: string | null;
    subtasks: SubtaskItem[];
    attachments?: AttachmentItem[];
}

export interface AgentTypeOption {
    value: string;
    label: string;
}
