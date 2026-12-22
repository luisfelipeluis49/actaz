import { publicationReviewStrings } from '../deadlines/PublicationReviews';
import { DatedGroups, DatedRows } from '../deadlines/DatedRow';
import { Avatar, Badge, cn, DateBlock } from '../ui';
import { daysBetween, longDate, shortWeekday } from './dates';
import { CheckIcon } from './icons';
import { inReview, isDone, itemsOn, keyOf, kindOf, placeOf, timeOn, TONES } from './kinds';
import { agendaStrings as t } from './strings';
import type { AgendaItem } from './types';
import type { ItemsViewProps } from './week/WeekView';

function ItemRow({ item, day, onOpen }: { item: AgendaItem; day: string } & Pick<ItemsViewProps, 'onOpen'>) {
    const done = isDone(item);
    const about = [placeOf(item), item.case_title].filter(Boolean).join(' · ');
    const row =
        'ax-focus-ring relative grid w-full cursor-pointer grid-cols-[7.5rem_minmax(0,1fr)_auto_1.625rem] items-center gap-x-4 rounded-control py-2.5 text-left';
    const hover =
        'before:pointer-events-none before:absolute before:inset-x-[-0.625rem] before:inset-y-0.5 before:rounded-control before:bg-foreground/5 before:opacity-0 before:transition-opacity hover:before:opacity-100';
    return (
        <li className="list-none">
            <button type="button" onClick={() => onOpen(item)} className={cn(row, hover)}>
                <span>
                    <Badge tone={TONES[kindOf(item)]}>{t.kinds[kindOf(item)]}</Badge>
                </span>
                <span className="min-w-0">
                    <span className={cn('block truncate text-sm font-semibold', done && 'text-foreground-muted')}>
                        {done && <CheckIcon className="mr-1 inline size-3.5 align-[-0.15em] text-success" />}
                        {item.title}
                        {done && <span className="sr-only"> ({t.agenda.done})</span>}
                    </span>
                    {about && <span className="mt-0.5 block truncate text-xs text-foreground-muted">{about}</span>}
                    {inReview(item) && (
                        <span className="mt-0.5 block text-xs text-danger-emphasis">
                            {publicationReviewStrings.warning}
                        </span>
                    )}
                </span>
                <span className="text-sm tabular-nums">{timeOn(item, day)}</span>
                {item.responsible_name ? <Avatar name={item.responsible_name} named /> : <span />}
            </button>
        </li>
    );
}

function DayTitle({ day, isToday }: { day: string; isToday: boolean }) {
    return (
        <h2 className="flex items-center gap-3 self-start pt-2.5">
            <span className="sr-only">{longDate(day)}</span>
            <span aria-hidden="true">
                <DateBlock date={day} />
            </span>
            <span
                aria-hidden="true"
                className={cn('text-xs', isToday ? 'font-semibold text-foreground' : 'text-foreground-muted')}
            >
                {isToday ? t.agenda.today : shortWeekday(day)}
            </span>
        </h2>
    );
}

/** Day after day, only the days that have something. */
export function AgendaList({ items, start, end, today, onOpen }: ItemsViewProps) {
    const days = daysBetween(start, end)
        .map((day) => ({ day, its: itemsOn(items, day) }))
        .filter(({ its }) => its.length > 0);
    return (
        <section
            aria-label={t.agenda.listLabel}
            data-surface="solid"
            className="rounded-card border border-border bg-surface px-5 py-1 shadow-elev-1"
        >
            <DatedGroups className="divide-y divide-border">
                {days.map(({ day, its }) => (
                    <div key={day} className="grid gap-x-6 py-2.5 md:grid-cols-[6rem_minmax(0,1fr)]">
                        <DayTitle day={day} isToday={day === today} />
                        <DatedRows>
                            {its.map((item) => (
                                <ItemRow key={keyOf(item)} item={item} day={day} onOpen={onOpen} />
                            ))}
                        </DatedRows>
                    </div>
                ))}
            </DatedGroups>
        </section>
    );
}
