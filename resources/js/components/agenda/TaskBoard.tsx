import { router } from '@inertiajs/react';
import { useState, type DragEvent } from 'react';

import { formatPlainDate } from './dates';
import { agendaStrings as t } from './strings';
import type { TaskCard, TaskStatus } from './types';
import { buttonClass } from './ui';

const COLUMNS: TaskStatus[] = ['todo', 'in_progress', 'done'];

const PRIORITY_BADGE: Record<TaskCard['priority'], string> = {
    low: 'bg-slate-100 text-slate-700',
    normal: 'bg-sky-100 text-sky-800',
    high: 'bg-red-100 text-red-800',
};

interface Props {
    tasks: TaskCard[];
    canManage: boolean;
    onEdit: (task: TaskCard) => void;
}

/** Kanban board. Cards move with drag and drop or with the per-card buttons (keyboard friendly). */
export default function TaskBoard({ tasks, canManage, onEdit }: Props) {
    const [dragOver, setDragOver] = useState<TaskStatus | null>(null);

    const move = (task: TaskCard, status: TaskStatus) => {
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
            {canManage && <p className="text-xs text-slate-500">{t.board.dropHint}</p>}
            <div className="grid gap-4 lg:grid-cols-3">
                {COLUMNS.map((status) => {
                    const columnTasks = tasks.filter((task) => task.status === status);
                    const headingId = `column-${status}`;
                    return (
                        <section
                            key={status}
                            aria-labelledby={headingId}
                            onDragOver={(event) => {
                                if (canManage) {
                                    event.preventDefault();
                                    setDragOver(status);
                                }
                            }}
                            onDragLeave={() => setDragOver(null)}
                            onDrop={(event) => canManage && onDrop(event, status)}
                            className={`flex min-h-48 flex-col gap-3 rounded-xl border bg-slate-100/70 p-3 ${
                                dragOver === status ? 'border-indigo-400 ring-2 ring-indigo-200' : 'border-slate-200'
                            }`}
                        >
                            <h2
                                id={headingId}
                                className="flex items-center justify-between text-sm font-semibold text-slate-700"
                            >
                                {t.statuses[status]}
                                <span className="rounded-full bg-white px-2 py-0.5 text-xs text-slate-600">
                                    {columnTasks.length}
                                </span>
                            </h2>
                            {columnTasks.length === 0 && <p className="text-xs text-slate-500">{t.board.empty}</p>}
                            <ul className="flex flex-col gap-2">
                                {columnTasks.map((task) => (
                                    <li
                                        key={task.id}
                                        draggable={canManage}
                                        onDragStart={(event) =>
                                            event.dataTransfer.setData('text/plain', String(task.id))
                                        }
                                        className="flex flex-col gap-2 rounded-lg border border-slate-200 bg-white p-3 shadow-sm"
                                    >
                                        <div className="flex items-start justify-between gap-2">
                                            <h3
                                                className={`text-sm font-medium ${
                                                    task.status === 'done'
                                                        ? 'text-slate-500 line-through'
                                                        : 'text-slate-900'
                                                }`}
                                            >
                                                {task.title}
                                            </h3>
                                            <span
                                                className={`shrink-0 rounded-full px-2 py-0.5 text-xs font-medium ${PRIORITY_BADGE[task.priority]}`}
                                            >
                                                {t.priorities[task.priority]}
                                            </span>
                                        </div>
                                        <dl className="grid grid-cols-[auto_1fr] gap-x-2 gap-y-0.5 text-xs text-slate-600">
                                            <dt className="sr-only">{t.filters.area}</dt>
                                            <dd className="col-span-2">{t.areas[task.area]}</dd>
                                            <dt>{t.board.due}:</dt>
                                            <dd>{task.due_on ? formatPlainDate(task.due_on) : t.board.noDue}</dd>
                                            <dt>{t.filters.assignee}:</dt>
                                            <dd>{task.assignee_name ?? t.board.unassigned}</dd>
                                            {task.case_title && (
                                                <>
                                                    <dt>{t.filters.case}:</dt>
                                                    <dd>{task.case_title}</dd>
                                                </>
                                            )}
                                        </dl>
                                        {canManage && (
                                            <div className="flex flex-wrap gap-1">
                                                {COLUMNS.filter((target) => target !== status).map((target) => (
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
                                        )}
                                    </li>
                                ))}
                            </ul>
                        </section>
                    );
                })}
            </div>
        </div>
    );
}
