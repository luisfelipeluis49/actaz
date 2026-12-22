import type { BadgeTone } from '../ui';
import { addDays } from './dates';
import { agendaStrings as t } from './strings';
import type { AgendaItem, AppointmentItem } from './types';

/** Every kind of thing the agenda shows, told apart the way people speak of them. */
export type ItemKind = keyof typeof t.kinds;

/** The same colours as the agenda on Início: red is a date that cannot pass, amber the office's own date. */
export const TONES: Record<ItemKind, BadgeTone> = {
    appointment: 'success',
    task: 'neutral',
    soft: 'warning',
    fatal: 'danger',
    hearing: 'info',
    examination: 'info',
    report_due: 'info',
};

export function kindOf(item: AgendaItem): ItemKind {
    if (item.kind === 'deadline') return item.deadline_date;
    if (item.kind === 'expert_examination') return item.examination_event;
    return item.kind;
}

export const isDone = (item: AgendaItem) => item.kind === 'task' && item.status === 'done';

/** A deadline whose publication was cancelled or changed waits for someone's decision (#91). */
export const inReview = (item: AgendaItem) => item.kind === 'deadline' && item.publication_review_id !== null;

/** A record can stand on more than one day (internal and fatal date), so the day's role is part of its key. */
export const keyOf = (item: AgendaItem) => `${kindOf(item)}-${item.id}`;

/** An appointment that ends at midnight is over on the day before. */
function lastDay({ date, end_date, end_time }: AppointmentItem): string {
    return end_time === '00:00' && end_date > date ? addDays(end_date, -1) : end_date;
}

/** What stands on a day; longer appointments appear on each day they cover. */
export function itemsOn(items: AgendaItem[], day: string): AgendaItem[] {
    return items.filter((item) =>
        item.kind === 'appointment' ? item.date <= day && day <= lastDay(item) : item.date === day,
    );
}

const span = (start: string, end: string | null) => (end ? `${start}–${end}` : start);

function appointmentTime(item: AppointmentItem, day: string): string {
    if (item.all_day) return t.agenda.allDay;
    const last = lastDay(item);
    if (item.date === last) return span(item.start_time, item.end_time);
    if (day === item.date) return t.agenda.since(item.start_time);
    return day === last ? t.agenda.until(item.end_time) : t.agenda.allDay;
}

/** The time on one of the item's days: "10:00–11:30", or "até 18:00" on the last day of a longer one. */
export function timeOn(item: AgendaItem, day: string): string | null {
    if (item.kind === 'appointment') return appointmentTime(item, day);
    if (item.kind === 'hearing') return span(item.start_time, item.end_time);
    return item.kind === 'expert_examination' ? item.time : null;
}

export type Minutes = { from: number; to: number };

const DAY = 24 * 60;
/** Drawn length of what has a start but no known end. */
const UNKNOWN_LENGTH = 60;

const minutesOf = (time: string) => Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5));

function stretch(start: string, end: string | null): Minutes {
    const from = minutesOf(start);
    if (end === null) return { from, to: Math.min(from + UNKNOWN_LENGTH, DAY) };
    const to = minutesOf(end);
    return { from, to: to > from ? to : DAY };
}

/** Where the item stands on its day; `null` for what has no hour or fills whole days. */
export function minutesIn(item: AgendaItem): Minutes | null {
    if (item.kind === 'hearing') return stretch(item.start_time, item.end_time);
    if (item.kind === 'expert_examination') return item.time ? stretch(item.time, null) : null;
    if (item.kind !== 'appointment' || item.all_day || item.date !== lastDay(item)) return null;
    return stretch(item.start_time, item.end_time);
}

/** Where it happens, for whoever has to go there. */
export function placeOf(item: AgendaItem): string | null {
    if (item.kind === 'expert_examination') return item.place;
    return item.kind === 'appointment' || item.kind === 'hearing' ? item.location : null;
}

/** What is not a deadline, in the order it is counted. */
const OTHERS = ['hearing', 'examination', 'report_due', 'appointment', 'task'] as const;

const named = (count: number, [one, many]: readonly [string, string]) => `${count} ${count === 1 ? one : many}`;

/** "4 prazos (2 fatais), 1 audiência, 3 tarefas" */
export function itemsInWords(items: AgendaItem[]): string {
    const kinds = items.map(kindOf);
    const count = (...wanted: ItemKind[]) => kinds.filter((kind) => wanted.includes(kind)).length;
    const [deadlines, fatal] = [count('soft', 'fatal'), count('fatal')];
    const mixed = `${named(deadlines, t.counts.deadline)} (${named(fatal, t.counts.ofThemFatal)})`;
    return [
        fatal > 0 && fatal < deadlines && mixed,
        fatal > 0 && fatal === deadlines && named(fatal, t.counts.fatal),
        fatal === 0 && deadlines > 0 && named(deadlines, t.counts.soft),
        ...OTHERS.map((kind) => count(kind) > 0 && named(count(kind), t.counts[kind])),
    ]
        .filter(Boolean)
        .join(', ');
}
