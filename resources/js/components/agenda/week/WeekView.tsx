import type { CSSProperties } from 'react';

import { Lively } from '../../motion';
import { cn } from '../../ui';
import { daysBetween, longDate, shortWeekday } from '../dates';
import { itemsOn, keyOf, minutesIn } from '../kinds';
import { agendaStrings as t } from '../strings';
import type { AgendaItem } from '../types';
import { type Block, blocksOf, HOUR, type Hours, hoursOf } from './layout';
import { TimedTile, UntimedTile } from './tiles';
import { useNow } from './useNow';

export type ItemsViewProps = {
    items: AgendaItem[];
    start: string;
    end: string;
    today: string;
    onOpen: (item: AgendaItem) => void;
};

/** A line at every hour, drawn by the background so the day holds nothing but its items. */
const hourLines = (hours: Hours): CSSProperties => ({
    height: (hours.to - hours.from) * HOUR,
    backgroundImage: 'linear-gradient(to bottom, var(--color-border) 1px, transparent 1px)',
    backgroundSize: `100% ${HOUR}px`,
    backgroundPosition: '0 -1px',
});

/** The hours at the left. The days carry the times themselves, so this is only for the eye. */
function Ruler({ hours, untimed }: { hours: Hours; untimed: boolean }) {
    const marks = Array.from({ length: hours.to - hours.from - 1 }, (_, i) => hours.from + i + 1);
    return (
        <div
            aria-hidden="true"
            className="row-span-3 grid grid-rows-subgrid text-right text-[0.6875rem] text-foreground-muted tabular-nums"
        >
            <span className="border-b border-border" />
            <span className="border-b border-border py-2 pr-2 leading-4">{untimed && t.agenda.allDay}</span>
            <span className="relative">
                {marks.map((hour) => (
                    <span
                        key={hour}
                        className="absolute right-2 -translate-y-1/2"
                        style={{ top: (hour - hours.from) * HOUR }}
                    >
                        {String(hour).padStart(2, '0')}:00
                    </span>
                ))}
            </span>
        </div>
    );
}

function DayTitle({ id, day, isToday }: { id: string; day: string; isToday: boolean }) {
    return (
        <h3 id={id} className="border-b border-border px-2 pt-2.5 pb-2 text-center">
            <span className="sr-only">{longDate(day)}</span>
            <span aria-hidden="true" className="block text-xs text-foreground-muted">
                {shortWeekday(day)}
            </span>
            <span
                aria-hidden="true"
                className={cn(
                    'mt-0.5 inline-grid h-7 min-w-7 place-items-center rounded-pill px-1.5 text-[1.0625rem] leading-none font-semibold tabular-nums transition-colors duration-300',
                    isToday ? 'bg-primary text-primary-foreground' : 'text-foreground',
                )}
            >
                {Number(day.slice(8, 10))}
            </span>
        </h3>
    );
}

/** Where the day is right now. */
function NowLine({ hours }: { hours: Hours }) {
    const { time, minutes } = useNow();
    if (minutes < hours.from * 60 || minutes > hours.to * 60) return null;
    return (
        <div
            aria-hidden="true"
            title={`${t.agenda.now}: ${time}`}
            className="pointer-events-none absolute inset-x-0 z-10 h-0.5 bg-danger transition-[top] duration-700 before:absolute before:top-1/2 before:left-0 before:size-2 before:-translate-x-1/2 before:-translate-y-1/2 before:rounded-full before:bg-danger"
            style={{ top: ((minutes - hours.from * 60) / 60) * HOUR }}
        />
    );
}

function placeOf({ from, to, column, columns }: Block, hours: Hours): CSSProperties {
    return {
        top: ((from - hours.from * 60) / 60) * HOUR + 1,
        height: ((to - from) / 60) * HOUR - 2,
        left: `${(column / columns) * 100}%`,
        width: `${100 / columns}%`,
    };
}

type DayProps = Pick<ItemsViewProps, 'items' | 'onOpen'> & { day: string; isToday: boolean; hours: Hours };

function Day({ day, isToday, items, hours, onOpen }: DayProps) {
    const id = `day-${day}`;
    const untimed = items.filter((item) => minutesIn(item) === null);
    return (
        <section aria-labelledby={id} className="row-span-3 grid min-w-0 grid-rows-subgrid border-l border-border">
            <DayTitle id={id} day={day} isToday={isToday} />
            <Lively className="relative min-h-3 space-y-1 border-b border-border p-1">
                {untimed.map((item) => (
                    <li key={keyOf(item)} className="list-none">
                        <UntimedTile item={item} day={day} onOpen={onOpen} />
                    </li>
                ))}
            </Lively>
            <div className="relative" style={hourLines(hours)}>
                <Lively className="absolute inset-0">
                    {blocksOf(items).map((block) => (
                        <li key={keyOf(block.item)} className="absolute list-none px-0.5" style={placeOf(block, hours)}>
                            <TimedTile block={block} day={day} onOpen={onOpen} />
                        </li>
                    ))}
                </Lively>
                {isToday && <NowLine hours={hours} />}
            </div>
        </section>
    );
}

/** Seven days side by side: what has no hour on top, the rest where it stands in the day. */
export function WeekView({ items, start, end, today, onOpen }: ItemsViewProps) {
    const hours = hoursOf(items);
    return (
        <section
            aria-label={t.agenda.weekLabel}
            data-surface="solid"
            className="overflow-x-auto rounded-card border border-border bg-surface shadow-elev-1"
        >
            <div className="grid min-w-[46rem] grid-cols-[3.25rem_repeat(7,minmax(0,1fr))] grid-rows-[auto_auto_auto]">
                <Ruler hours={hours} untimed={items.some((item) => minutesIn(item) === null)} />
                {/* Keyed by weekday: the frame stays while another week's days and items come into it. */}
                {daysBetween(start, end).map((day, weekday) => (
                    <Day
                        key={weekday}
                        day={day}
                        isToday={day === today}
                        items={itemsOn(items, day)}
                        hours={hours}
                        onOpen={onOpen}
                    />
                ))}
            </div>
        </section>
    );
}
