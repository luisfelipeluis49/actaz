import { addDays, weekday } from '../finance/part-b/dates';

export type CaseOption = { id: number; title: string };
export type TimeEntry = {
    id: number;
    legal_case_id: number;
    case_title: string;
    worked_on: string;
    minutes: number;
    description: string;
    billable: boolean;
    status: string;
    /** Only administrators are told who worked and for how much. */
    member_name?: string;
    amount_cents?: string | null;
};

export const HOURS_URL = '/erp/horas';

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

const DAY_NAME = new Intl.DateTimeFormat('pt-BR', {
    weekday: 'long',
    day: 'numeric',
    month: 'long',
    timeZone: 'UTC',
});

/** "segunda-feira, 21 de dezembro". */
export const dayName = (date: string) => DAY_NAME.format(Date.parse(`${date}T00:00:00Z`));
