import { cn } from '../ui';
import { monthName } from '../finance/part-b/dates';
import { dayName, duration, spokenDuration, type TimeEntry, totalMinutes, weekOf } from './hours';

/** A bar as tall as the strip is a full working day, or the longest day when it goes beyond. */
const WORKING_DAY = 8 * 60;

const LOOK = { billable: 'bg-primary', other: 'bg-border-strong' };

type Day = { date: string; billable: number; other: number };

function daysOf(entries: TimeEntry[], today: string): Day[] {
    return weekOf(today).map((date) => {
        const own = entries.filter(({ worked_on: day }) => day === date);
        const billable = totalMinutes(own.filter((entry) => entry.billable));
        return { date, billable, other: totalMinutes(own) - billable };
    });
}

const sum = ({ billable, other }: Pick<Day, 'billable' | 'other'>) => billable + other;

/** Billable minutes stand on the line and the others on top of them. */
function Bar({ day, tallest }: { day: Day; tallest: number }) {
    const parts = [
        { key: 'other', minutes: day.other, look: LOOK.other },
        { key: 'billable', minutes: day.billable, look: LOOK.billable },
    ];
    return (
        <span
            className="flex w-7 flex-col gap-0.5 overflow-hidden rounded-t-[0.25rem] transition-[height] duration-(--ax-duration-move) ease-(--ax-ease-move)"
            style={{ height: `${(sum(day) / tallest) * 100}%` }}
        >
            {parts
                .filter(({ minutes }) => minutes > 0)
                .map(({ key, minutes, look }) => (
                    <span key={key} className={cn('min-h-0.5 basis-0', look)} style={{ flexGrow: minutes }} />
                ))}
        </span>
    );
}

/** The sign that a day takes new hours, over its bar. */
function Plus() {
    return (
        <span className="absolute inset-x-0 top-0 grid place-items-center text-foreground-muted opacity-0 transition-opacity group-hover:opacity-100 group-has-focus-visible:opacity-100">
            <svg viewBox="0 0 24 24" className="size-4" fill="none" stroke="currentColor" strokeWidth="2">
                <path d="M12 5.5v13M5.5 12h13" strokeLinecap="round" />
            </svg>
        </span>
    );
}

type ColumnProps = { day: Day; tallest: number; today: string; onAdd?: (date: string) => void };

/** The name of the day over its number; today's is the filled one. */
function DayMark({ date, today }: { date: string; today: string }) {
    return (
        <>
            <span className="text-xs text-foreground-muted">{dayName(date).slice(0, 3)}</span>
            <span
                className={cn(
                    'mt-1 grid size-7 place-items-center rounded-full text-sm tabular-nums',
                    date === today && 'bg-primary font-semibold text-primary-foreground',
                    date < today && 'font-semibold',
                    date > today && 'text-foreground-muted',
                )}
            >
                {Number(date.slice(8))}
            </span>
        </>
    );
}

function Picture({ day, tallest, today, onAdd }: ColumnProps) {
    const total = sum(day);
    return (
        <span aria-hidden="true" className="pointer-events-none relative flex flex-col items-center py-3">
            <DayMark date={day.date} today={today} />
            <span className="relative mt-2 flex h-24 w-full items-end justify-center border-b border-border-strong/60 pt-5">
                <Bar day={day} tallest={tallest} />
                {onAdd && <Plus />}
            </span>
            <span className={cn('mt-2 text-sm tabular-nums', total > 0 ? 'font-semibold' : 'text-foreground-muted')}>
                {total > 0 ? duration(total) : '–'}
            </span>
        </span>
    );
}

function Column(props: ColumnProps) {
    const { day, today, onAdd } = props;
    const name = `${day.date === today ? 'hoje, ' : ''}${dayName(day.date)}: ${spokenDuration(sum(day))}`;
    if (!onAdd) {
        return (
            <>
                <Picture {...props} />
                <span className="sr-only">{name}</span>
            </>
        );
    }
    return (
        <>
            <button
                type="button"
                aria-label={`Registrar horas em ${name}`}
                onClick={() => onAdd(day.date)}
                className="ax-focus-ring absolute inset-0 cursor-pointer transition-colors hover:bg-foreground/4"
            />
            <Picture {...props} />
        </>
    );
}

/** "Semana de 21 a 27 de dezembro". */
function weekName(week: string[]): string {
    const [first, last] = [week[0], week[6]];
    const sameMonth = first.slice(0, 7) === last.slice(0, 7);
    const start = `${Number(first.slice(8))}${sameMonth ? '' : ` de ${monthName(first, first)}`}`;
    return `Semana de ${start} a ${Number(last.slice(8))} de ${monthName(last, last)}`;
}

function Totals({ days }: { days: Day[] }) {
    const billable = days.reduce((total, day) => total + day.billable, 0);
    const other = days.reduce((total, day) => total + day.other, 0);
    const parts = [
        { label: 'Faturáveis', minutes: billable, look: LOOK.billable },
        { label: 'Não faturáveis', minutes: other, look: LOOK.other },
    ];
    return (
        <div className="flex flex-col p-5">
            <p className="text-[0.8125rem] text-foreground-muted">{weekName(days.map(({ date }) => date))}</p>
            <p className="mt-1.5 text-[2rem] leading-none font-semibold tracking-tight tabular-nums">
                {duration(billable + other)}
            </p>
            <dl className="mt-auto space-y-1.5 pt-4 text-[0.8125rem]">
                {parts.map(({ label, minutes, look }) => (
                    <div key={label} className="flex items-center gap-2">
                        <dt className="flex items-center gap-2 text-foreground-muted">
                            <span aria-hidden="true" className={cn('size-3 shrink-0 rounded-[0.1875rem]', look)} />
                            {label}
                        </dt>
                        <dd className="ml-auto font-medium tabular-nums">{duration(minutes)}</dd>
                    </div>
                ))}
            </dl>
        </div>
    );
}

type WeekStripProps = {
    entries: TimeEntry[];
    today: string;
    /** A day takes new hours when it is pressed. */
    onAdd?: (date: string) => void;
};

/** The week at a glance: how long each day was, and what of it the client pays for. */
export function WeekStrip({ entries, today, onAdd }: WeekStripProps) {
    const days = daysOf(entries, today);
    const tallest = Math.max(WORKING_DAY, ...days.map(sum));
    return (
        <section
            aria-label="Resumo da semana"
            className="overflow-hidden rounded-card border border-border bg-surface shadow-elev-1 md:grid md:grid-cols-[15rem_minmax(0,1fr)]"
        >
            <Totals days={days} />
            <ol className="grid grid-cols-7 border-t border-border md:border-t-0 md:border-l">
                {days.map((day) => (
                    <li key={day.date} className="group relative">
                        <Column day={day} tallest={tallest} today={today} onAdd={onAdd} />
                    </li>
                ))}
            </ol>
        </section>
    );
}
