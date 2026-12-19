import { Link } from '@inertiajs/react';

import {
    WORKFLOW_STATUSES,
    workflowStatusLabels,
    workflowStepHints,
    type WorkflowStatus,
} from '../../../i18n/deadlineWorkflow';
import { Badge, Card, cn } from '../../ui';
import { CalculationDetails, type Calculation, formatPlainDateBR } from '../CalculationTrail';
import { KIND_LABEL } from '../DeadlinesTable';
import { linkClass, SectionCard } from '../surface';
import WorkflowStatusBadge from '../WorkflowStatusBadge';

export interface DeadlineDetail {
    id: number;
    title: string;
    kind: string;
    substantive_nature: 'judicial' | 'extrajudicial' | null;
    legal_case_id: number;
    case_title: string;
    case_number: string | null;
    assignee_id: number | null;
    assignee_name: string | null;
    soft_deadline: string;
    fatal_deadline: string;
    workflow_status: WorkflowStatus;
    /** #91: set when a lawyer cancelled the deadline after a publication review; it is then closed. */
    cancelled_on: string | null;
    calculation: Calculation | null;
}

const NATURE_LABEL: Record<string, string> = {
    judicial: 'judicial (ajuizamento)',
    extrajudicial: 'extrajudicial',
};

function SummaryHeading({ deadline }: { deadline: DeadlineDetail }) {
    return (
        <div className="flex flex-wrap items-start justify-between gap-4">
            <div>
                <h2 id="deadline-title" className="font-serif text-2xl text-foreground">
                    {deadline.title}
                </h2>
                <p className="text-sm text-foreground-muted">
                    {KIND_LABEL[deadline.kind] ?? deadline.kind}
                    {deadline.substantive_nature && ` — ${NATURE_LABEL[deadline.substantive_nature]}`}
                </p>
                <p className="mt-2 text-sm">
                    <Link href={`/erp/juridico/cases/${deadline.legal_case_id}`} className={linkClass}>
                        {deadline.case_number ?? deadline.case_title}
                    </Link>
                    {deadline.case_number && <span className="text-foreground-muted"> — {deadline.case_title}</span>}
                </p>
            </div>
            {deadline.cancelled_on ? (
                <Badge tone="neutral">Cancelado</Badge>
            ) : (
                <WorkflowStatusBadge status={deadline.workflow_status} />
            )}
        </div>
    );
}

/** Title, case, fatal/soft dates, assignee and the calculation trail. */
export function DeadlineSummary({ deadline }: { deadline: DeadlineDetail }) {
    return (
        <Card as="section" aria-labelledby="deadline-title" className="mb-6 p-6">
            <SummaryHeading deadline={deadline} />
            <dl className="mt-4 grid gap-4 text-sm sm:grid-cols-3">
                <div>
                    <dt className="text-foreground-muted">Prazo fatal</dt>
                    <dd className="font-semibold tabular-nums">{formatPlainDateBR(deadline.fatal_deadline)}</dd>
                </div>
                <div>
                    <dt className="text-foreground-muted">Prazo interno</dt>
                    <dd className="tabular-nums">{formatPlainDateBR(deadline.soft_deadline)}</dd>
                </div>
                <div>
                    <dt className="text-foreground-muted">Responsável</dt>
                    <dd>{deadline.assignee_name ?? 'Sem responsável'}</dd>
                </div>
            </dl>
            {deadline.calculation && <CalculationDetails calculation={deadline.calculation} className="mt-4" />}
        </Card>
    );
}

function stepClass(done: boolean, active: boolean) {
    if (active) return 'border-primary bg-info-subtle font-semibold text-info-emphasis';
    if (done) return 'border-success bg-success-subtle text-success-emphasis';
    return 'border-border text-foreground-muted';
}

/** The five workflow steps, with the current one marked `aria-current="step"`. */
export function WorkflowSteps({ deadline }: { deadline: DeadlineDetail }) {
    const current = WORKFLOW_STATUSES.indexOf(deadline.workflow_status);
    return (
        <SectionCard id="steps-title" title="Etapas" className="mb-6">
            <ol className="grid gap-3 sm:grid-cols-5">
                {WORKFLOW_STATUSES.map((status, index) => {
                    const done = index < current;
                    const active = index === current;
                    return (
                        <li
                            key={status}
                            aria-current={active ? 'step' : undefined}
                            className={cn('rounded-control border px-3 py-2 text-sm', stepClass(done, active))}
                        >
                            <span className="sr-only">
                                {done ? 'Etapa concluída: ' : active ? 'Etapa atual: ' : 'Próxima etapa: '}
                            </span>
                            {index + 1}. {workflowStatusLabels[status]}
                        </li>
                    );
                })}
            </ol>
            <p className="mt-3 text-sm text-foreground-muted">
                {deadline.cancelled_on
                    ? `Prazo cancelado em ${formatPlainDateBR(deadline.cancelled_on)}, após a revisão da publicação de origem. Não admite mais andamento.`
                    : workflowStepHints[deadline.workflow_status]}
            </p>
        </SectionCard>
    );
}
