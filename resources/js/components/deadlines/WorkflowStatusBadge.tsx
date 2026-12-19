import { workflowStatusLabels, type WorkflowStatus } from '../../i18n/deadlineWorkflow';
import { Badge, type BadgeTone } from '../ui';

/** Design-system tone per workflow step; the label carries the meaning. */
const STATUS_TONE: Record<WorkflowStatus, BadgeTone> = {
    triage: 'warning',
    assigned: 'info',
    in_progress: 'gold',
    filed: 'neutral',
    completed: 'success',
};

export default function WorkflowStatusBadge({ status }: { status: WorkflowStatus }) {
    return <Badge tone={STATUS_TONE[status]}>{workflowStatusLabels[status]}</Badge>;
}
