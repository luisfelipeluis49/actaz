import { Link } from '@inertiajs/react';

import { addDays } from '../finance/part-b/dates';
import { buttonClasses, Notice } from '../ui';
import { duration, HOURS_URL, type OlderDrafts, weekAddress, weekName, weekOf } from './hours';

type WeekNavProps = {
    /** Any day of the week on screen. */
    week: string;
    today: string;
    older: OlderDrafts | null;
};

function Steps({ week, today }: Pick<WeekNavProps, 'week' | 'today'>) {
    const look = buttonClasses('secondary', 'sm');
    return (
        <nav aria-label="Semanas" className="flex flex-wrap items-center gap-2">
            <Link href={weekAddress(addDays(week, -7))} className={look}>
                Semana anterior
            </Link>
            <Link href={weekAddress(addDays(week, 7))} className={look}>
                Próxima semana
            </Link>
            {!weekOf(week).includes(today) && (
                <Link href={HOURS_URL} className={look}>
                    Semana atual
                </Link>
            )}
        </nav>
    );
}

/** Drafts of earlier weeks are never billed until they are sent, so they are not left to memory. */
function OlderDraftsNotice({ older, today }: { older: OlderDrafts; today: string }) {
    const { count, minutes, latest_on: day } = older;
    const title =
        count === 1
            ? `Há 1 registro em rascunho de uma semana anterior (${duration(minutes)})`
            : `Há ${count} registros em rascunho de semanas anteriores (${duration(minutes)})`;
    return (
        <Notice tone="warning" title={title}>
            <p>Horas em rascunho não vão para aprovação nem para a fatura do cliente.</p>
            <Link href={weekAddress(day)} className="ax-focus-ring mt-1 inline-block font-medium underline">
                Ver a {weekName(day, today)}
            </Link>
        </Notice>
    );
}

/** The way to the other weeks, and what still waits in the earlier ones. */
export function WeekNav({ week, today, older }: WeekNavProps) {
    return (
        <div className="space-y-4">
            {older && <OlderDraftsNotice older={older} today={today} />}
            <Steps week={week} today={today} />
        </div>
    );
}
