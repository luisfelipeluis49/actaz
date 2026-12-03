import { workflowStatusBadge, workflowStatusLabels, type WorkflowStatus } from '../../i18n/deadlineWorkflow';

export default function WorkflowStatusBadge({ status }: { status: WorkflowStatus }) {
    return (
        <span className={`inline-flex rounded-full px-2.5 py-0.5 text-xs font-medium ${workflowStatusBadge[status]}`}>
            {workflowStatusLabels[status]}
        </span>
    );
}
