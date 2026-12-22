import { weekdayLetter } from '../../i18n/inicio';
import { cn } from '../ui';

/** What the pointer is on, in words: the tile shows it where its hint was. */
export type Point = { key: string; text: string };
export type OnPoint = (point: Point | null) => void;

const TALLEST = 26;
const FILLS = { neutral: 'bg-primary', danger: 'bg-danger' };

/** `short` stands over the bar while the tile has the pointer or the keyboard's focus. */
export type Bar = { date: string; value: number; short: string; text: string };

type Tone = keyof typeof FILLS;

const heightOf = (value: number, top: number) => (value === 0 ? 2 : Math.max(6, Math.round((value / top) * TALLEST)));

function Column({
    bar,
    top,
    order,
    tone,
    isToday,
}: {
    bar: Bar;
    top: number;
    order: number;
    tone: Tone;
    isToday: boolean;
}) {
    return (
        <>
            <span className="-mb-0.5 text-[0.625rem] leading-none font-medium text-foreground-muted tabular-nums opacity-0 transition-opacity duration-200 group-hover/stat:opacity-100 group-focus-visible/stat:opacity-100">
                {bar.value > 0 && bar.short}
            </span>
            <span
                className={cn(
                    'ax-bar w-4 rounded-t-[4px] group-hover/day:opacity-70',
                    bar.value === 0 ? 'bg-foreground/20' : FILLS[tone],
                )}
                style={{ height: heightOf(bar.value, top), animationDelay: `${120 + order * 28}ms` }}
            />
            <span
                className={cn(
                    'text-[0.6875rem] leading-none uppercase',
                    isToday ? 'font-semibold text-foreground' : 'text-foreground-muted',
                )}
            >
                {weekdayLetter(bar.date)}
            </span>
        </>
    );
}

type DayBarsProps = { bars: Bar[]; today: string; tone?: Tone; onPoint: OnPoint };

/**
 * Seven days at a glance under a number: on which days the deadlines fall, which days have hours.
 * Only a picture: the tile says the same in words (`Stat`'s `details`).
 */
export function DayBars({ bars, today, tone = 'neutral', onPoint }: DayBarsProps) {
    const top = Math.max(1, ...bars.map((bar) => bar.value));
    return (
        <span aria-hidden="true" onPointerLeave={() => onPoint(null)} className="flex h-12">
            {bars.map((bar, order) => (
                <span
                    key={bar.date}
                    onPointerEnter={() => onPoint({ key: bar.date, text: bar.text })}
                    className="group/day flex flex-1 flex-col items-center justify-end gap-1.5"
                >
                    <Column bar={bar} top={top} order={order} tone={tone} isToday={bar.date === today} />
                </span>
            ))}
        </span>
    );
}

export type Share = { key: string; value: number; text: string; tone: Tone };

/** One amount in parts, as wide as their share. A part at zero draws nothing. */
export function ShareBar({ parts, onPoint }: { parts: Share[]; onPoint: OnPoint }) {
    const shown = parts.filter((part) => part.value > 0);
    return (
        <span aria-hidden="true" onPointerLeave={() => onPoint(null)} className="flex h-12 items-center gap-0.5">
            {shown.length === 0 && <span className="h-0.5 w-full rounded-full bg-foreground/20" />}
            {shown.map((part) => (
                <span
                    key={part.key}
                    onPointerEnter={() => onPoint({ key: part.key, text: part.text })}
                    className="group/part flex h-6 min-w-2 items-center"
                    style={{ flexGrow: part.value, flexBasis: 0 }}
                >
                    <span
                        className={cn('ax-share h-2 w-full rounded-full group-hover/part:opacity-70', FILLS[part.tone])}
                    />
                </span>
            ))}
        </span>
    );
}
