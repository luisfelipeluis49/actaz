/**
 * Plain calendar dates (`YYYY-MM-DD`) are local São Paulo days computed by the server. Never pass
 * them through `new Date(...)` with a time zone: UTC midnight would display as the previous day.
 */
export function formatPlainDate(isoDate: string): string {
    const [year, month, day] = isoDate.split('-');
    if (!year || !month || !day) {
        return isoDate;
    }
    return `${day}/${month}/${year}`;
}

function toUtcDate(isoDate: string): Date {
    const [year, month, day] = isoDate.split('-').map(Number);
    return new Date(Date.UTC(year, month - 1, day));
}

export function addDays(isoDate: string, days: number): string {
    const date = toUtcDate(isoDate);
    date.setUTCDate(date.getUTCDate() + days);
    return date.toISOString().slice(0, 10);
}

/** Every day from `start` to `end`, inclusive. */
export function daysBetween(start: string, end: string): string[] {
    const days: string[] = [];
    for (let day = start; day <= end && days.length < 400; day = addDays(day, 1)) {
        days.push(day);
    }
    return days;
}

const weekdayFormatter = new Intl.DateTimeFormat('pt-BR', { weekday: 'long', timeZone: 'UTC' });

export function weekdayName(isoDate: string): string {
    return weekdayFormatter.format(toUtcDate(isoDate));
}

const shortWeekdayFormatter = new Intl.DateTimeFormat('pt-BR', { weekday: 'short', timeZone: 'UTC' });

/** "qui" */
export function shortWeekday(isoDate: string): string {
    return shortWeekdayFormatter.format(toUtcDate(isoDate)).replace('.', '');
}

const monthFormatter = new Intl.DateTimeFormat('pt-BR', { month: 'short', timeZone: 'UTC' });

/** "fev", as in `DateBlock`. */
export function shortMonth(isoDate: string): string {
    return monthFormatter.format(toUtcDate(isoDate)).replace('.', '');
}

const longFormatter = new Intl.DateTimeFormat('pt-BR', { dateStyle: 'full', timeZone: 'UTC' });

/** "quinta-feira, 24 de dezembro de 2026" */
export function longDate(isoDate: string): string {
    return longFormatter.format(toUtcDate(isoDate));
}

/** "24 dez", with the year only when the day is half a year or more away from `today`. */
export function nearDate(isoDate: string, today: string): string {
    const near = isoDate > addDays(today, -183) && isoDate < addDays(today, 183);
    const day = `${Number(isoDate.slice(8, 10))} ${shortMonth(isoDate)}`;
    return near ? day : `${day} ${isoDate.slice(0, 4)}`;
}

const dayAndMonth = new Intl.DateTimeFormat('pt-BR', { day: 'numeric', month: 'long', timeZone: 'UTC' });

/** "21 a 27 de dezembro de 2026": what both days share is said once. */
export function periodInWords(start: string, end: string): string {
    const [first, last] = [start, end].map((day) => dayAndMonth.format(toUtcDate(day)));
    const [startYear, endYear] = [start.slice(0, 4), end.slice(0, 4)];
    if (startYear !== endYear) return `${first} de ${startYear} a ${last} de ${endYear}`;
    const from = start.slice(5, 7) === end.slice(5, 7) ? Number(start.slice(8, 10)) : first;
    return `${from} a ${last} de ${endYear}`;
}

const asMinutes = (local: string) => Date.parse(`${local}:00Z`) / 60_000;

/** Minutes between two wall-clock times (`YYYY-MM-DDTHH:MM`). */
export function minutesBetween(start: string, end: string): number {
    return asMinutes(end) - asMinutes(start);
}

/** A wall-clock time some minutes later. */
export function addMinutes(local: string, minutes: number): string {
    return new Date((asMinutes(local) + minutes) * 60_000).toISOString().slice(0, 16);
}
