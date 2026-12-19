import { router } from '@inertiajs/react';
import { useState, type DragEvent } from 'react';

import { Badge, type BadgeTone, cn } from '../ui';
import { formatPlainDate } from './dates';
import { agendaStrings as t } from './strings';
import type { TaskCard, TaskStatus } from './types';
import { buttonClass } from './ui';

const COLUMNS: TaskStatus[] = ['todo', 'in_progress', 'done'];

const PRIORITY_TONE: Record<TaskCard['priority'], BadgeTone> = {
    low: 'neutral',
    normal: 'info',
    high: 'danger',
};

interface Props {
    tasks: TaskCard[];
    canManage: boolean;
    onEdit: (task: TaskCard) => void;
}

type Move = (task: TaskCard, status: TaskStatus) => void;

function TaskDetails({ task }: { task: TaskCard }) {
    return (
        <dl className="grid grid-cols-[auto_1fr] gap-x-2 gap-y-0.5 text-xs text-foreground-muted">
            <dt className="sr-only">{t.filters.area}</dt>
            <dd className="col-span-2">{t.areas[task.area]}</dd>
            <dt>{t.board.due}:</dt>
            <dd className="tabular-nums">{task.due_on ? formatPlainDate(task.due_on) : t.board.noDue}</dd>
            <dt>{t.filters.assignee}:</dt>
            <dd>{task.assignee_name ?? t.board.unassigned}</dd>
            {task.case_title && (
                <>
                    <dt>{t.filters.case}:</dt>
                    <dd>{task.case_title}</dd>
                </>
            )}
        </dl>
    );
}

function TaskActions({ task, move, onEdit }: { task: TaskCard; move: Move; onEdit: (task: TaskCard) => void }) {
    return (
        <div className="flex flex-wrap gap-1">
            {COLUMNS.filter((target) => target !== task.status).map((target) => (
                <button
                    key={target}
                    type="button"
                    className={buttonClass.small}
                    aria-label={`${t.actions.moveTo(t.statuses[target])}: ${task.title}`}
                    onClick={() => move(task, target)}
                >
                    {t.actions.moveTo(t.statuses[target])}
                </button>
            ))}
            <button
                type="button"
                className={buttonClass.small}
                aria-label={`${t.actions.edit}: ${task.title}`}
                onClick={() => onEdit(task)}
            >
                {t.actions.edit}
            </button>
        </div>
    );
}

interface CardProps {
    task: TaskCard;
    canManage: boolean;
    move: Move;
    onEdit: (task: TaskCard) => void;
}

/** Kanban card: always solid. */
function TaskBoardCard({ task, canManage, move, onEdit }: CardProps) {
    const done = task.status === 'done';
    return (
        <li
            draggable={canManage}
            onDragStart={(event) => event.dataTransfer.setData('text/plain', String(task.id))}
            className="flex flex-col gap-2 rounded-card border border-border bg-surface p-3 shadow-elev-1"
        >
            <div className="flex items-start justify-between gap-2">
                <h3
                    className={cn(
                        'text-sm font-medium',
                        done ? 'text-foreground-muted line-through' : 'text-foreground',
                    )}
                >
                    {task.title}
                </h3>
                <Badge tone={PRIORITY_TONE[task.priority]} className="shrink-0">
                    {t.priorities[task.priority]}
                </Badge>
            </div>
            <TaskDetails task={task} />
            {canManage && <TaskActions task={task} move={move} onEdit={onEdit} />}
        </li>
    );
}

interface ColumnProps extends Omit<CardProps, 'task'> {
    status: TaskStatus;
    tasks: TaskCard[];
    dragOver: boolean;
    setDragOver: (status: TaskStatus | null) => void;
    onDrop: (event: DragEvent<HTMLElement>, status: TaskStatus) => void;
}

function TaskColumn({ status, tasks, dragOver, setDragOver, onDrop, ...card }: ColumnProps) {
    const headingId = `column-${status}`;
    return (
        <section
            aria-labelledby={headingId}
            onDragOver={(event) => {
                if (card.canManage) {
                    event.preventDefault();
                    setDragOver(status);
                }
            }}
            onDragLeave={() => setDragOver(null)}
            onDrop={(event) => card.canManage && onDrop(event, status)}
            className={cn(
                'flex min-h-48 flex-col gap-3 rounded-card border bg-surface-subtle p-3',
                dragOver ? 'border-ring ring-2 ring-ring/40' : 'border-border',
            )}
        >
            <h2 id={headingId} className="flex items-center justify-between text-sm font-semibold text-foreground">
                {t.statuses[status]}
                <span className="rounded-pill bg-surface px-2 py-0.5 text-xs text-foreground-muted tabular-nums">
                    {tasks.length}
                </span>
            </h2>
            {tasks.length === 0 && <p className="text-xs text-foreground-muted">{t.board.empty}</p>}
            <ul className="flex flex-col gap-2">
                {tasks.map((task) => (
                    <TaskBoardCard key={task.id} task={task} {...card} />
                ))}
            </ul>
        </section>
    );
}

/** Kanban board. Cards move with drag and drop or with the per-card buttons (keyboard friendly). */
export default function TaskBoard({ tasks, canManage, onEdit }: Props) {
    const [dragOver, setDragOver] = useState<TaskStatus | null>(null);

    const move: Move = (task, status) => {
        if (task.status === status) {
            return;
        }
        router.patch(`/erp/agenda/tasks/${task.id}/status`, { status }, { preserveScroll: true, preserveState: true });
    };

    const onDrop = (event: DragEvent<HTMLElement>, status: TaskStatus) => {
        event.preventDefault();
        setDragOver(null);
        const task = tasks.find((candidate) => String(candidate.id) === event.dataTransfer.getData('text/plain'));
        if (task) {
            move(task, status);
        }
    };

    return (
        <div className="flex flex-col gap-3">
            {canManage && <p className="text-xs text-foreground-muted">{t.board.dropHint}</p>}
            <div className="grid gap-4 lg:grid-cols-3">
                {COLUMNS.map((status) => (
                    <TaskColumn
                        key={status}
                        status={status}
                        tasks={tasks.filter((task) => task.status === status)}
                        dragOver={dragOver === status}
                        setDragOver={setDragOver}
                        onDrop={onDrop}
                        canManage={canManage}
                        move={move}
                        onEdit={onEdit}
                    />
                ))}
            </div>
        </div>
    );
}
