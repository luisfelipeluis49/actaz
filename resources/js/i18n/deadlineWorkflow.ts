// pt-BR labels for the deadline work workflow (#29). Keys match `WorkflowStatus` in src/models/deadline_workflow.rs.

export type WorkflowStatus = 'triage' | 'assigned' | 'in_progress' | 'filed' | 'completed';

export const WORKFLOW_STATUSES: WorkflowStatus[] = ['triage', 'assigned', 'in_progress', 'filed', 'completed'];

export const workflowStatusLabels: Record<WorkflowStatus, string> = {
    triage: 'Em triagem',
    assigned: 'Atribuído',
    in_progress: 'Em andamento',
    filed: 'Protocolado',
    completed: 'Cumprido',
};

export const workflowStatusBadge: Record<WorkflowStatus, string> = {
    triage: 'bg-orange-100 text-orange-900',
    assigned: 'bg-sky-100 text-sky-900',
    in_progress: 'bg-indigo-100 text-indigo-900',
    filed: 'bg-violet-100 text-violet-900',
    completed: 'bg-emerald-100 text-emerald-900',
};

export const workflowStepHints: Record<WorkflowStatus, string> = {
    triage: 'Prazo criado sem responsável. Atribua um advogado.',
    assigned: 'O responsável ainda não iniciou o trabalho.',
    in_progress: 'Em elaboração. Ao protocolar, anexe o comprovante.',
    filed: 'Protocolado. Aguardando conferência por outra pessoa (dupla checagem).',
    completed: 'Conferido e cumprido.',
};

export const reviewStatusLabels: Record<string, string> = {
    approved: 'Conferido',
    returned: 'Devolvido',
};
