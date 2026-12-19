import { Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '@/components/ui';

import {
    activityLabels,
    caseFieldLabels,
    caseStatusLabels,
    deadlineKindLabels,
    formatIsoDateBR,
    formatTimestampBR,
    labelFor,
    taskStatusLabels,
} from '../../../i18n/cases';
import { PublicationReviewWarning } from '../../deadlines/PublicationReviews';
import { Section } from './DossierParts';

export interface DeadlineRow {
    id: number;
    title: string;
    kind: string;
    soft_deadline: string;
    fatal_deadline: string;
    completed_at: string | null;
    cancelled_at: string | null;
    publication_review_id: number | null;
    portal_visible: boolean;
}

export interface TaskRow {
    id: number;
    title: string;
    status: string;
    area: string;
    due_on: string | null;
    assignee_name: string | null;
}

export interface ActivityRow {
    id: number;
    action: string;
    user_name: string | null;
    metadata: { fields?: string[]; from?: string; to?: string } & Record<string, unknown>;
    created_at: string;
}

/** Today in São Paulo as `yyyy-MM-dd`, to compare with the ISO fatal dates. */
function todayInSaoPaulo(): string {
    return new Intl.DateTimeFormat('en-CA', { timeZone: 'America/Sao_Paulo' }).format(new Date());
}

function DeadlineState({ deadline, today }: { deadline: DeadlineRow; today: string }) {
    if (deadline.cancelled_at) return <span className="text-foreground-muted">Cancelado</span>;
    if (deadline.completed_at) return <span className="text-success">Cumprido</span>;
    if (deadline.fatal_deadline < today) return <span className="font-medium text-danger">Vencido</span>;
    return <span className="text-foreground">Em aberto</span>;
}

function DeadlineRowView({ deadline, today }: { deadline: DeadlineRow; today: string }) {
    return (
        <TableRow>
            <TableCell className="font-medium">
                {deadline.title}
                <PublicationReviewWarning reviewId={deadline.publication_review_id} />
            </TableCell>
            <TableCell className="text-foreground-muted">{labelFor(deadlineKindLabels, deadline.kind)}</TableCell>
            <TableCell className="text-foreground-muted tabular-nums">
                {formatIsoDateBR(deadline.soft_deadline)}
            </TableCell>
            <TableCell className="font-medium tabular-nums">{formatIsoDateBR(deadline.fatal_deadline)}</TableCell>
            <TableCell>
                <DeadlineState deadline={deadline} today={today} />
            </TableCell>
        </TableRow>
    );
}

export function DeadlinesSection({ deadlines }: { deadlines: DeadlineRow[] }) {
    const today = todayInSaoPaulo();
    return (
        <Section title="Prazos" id="case-deadlines">
            {deadlines.length === 0 ? (
                <p className="text-sm text-foreground-muted">Nenhum prazo vinculado a este caso.</p>
            ) : (
                <Table caption="Prazos do caso" captionHidden>
                    <TableHead>
                        <tr>
                            <TableHeaderCell>Prazo</TableHeaderCell>
                            <TableHeaderCell>Tipo</TableHeaderCell>
                            <TableHeaderCell>Prazo interno</TableHeaderCell>
                            <TableHeaderCell>Prazo fatal</TableHeaderCell>
                            <TableHeaderCell>Situação</TableHeaderCell>
                        </tr>
                    </TableHead>
                    <TableBody>
                        {deadlines.map((deadline) => (
                            <DeadlineRowView key={deadline.id} deadline={deadline} today={today} />
                        ))}
                    </TableBody>
                </Table>
            )}
        </Section>
    );
}

export function TasksSection({ tasks }: { tasks: TaskRow[] }) {
    return (
        <Section title="Tarefas" id="case-tasks">
            {tasks.length === 0 ? (
                <p className="text-sm text-foreground-muted">Nenhuma tarefa vinculada a este caso.</p>
            ) : (
                <ul className="divide-y divide-border">
                    {tasks.map((task) => (
                        <li key={task.id} className="flex flex-wrap items-center justify-between gap-2 py-2 text-sm">
                            <span className="font-medium text-foreground">{task.title}</span>
                            <span className="text-foreground-muted">
                                {labelFor(taskStatusLabels, task.status)}
                                {' · '}
                                {task.due_on ? `Vence em ${formatIsoDateBR(task.due_on)}` : 'Sem vencimento'}
                                {task.assignee_name ? ` · ${task.assignee_name}` : ''}
                            </span>
                        </li>
                    ))}
                </ul>
            )}
        </Section>
    );
}

function describeActivity(row: ActivityRow): string {
    if (row.action === 'legal_case.status_changed' && row.metadata.from && row.metadata.to) {
        return `${labelFor(caseStatusLabels, row.metadata.from)} → ${labelFor(caseStatusLabels, row.metadata.to)}`;
    }
    if (row.action === 'legal_case.updated' && Array.isArray(row.metadata.fields)) {
        return `Campos alterados: ${row.metadata.fields.map((field) => caseFieldLabels[field] ?? field).join(', ')}`;
    }
    return '';
}

function ActivityItem({ row }: { row: ActivityRow }) {
    const detail = describeActivity(row);
    return (
        <li className="border-l-2 border-border pl-3 text-sm">
            <p className="font-medium text-foreground">{activityLabels[row.action] ?? row.action}</p>
            {detail && <p className="text-foreground-muted">{detail}</p>}
            <p className="text-xs text-foreground-muted">
                <time dateTime={row.created_at}>{formatTimestampBR(row.created_at)}</time>
                {row.user_name ? ` · ${row.user_name}` : ''}
            </p>
        </li>
    );
}

export function ActivitySection({ activity }: { activity: ActivityRow[] }) {
    return (
        <Section title="Histórico" id="case-activity">
            {activity.length === 0 ? (
                <p className="text-sm text-foreground-muted">Nenhuma atividade registrada.</p>
            ) : (
                <ol className="space-y-3">
                    {activity.map((row) => (
                        <ActivityItem key={row.id} row={row} />
                    ))}
                </ol>
            )}
        </Section>
    );
}
