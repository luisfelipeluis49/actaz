import { addDays, monthName, weekday } from '../finance/part-b/dates';

export type CaseOption = { id: number; title: string };
export type TimeEntry = {
    id: number;
    legal_case_id: number;
    case_title: string;
    worked_on: string;
    minutes: number;
    description: string;
    /** There is a text, but no key opens it. */
    description_unreadable: boolean;
    billable: boolean;
    status: string;
    /** Only administrators are told who worked and for how much. */
    member_name?: string;
    amount_cents?: string | null;
};

/** Drafts of weeks before the one on screen: how many, how long, and the day of the latest one. */
export type OlderDrafts = { count: number; minutes: number; latest_on: string };

export const HOURS_URL = '/erp/horas';

/** The address of the week a day is in. */
export const weekAddress = (day: string) => `${HOURS_URL}?semana=${day}`;

/** 90 → "1h30". */
export const duration = (minutes: number) => `${Math.floor(minutes / 60)}h${String(minutes % 60).padStart(2, '0')}`;

export const totalMinutes = (entries: { minutes: number }[]) =>
    entries.reduce((total, { minutes }) => total + minutes, 0);

const FULL_DAY = 24 * 60;

/** "1h30", "1:30", "2h" or "90" in minutes, as the server reads them; null for what it refuses. */
export function parseDuration(text: string): number | null {
    const clean = text.toLowerCase().replace(/\s/g, '');
    const clock = /^(\d+)(?::|h)([0-5]\d)$/.exec(clean) ?? /^(\d+)h$/.exec(clean);
    const alone = /^\d+$/.test(clean) ? Number(clean) : 0;
    const total = clock ? Number(clock[1]) * 60 + Number(clock[2] ?? 0) : alone;
    return total >= 1 && total <= FULL_DAY ? total : null;
}

/** 90 → "1 hora e 30 minutos". */
export function spokenDuration(total: number): string {
    const [hours, minutes] = [Math.floor(total / 60), total % 60];
    const parts = [
        hours > 0 && (hours === 1 ? '1 hora' : `${hours} horas`),
        minutes > 0 && (minutes === 1 ? '1 minuto' : `${minutes} minutos`),
    ].filter(Boolean);
    return parts.join(' e ') || 'nada';
}

/** Monday to Sunday around a date: the week the server sends. */
export const weekOf = (date: string) => Array.from({ length: 7 }, (_, index) => addDays(date, index - weekday(date)));

/** "semana de 21 a 27 de dezembro", with the year when it is not the one of `today`. */
export function weekName(date: string, today: string): string {
    const week = weekOf(date);
    const [first, last] = [week[0], week[6]];
    const sameMonth = first.slice(0, 7) === last.slice(0, 7);
    const start = `${Number(first.slice(8))}${sameMonth ? '' : ` de ${monthName(first, last)}`}`;
    return `semana de ${start} a ${Number(last.slice(8))} de ${monthName(last, today)}`;
}

const DAY_NAME = new Intl.DateTimeFormat('pt-BR', {
    weekday: 'long',
    day: 'numeric',
    month: 'long',
    timeZone: 'UTC',
});

/** "segunda-feira, 21 de dezembro". */
export const dayName = (date: string) => DAY_NAME.format(Date.parse(`${date}T00:00:00Z`));
