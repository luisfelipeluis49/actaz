import { Link } from '@inertiajs/react';

import type { WorkflowStatus } from '../../i18n/deadlineWorkflow';
import { Badge, type BadgeTone, Table, TableBody, TableCell, TableHead, TableHeaderCell } from '../ui';
import { CalculationDetails, type Calculation, formatPlainDateBR } from './CalculationTrail';
import { PublicationReviewWarning, type PublicationReviewRow } from './PublicationReviews';
import { linkClass } from './surface';
import WorkflowStatusBadge from './WorkflowStatusBadge';

export type Urgency = 'overdue' | 'today' | 'upcoming' | 'later';

export interface DeadlineRow {
    id: number;
    title: string;
    kind: string;
    legal_case_id: number;
    case_title: string;
    case_number: string | null;
    assignee_name: string | null;
    soft_deadline: string;
    fatal_deadline: string;
    urgency: Urgency;
    calculation: Calculation | null;
    workflow_status: WorkflowStatus;
}

const URGENCY: Record<Urgency, { label: string; row: string; tone: BadgeTone }> = {
    overdue: { label: 'Vencido', row: 'bg-danger-subtle', tone: 'danger' },
    today: { label: 'Vence hoje', row: 'bg-warning-subtle', tone: 'warning' },
    upcoming: { label: 'Próximos 5 dias úteis', row: 'bg-surface hover:bg-surface-subtle', tone: 'gold' },
    later: { label: 'No prazo', row: 'bg-surface hover:bg-surface-subtle', tone: 'neutral' },
};

export const KIND_LABEL: Record<string, string> = {
    procedural: 'Processual',
    substantive: 'Material',
};

const COLUMNS = ['Prazo fatal', 'Prazo interno', 'Prazo', 'Processo', 'Responsável', 'Situação', 'Etapa'];

function publicationReviewFor(reviews: PublicationReviewRow[], deadlineId: number) {
    const review = reviews.find((r) => r.deadline_id === deadlineId);
    return { reviewId: review?.id, kind: review?.kind };
}

function DeadlineCells({ deadline, reviews }: { deadline: DeadlineRow; reviews: PublicationReviewRow[] }) {
    return (
        <>
            <TableCell>
                <Link href={`/erp/juridico/prazos/${deadline.id}`} className={linkClass}>
                    {deadline.title}
                </Link>
                <p className="text-xs text-foreground-muted">{KIND_LABEL[deadline.kind] ?? deadline.kind}</p>
                <PublicationReviewWarning {...publicationReviewFor(reviews, deadline.id)} />
                {deadline.calculation && <CalculationDetails calculation={deadline.calculation} />}
            </TableCell>
            <TableCell>
                <Link href={`/erp/juridico/cases/${deadline.legal_case_id}`} className={linkClass}>
                    {deadline.case_number ?? deadline.case_title}
                </Link>
                {deadline.case_number && <p className="text-xs text-foreground-muted">{deadline.case_title}</p>}
            </TableCell>
        </>
    );
}

function DeadlineRowView({ deadline, reviews }: { deadline: DeadlineRow; reviews: PublicationReviewRow[] }) {
    const urgency = URGENCY[deadline.urgency];
    return (
        <tr className={urgency.row}>
            <TableCell className="font-semibold tabular-nums">{formatPlainDateBR(deadline.fatal_deadline)}</TableCell>
            <TableCell className="tabular-nums text-foreground-muted">
                {formatPlainDateBR(deadline.soft_deadline)}
            </TableCell>
            <DeadlineCells deadline={deadline} reviews={reviews} />
            <TableCell>{deadline.assignee_name ?? '—'}</TableCell>
            <TableCell>
                <Badge tone={urgency.tone}>{urgency.label}</Badge>
            </TableCell>
            <TableCell>
                <WorkflowStatusBadge status={deadline.workflow_status} />
            </TableCell>
        </tr>
    );
}

/** Open deadlines ordered by fatal date; overdue and due-today rows are tinted (solid surfaces only). */
export function DeadlinesTable({ deadlines, reviews }: { deadlines: DeadlineRow[]; reviews: PublicationReviewRow[] }) {
    return (
        <Table caption="Prazos em aberto ordenados pelo prazo fatal" captionHidden>
            <TableHead>
                <tr>
                    {COLUMNS.map((column) => (
                        <TableHeaderCell key={column}>{column}</TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {deadlines.map((deadline) => (
                    <DeadlineRowView key={deadline.id} deadline={deadline} reviews={reviews} />
                ))}
            </TableBody>
        </Table>
    );
}
