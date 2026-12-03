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
