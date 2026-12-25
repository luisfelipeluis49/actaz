/** Civil dates as `yyyy-mm-dd` text: no time zone can move them to another day. */

const BRASILIA = new Intl.DateTimeFormat('en-CA', { timeZone: 'America/Sao_Paulo' });

/** Today in Brasília, whatever the clock and the zone of the computer say. */
export const today = () => BRASILIA.format(new Date());

const at = (date: string) => Date.parse(`${date.slice(0, 10)}T00:00:00Z`);
const textOf = (time: number) => new Date(time).toISOString().slice(0, 10);
const DAY = 86_400_000;

export const addDays = (date: string, days: number) => textOf(at(date) + days * DAY);

/** Days from one date to the other: negative when `to` is before `from`. */
export const daysBetween = (from: string, to: string) => Math.round((at(to) - at(from)) / DAY);

/** 0 on Mondays to 6 on Sundays. */
export const weekday = (date: string) => (new Date(at(date)).getUTCDay() + 6) % 7;

/** `yyyy-mm-dd` → `dd/mm/yyyy`; without the year when it is the year of `near`. */
export function shortDate(date: string, near?: string): string {
    const [year, month, day] = date.slice(0, 10).split('-');
    return near?.startsWith(year) ? `${day}/${month}` : `${day}/${month}/${year}`;
}

/** "Pago em 28/06/2027, registrado em 10/10": the month of the payment was closed. */
export const bookedLater = (paid: string, booked: string) =>
    `Pago em ${shortDate(paid)}, registrado em ${shortDate(booked, paid)}`;

const MONTH = new Intl.DateTimeFormat('pt-BR', { month: 'long', timeZone: 'UTC' });

/** `2026-12` or a date in it → "dezembro de 2026"; only "dezembro" in the year of `near`. */
export function monthName(month: string, near?: string): string {
    const name = MONTH.format(at(`${month.slice(0, 7)}-01`));
    return near?.startsWith(month.slice(0, 4)) ? name : `${name} de ${month.slice(0, 4)}`;
}

/** `yyyy-mm` a number of months away. */
export function addMonths(month: string, count: number): string {
    const [year, index] = month.slice(0, 7).split('-').map(Number);
    return textOf(Date.UTC(year, index - 1 + count, 1)).slice(0, 7);
}

/**
 * The same day in the next month, or the day after its last one when it has no such day (Civil Code,
 * art. 132, § 3º). The server counts instalments like this too: `add_months_cc132`.
 */
export function nextMonthlyDue(date: string): string {
    const [year, month, day] = date.split('-').map(Number);
    const daysInNext = new Date(Date.UTC(year, month + 1, 0)).getUTCDate();
    return textOf(day <= daysInNext ? Date.UTC(year, month, day) : Date.UTC(year, month + 1, 1));
}
