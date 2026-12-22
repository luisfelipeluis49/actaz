/** The firm's clock, whatever the clock of the computer in front of the user. */
const local = new Intl.DateTimeFormat('sv-SE', {
    timeZone: 'America/Sao_Paulo',
    dateStyle: 'short',
    timeStyle: 'short',
});

/** `yyyy-mm-ddThh:mm`, as a date and time field wants it. */
export const asLocalInput = (at: Date) => local.format(at).replace(' ', 'T');

/** Today in Brasília, `yyyy-mm-dd`. */
export const today = () => asLocalInput(new Date()).slice(0, 10);

/** An instant the server gave in seconds, as the date helpers want it. */
export const isoOf = (seconds: number) => new Date(seconds * 1000).toISOString();

const dayAndMonth = new Intl.DateTimeFormat('pt-BR', {
    timeZone: 'America/Sao_Paulo',
    day: 'numeric',
    month: 'short',
});

/** As short as it can be: "14:32" today, "21 dez" this year, "12/2025" before that. */
export function shortMoment(seconds: number): string {
    const iso = isoOf(seconds);
    const [day, time] = asLocalInput(new Date(iso)).split('T');
    const now = today();
    if (day === now) return time;
    if (day.slice(0, 4) !== now.slice(0, 4)) return monthOf(iso);
    return dayAndMonth.format(new Date(iso)).replace(' de ', ' ').replace('.', '');
}

/** `03/2024`. */
export const monthOf = (timestamp: string) => {
    const [year, month] = asLocalInput(new Date(timestamp)).split('-');
    return `${month}/${year}`;
};
