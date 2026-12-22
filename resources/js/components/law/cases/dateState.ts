import type { BadgeTone } from '@/components/ui';

import { daysBetween } from '../../../i18n/cases';

/** A day this near asks for attention. */
const SOON_DAYS = 7;

type DateTone = Extract<BadgeTone, 'neutral' | 'warning' | 'danger'>;
export type DateState = { tone: DateTone; label: string };

export const plural = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

/** How much time is left until a day something is due, named by its verb: "Vence amanhã", "Fatal em 3 dias". */
function timeLeft(day: string, today: string, verb: string): DateState {
    const days = daysBetween(today, day);
    if (days < 0) return { tone: 'danger', label: days === -1 ? 'Venceu ontem' : `Venceu há ${-days} dias` };
    if (days === 0) return { tone: 'danger', label: 'Vence hoje' };
    const label = days === 1 ? `${verb} amanhã` : `${verb} em ${days} dias`;
    return { tone: days <= SOON_DAYS ? 'warning' : 'neutral', label };
}

/** What the fatal date of an open deadline asks for, in the words of Início. */
export const fatalState = (fatal: string, today: string) => timeLeft(fatal, today, 'Fatal');

/** What the due date of an open task asks for. */
export const dueState = (due: string, today: string) => timeLeft(due, today, 'Vence');

/** How far a hearing or an examination is. */
export function eventState(day: string, today: string): DateState {
    const days = daysBetween(today, day);
    if (days === 0) return { tone: 'warning', label: 'Hoje' };
    const label = days === 1 ? 'Amanhã' : `Em ${days} dias`;
    return { tone: days <= SOON_DAYS ? 'warning' : 'neutral', label };
}
