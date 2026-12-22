import { type ComponentPropsWithoutRef, type MouseEvent } from 'react';

import { Avatar, Badge, type BadgeTone, cn, Menu } from '../../ui';
import { nearDate } from '../dates';
import { CheckIcon } from '../icons';
import { agendaStrings as t } from '../strings';
import type { TaskCard as Task, TaskStatus } from '../types';

export const LANES: TaskStatus[] = ['todo', 'in_progress', 'done'];

/** When it is due, in a few words. A finished task is never late. */
function dueOf({ due_on, status }: Task, today: string): { text: string; tone: BadgeTone } | null {
    if (!due_on) return null;
    const day = nearDate(due_on, today);
    if (status === 'done') return { text: day, tone: 'neutral' };
    if (due_on === today) return { text: t.board.dueToday, tone: 'warning' };
    if (due_on < today) return { text: t.board.overdue(day), tone: 'danger' };
    return { text: t.board.dueOn(day), tone: 'neutral' };
}

function Assignee({ name }: { name: string | null }) {
    if (name) return <Avatar name={name} named />;
    return (
        <span
            role="img"
            aria-label={t.board.unassigned}
            title={t.board.unassigned}
            className="size-[1.625rem] rounded-full border border-dashed border-border-strong"
        />
    );
}

function CardFoot({ task, today }: { task: Task; today: string }) {
    const due = dueOf(task, today);
    const { priority } = task;
    return (
        <div className="mt-auto flex items-center gap-2 pt-3">
            {due ? (
                <Badge tone={due.tone}>{due.text}</Badge>
            ) : (
                <span className="text-xs text-foreground-muted">{t.board.noDue}</span>
            )}
            {priority !== 'normal' && (
                <Badge
                    dot
                    title={t.board.priority(t.priorities[priority])}
                    className={cn('bg-transparent px-0', priority === 'high' ? 'text-warning-emphasis' : '')}
                >
                    {t.priorities[priority]}
                </Badge>
            )}
            <span className="ml-auto inline-flex">
                <Assignee name={task.assignee_name} />
            </span>
        </div>
    );
}

/** The whole card opens the task, so the dialog grows out of the card and not out of its title. */
function openWith(event: MouseEvent<HTMLElement>) {
    event.stopPropagation();
    event.currentTarget.closest<HTMLElement>('article')?.click();
}

export type CardActions = {
    canManage: boolean;
    onOpen: (task: Task) => void;
    onMove: (task: Task, status: TaskStatus) => void;
};

function CardMenu({ task, onOpen, onMove }: { task: Task } & Omit<CardActions, 'canManage'>) {
    const moves = LANES.filter((status) => status !== task.status).map((status, i) => ({
        label: t.actions.moveTo(t.statuses[status]),
        onSelect: () => onMove(task, status),
        separated: i === 0,
    }));
    return (
        <div className="-my-1.5 -mr-1.5">
            <Menu
                label={t.board.actionsOf(task.title)}
                items={[{ label: t.actions.edit, onSelect: () => onOpen(task) }, ...moves]}
            />
        </div>
    );
}

function CardTitle({ task: { title, status } }: { task: Task }) {
    const done = status === 'done';
    return (
        <h3 className="min-w-0 flex-1 text-sm leading-5 font-medium">
            <button
                type="button"
                onClick={openWith}
                title={title}
                className={cn(
                    'ax-focus-ring line-clamp-2 cursor-pointer rounded-sm text-left transition-colors',
                    done ? 'text-foreground-muted' : 'text-foreground',
                )}
            >
                {done && <CheckIcon className="mr-1 inline size-3.5 align-[-0.15em] text-success" />}
                {title}
            </button>
        </h3>
    );
}

export type TaskCardProps = CardActions &
    Omit<ComponentPropsWithoutRef<'article'>, 'children'> & {
        task: Task;
        today: string;
        /** The board mixes areas, so each card says its own. */
        showArea: boolean;
        /** Held by the pointer: what stays on the board is only its place. */
        held: boolean;
    };

/** One task: what, for which case, until when and who. Its menu does by keyboard what dragging does. */
export function TaskCard(props: TaskCardProps) {
    const { task, today, showArea, held, canManage, onOpen, onMove, className, ...rest } = props;
    const about = [showArea && t.areas[task.area], task.case_title].filter(Boolean).join(' · ');
    return (
        <article
            {...rest}
            data-morph-origin
            onClick={({ target }) => {
                if (!(target as Element).closest('button, [role="menu"]')) onOpen(task);
            }}
            className={cn(
                'flex cursor-pointer flex-col rounded-card border p-3.5 transition-[translate,background-color,border-color] duration-200',
                held
                    ? 'border-dashed border-border-strong bg-transparent *:opacity-45'
                    : 'border-border bg-surface shadow-elev-1 hover:-translate-y-0.5',
                className,
            )}
        >
            <div className="flex items-start gap-1">
                <CardTitle task={task} />
                {canManage && <CardMenu task={task} onOpen={onOpen} onMove={onMove} />}
            </div>
            {about && <p className="mt-1.5 truncate text-xs text-foreground-muted">{about}</p>}
            <CardFoot task={task} today={today} />
        </article>
    );
}
