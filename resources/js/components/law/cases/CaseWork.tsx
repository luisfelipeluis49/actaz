import { type ReactNode, useState } from 'react';

import { Reveal } from '@/components/motion';
import { Avatar, Badge, type BadgeTone, Section } from '@/components/ui';

import { dayInSaoPaulo, deadlineKindLabels, formatIsoDateBR, labelFor, taskStatusLabels } from '../../../i18n/cases';
import { PublicationReviewWarning } from '../../deadlines/PublicationReviews';
import DateRow from './DateRow';
import { fatalState, plural } from './dateState';
import MoreButton from './MoreButton';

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
    /** Its publication was moved and nobody checked it yet: the portal does not show it (#519). */
    portal_held: boolean;
}

export interface TaskRow {
    id: number;
    title: string;
    status: string;
    area: string;
    due_on: string | null;
    assignee_name: string | null;
}

const LIST = 'divide-y divide-border';

/** What no longer needs anyone, out of the way until someone asks for it. */
function Settled({ words, children }: { words: string; children: ReactNode }) {
    const [open, setOpen] = useState(false);
    return (
        <>
            {open && (
                <Reveal>
                    <ul className={`${LIST} border-t border-border`}>{children}</ul>
                </Reveal>
            )}
            <div className="mt-3 -mb-1.5">
                <MoreButton open={open} onToggle={() => setOpen(!open)}>
                    {open ? `Ocultar ${words}` : `Mostrar ${words}`}
                </MoreButton>
            </div>
        </>
    );
}

export const isOpenDeadline = ({ completed_at, cancelled_at }: DeadlineRow) => !completed_at && !cancelled_at;
export const isOpenTask = ({ status }: TaskRow) => status !== 'done';

function DeadlineBadge({ deadline, today }: { deadline: DeadlineRow; today: string }) {
    if (deadline.cancelled_at) return <Badge>Cancelado</Badge>;
    if (deadline.completed_at) return <Badge tone="success">Cumprido</Badge>;
    const { tone, label } = fatalState(deadline.fatal_deadline, today);
    return <Badge tone={tone}>{label}</Badge>;
}

/** A deadline of the case: its fatal day, what has to be done and how much time is left. */
export function DeadlineItem({ deadline, today }: { deadline: DeadlineRow; today: string }) {
    const { id, title, kind, soft_deadline, fatal_deadline, publication_review_id } = deadline;
    return (
        <DateRow
            date={fatal_deadline}
            tone={isOpenDeadline(deadline) ? fatalState(fatal_deadline, today).tone : 'neutral'}
            title={title}
            href={`/erp/juridico/prazos/${id}`}
            detail={
                <>
                    <p className="tabular-nums">
                        {labelFor(deadlineKindLabels, kind)} · fatal {formatIsoDateBR(fatal_deadline)} · interno{' '}
                        {formatIsoDateBR(soft_deadline)}
                    </p>
                    {publication_review_id && (
                        <div className="relative z-10 w-fit">
                            <PublicationReviewWarning reviewId={publication_review_id} />
                        </div>
                    )}
                </>
            }
            end={<DeadlineBadge deadline={deadline} today={today} />}
        />
    );
}

export function DeadlinesSection({ deadlines }: { deadlines: DeadlineRow[] }) {
    const today = dayInSaoPaulo();
    const open = deadlines.filter(isOpenDeadline);
    const settled = deadlines.filter((deadline) => !isOpenDeadline(deadline));
    const item = (deadline: DeadlineRow) => <DeadlineItem key={deadline.id} deadline={deadline} today={today} />;
    return (
        <Section title="Prazos" id="case-deadlines">
            {open.length === 0 && (
                <p className="text-sm text-foreground-muted">
                    {deadlines.length === 0 ? 'Nenhum prazo vinculado a este caso.' : 'Nenhum prazo em aberto.'}
                </p>
            )}
            {open.length > 0 && <ul className={`-my-3 ${LIST}`}>{open.map(item)}</ul>}
            {settled.length > 0 && (
                <Settled words={plural(settled.length, 'prazo encerrado', 'prazos encerrados')}>
                    {settled.map(item)}
                </Settled>
            )}
        </Section>
    );
}

const TASK_TONES: Record<string, BadgeTone> = { todo: 'neutral', in_progress: 'info', done: 'success' };

function TaskItem({ task, today }: { task: TaskRow; today: string }) {
    const { title, status, due_on, assignee_name } = task;
    const late = isOpenTask(task) && due_on !== null && due_on <= today;
    return (
        <DateRow
            date={due_on}
            tone={late ? 'danger' : 'neutral'}
            title={title}
            detail={
                <p className="tabular-nums">
                    {due_on ? `Vence em ${formatIsoDateBR(due_on)}` : 'Sem vencimento'}
                    {assignee_name ? '' : ' · sem responsável'}
                </p>
            }
            end={
                <>
                    <Badge tone={TASK_TONES[status]}>{labelFor(taskStatusLabels, status)}</Badge>
                    {assignee_name && <Avatar name={assignee_name} named />}
                </>
            }
        />
    );
}

export function TasksSection({ tasks }: { tasks: TaskRow[] }) {
    const today = dayInSaoPaulo();
    const open = tasks.filter(isOpenTask);
    const done = tasks.filter((task) => !isOpenTask(task));
    const item = (task: TaskRow) => <TaskItem key={task.id} task={task} today={today} />;
    return (
        <Section title="Tarefas" id="case-tasks">
            {open.length === 0 && (
                <p className="text-sm text-foreground-muted">
                    {tasks.length === 0 ? 'Nenhuma tarefa vinculada a este caso.' : 'Nenhuma tarefa por fazer.'}
                </p>
            )}
            {open.length > 0 && <ul className={`-my-3 ${LIST}`}>{open.map(item)}</ul>}
            {done.length > 0 && (
                <Settled words={plural(done.length, 'tarefa concluída', 'tarefas concluídas')}>
                    {done.map(item)}
                </Settled>
            )}
        </Section>
    );
}
