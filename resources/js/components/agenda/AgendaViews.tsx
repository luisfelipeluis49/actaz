import { PublicationReviewWarning } from '../deadlines/PublicationReviews';
import { cn } from '../ui';
import { daysBetween, formatPlainDate, weekdayName } from './dates';
import { agendaStrings as t } from './strings';
import type { AgendaItem, AppointmentItem } from './types';

/** Visual style per item kind, so appointments, task due dates and deadlines read differently. */
const KIND_STYLE: Record<AgendaItem['kind'], string> = {
    appointment: 'border-l-4 border-primary bg-neutral-subtle',
    task: 'border-l-4 border-dashed border-success bg-success-subtle',
    deadline: 'border-l-4 border-warning bg-warning-subtle',
    hearing: 'border-l-4 border-info bg-info-subtle',
    expert_examination: 'border-l-4 border-dotted border-accent bg-gold-subtle',
};

/** Kind label colour on the matching subtle background (AA in both themes). */
const KIND_LABEL: Record<AgendaItem['kind'], string> = {
    appointment: 'text-neutral-emphasis',
    task: 'text-success-emphasis',
    deadline: 'text-warning-emphasis',
    hearing: 'text-info-emphasis',
    expert_examination: 'text-gold-emphasis',
};

function kindLabel(item: AgendaItem): string {
    switch (item.kind) {
        case 'appointment':
            return t.agenda.appointment;
        case 'task':
            return t.agenda.taskDue;
        case 'deadline':
            return item.deadline_date === 'fatal' ? t.agenda.fatalDeadline : t.agenda.softDeadline;
        case 'hearing':
            return t.agenda.hearing;
        case 'expert_examination':
            return item.examination_event === 'report_due' ? t.agenda.reportDue : t.agenda.expertExamination;
    }
}

function timeLabel(item: AgendaItem): string | null {
    switch (item.kind) {
        case 'appointment':
            return item.all_day ? t.agenda.allDay : `${item.start_time}–${item.end_time}`;
        case 'hearing':
            return item.end_time ? `${item.start_time}–${item.end_time}` : item.start_time;
        case 'expert_examination':
            return item.time;
        default:
            return null;
    }
}

function itemKey(item: AgendaItem): string {
    switch (item.kind) {
        case 'deadline':
            return `deadline-${item.id}-${item.deadline_date}`;
        case 'expert_examination':
            return `expert_examination-${item.id}-${item.examination_event}`;
        default:
            return `${item.kind}-${item.id}`;
    }
}

interface ItemProps {
    item: AgendaItem;
    canManage: boolean;
    onEditAppointment: (appointment: AppointmentItem) => void;
}

function ItemDetails({ item }: { item: AgendaItem }) {
    return (
        <>
            {(item.kind === 'appointment' || item.kind === 'hearing') && item.location && (
                <p className="break-words">{item.location}</p>
            )}
            {item.kind === 'hearing' && item.link && <p className="break-all">{item.link}</p>}
            {item.kind === 'expert_examination' && item.place && <p className="break-words">{item.place}</p>}
            {item.kind === 'deadline' && <PublicationReviewWarning reviewId={item.publication_review_id} />}
            {item.case_title && <p>{item.case_title}</p>}
            {item.responsible_name && <p>{item.responsible_name}</p>}
        </>
    );
}

export function AgendaItemCard({ item, canManage, onEditAppointment }: ItemProps) {
    const time = timeLabel(item);
    const isFatal = item.kind === 'deadline' && item.deadline_date === 'fatal';
    const isDone = item.kind === 'task' && item.status === 'done';

    return (
        <article
            className={cn(
                'flex flex-col gap-1 rounded-control p-2 text-xs text-foreground',
                KIND_STYLE[item.kind],
                isFatal && 'ring-1 ring-danger',
            )}
        >
            <p
                className={cn(
                    'font-semibold tracking-wide uppercase',
                    isFatal ? 'text-danger-emphasis' : KIND_LABEL[item.kind],
                )}
            >
                {kindLabel(item)}
                {time && <span className="ml-1 font-normal normal-case tabular-nums">· {time}</span>}
            </p>
            <p className={cn('text-sm font-medium text-foreground', isDone && 'line-through')}>{item.title}</p>
            <ItemDetails item={item} />
            {item.kind === 'appointment' && canManage && (
                <button
                    type="button"
                    className="ax-focus-ring self-start rounded-control text-xs font-medium text-foreground underline hover:no-underline"
                    aria-label={`${t.actions.edit}: ${item.title}`}
                    onClick={() => onEditAppointment(item)}
                >
                    {t.actions.edit}
                </button>
            )}
        </article>
    );
}

/** Items shown on `day`; multi-day appointments appear on each day they cover. */
function itemsOn(items: AgendaItem[], day: string): AgendaItem[] {
    return items.filter((item) =>
        item.kind === 'appointment' ? item.date <= day && day <= item.end_date : item.date === day,
    );
}

interface ViewProps {
    items: AgendaItem[];
    start: string;
    end: string;
    today: string;
    canManage: boolean;
    onEditAppointment: (appointment: AppointmentItem) => void;
}

export function WeekView({ items, start, end, today, canManage, onEditAppointment }: ViewProps) {
    return (
        <div className="grid gap-3 md:grid-cols-7">
            {daysBetween(start, end).map((day) => {
                const dayItems = itemsOn(items, day);
                const headingId = `day-${day}`;
                return (
                    <section
                        key={day}
                        aria-labelledby={headingId}
                        className={cn(
                            'flex min-h-32 flex-col gap-2 rounded-card border bg-surface p-2',
                            day === today ? 'border-ring ring-1 ring-ring' : 'border-border',
                        )}
                    >
                        <h2 id={headingId} className="text-xs font-semibold text-foreground">
                            <span className="capitalize">{weekdayName(day)}</span>
                            <span className="block font-normal text-foreground-muted tabular-nums">
                                {formatPlainDate(day)}
                            </span>
                        </h2>
                        {dayItems.map((item) => (
                            <AgendaItemCard
                                key={itemKey(item)}
                                item={item}
                                canManage={canManage}
                                onEditAppointment={onEditAppointment}
                            />
                        ))}
                    </section>
                );
            })}
        </div>
    );
}

export function ListView({ items, start, end, canManage, onEditAppointment }: ViewProps) {
    const days = daysBetween(start, end).filter((day) => itemsOn(items, day).length > 0);

    if (days.length === 0) {
        return (
            <p className="rounded-card border border-dashed border-border-strong bg-surface p-6 text-sm text-foreground-muted">
                {t.agenda.empty}
            </p>
        );
    }

    return (
        <ol className="flex flex-col gap-4">
            {days.map((day) => (
                <li key={day} className="flex flex-col gap-2">
                    <h2 className="text-sm font-semibold text-foreground">
                        <span className="capitalize">{weekdayName(day)}</span>, {formatPlainDate(day)}
                    </h2>
                    <ul className="grid gap-2 md:grid-cols-2 xl:grid-cols-3">
                        {itemsOn(items, day).map((item) => (
                            <li key={itemKey(item)}>
                                <AgendaItemCard
                                    item={item}
                                    canManage={canManage}
                                    onEditAppointment={onEditAppointment}
                                />
                            </li>
                        ))}
                    </ul>
                </li>
            ))}
        </ol>
    );
}
