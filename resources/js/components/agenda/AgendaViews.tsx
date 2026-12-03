import { PublicationReviewWarning } from '../deadlines/PublicationReviews';
import { daysBetween, formatPlainDate, weekdayName } from './dates';
import { agendaStrings as t } from './strings';
import type { AgendaItem, AppointmentItem } from './types';

/** Visual style per item kind, so appointments, task due dates and deadlines read differently. */
const KIND_STYLE: Record<AgendaItem['kind'], string> = {
    appointment: 'border-l-4 border-indigo-500 bg-indigo-50',
    task: 'border-l-4 border-dashed border-emerald-500 bg-emerald-50',
    deadline: 'border-l-4 border-amber-500 bg-amber-50',
    hearing: 'border-l-4 border-sky-600 bg-sky-50',
    expert_examination: 'border-l-4 border-dotted border-violet-600 bg-violet-50',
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

export function AgendaItemCard({ item, canManage, onEditAppointment }: ItemProps) {
    const time = timeLabel(item);
    const isFatal = item.kind === 'deadline' && item.deadline_date === 'fatal';
    const isDone = item.kind === 'task' && item.status === 'done';

    return (
        <article
            className={`flex flex-col gap-1 rounded-md p-2 text-xs text-slate-700 ${KIND_STYLE[item.kind]} ${
                isFatal ? 'ring-1 ring-red-300' : ''
            }`}
        >
            <p className={`font-semibold uppercase tracking-wide ${isFatal ? 'text-red-700' : 'text-slate-600'}`}>
                {kindLabel(item)}
                {time && <span className="ml-1 font-normal normal-case text-slate-600">· {time}</span>}
            </p>
            <p className={`text-sm font-medium ${isDone ? 'text-slate-600 line-through' : 'text-slate-900'}`}>
                {item.title}
            </p>
            {(item.kind === 'appointment' || item.kind === 'hearing') && item.location && (
                <p className="break-words">{item.location}</p>
            )}
            {item.kind === 'hearing' && item.link && <p className="break-all">{item.link}</p>}
            {item.kind === 'expert_examination' && item.place && <p className="break-words">{item.place}</p>}
            {item.kind === 'deadline' && <PublicationReviewWarning reviewId={item.publication_review_id} />}
            {item.case_title && <p>{item.case_title}</p>}
            {item.responsible_name && <p>{item.responsible_name}</p>}
            {item.kind === 'appointment' && canManage && (
                <button
                    type="button"
                    className="self-start text-xs font-medium text-indigo-700 underline hover:text-indigo-900 focus-visible:outline-2 focus-visible:outline-indigo-600"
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
                        className={`flex min-h-32 flex-col gap-2 rounded-lg border bg-white p-2 ${
                            day === today ? 'border-indigo-400' : 'border-slate-200'
                        }`}
                    >
                        <h2 id={headingId} className="text-xs font-semibold text-slate-700">
                            <span className="capitalize">{weekdayName(day)}</span>
                            <span className="block font-normal text-slate-600">{formatPlainDate(day)}</span>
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
            <p className="rounded-lg border border-dashed border-slate-300 bg-white p-6 text-sm text-slate-600">
                {t.agenda.empty}
            </p>
        );
    }

    return (
        <ol className="flex flex-col gap-4">
            {days.map((day) => (
                <li key={day} className="flex flex-col gap-2">
                    <h2 className="text-sm font-semibold text-slate-800">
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
