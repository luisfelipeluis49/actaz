import { legalWorkflowsText as text } from '../../i18n/legalWorkflows';
import { Badge } from '../ui';

/** Workflow metadata carried on session and audit runs (#218). */
export interface WorkflowRunFields {
    workflow_key?: string | null;
    workflow_label?: string | null;
    prompt_version?: string | null;
    draft_disclaimer?: string | null;
}

/** Workflow label, prompt version and the attorney-review draft banner; nothing for free-form runs. */
export function WorkflowRunBadge({ run }: { run: WorkflowRunFields }) {
    if (!run.workflow_key) {
        return null;
    }
    const disclaimer = run.draft_disclaimer?.trim() ?? '';
    return (
        <div className="space-y-2" data-workflow-run>
            <div className="flex flex-wrap items-center gap-1.5">
                <Badge tone="info" data-workflow-run-label>
                    {text.workflowBadgeLabel}: {run.workflow_label || run.workflow_key}
                </Badge>
                {run.prompt_version && (
                    <Badge data-workflow-run-version>
                        {text.versionPrefix}
                        {run.prompt_version}
                    </Badge>
                )}
            </div>
            {disclaimer !== '' && (
                <p
                    role="note"
                    data-workflow-run-disclaimer
                    className="rounded-control border border-warning/40 bg-warning-subtle px-3 py-2 text-xs text-warning-emphasis"
                >
                    <span className="font-semibold">{text.draftNoticeLabel}: </span>
                    {disclaimer}
                </p>
            )}
        </div>
    );
}
