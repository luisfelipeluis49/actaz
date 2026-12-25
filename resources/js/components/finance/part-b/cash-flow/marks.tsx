import { money } from '../money';
import { type Flow, type Grouping, lowestOf, type Period } from './flow';
import { barPath, expenseOf, type Frame, incomeOf, type Point } from './frame';

const BARS = {
    in: { solid: 'fill-primary', expected: 'fill-primary/15 stroke-primary', faint: 'fill-primary/50' },
    out: {
        solid: 'fill-border-strong',
        expected: 'fill-border-strong/15 stroke-border-strong',
        faint: 'fill-border-strong/50',
    },
};
/** Between what happened and what is expected in the same period. */
const GAP = 2;
/** An amount is never too small to be seen. */
const SMALLEST = 2;
/** Thinner bars have no room for an outline. */
const OUTLINED_FROM = 4;

type BarProps = {
    id: string;
    kind: 'in' | 'out';
    expected: boolean;
    x: number;
    base: number;
    to: number;
    bar: number;
    /** The line all bars grow from, also those that stand on another one. */
    zero: number;
};

function Bar({ id, kind, expected, x, base, to, bar, zero }: BarProps) {
    const up = kind === 'in';
    const end = up ? Math.min(to, base - SMALLEST) : Math.max(to, base + SMALLEST);
    const outlined = expected && bar >= OUTLINED_FROM;
    const stroke = bar >= 8 ? 1.5 : 1;
    const inset = outlined ? stroke / 2 : 0;
    const look = BARS[kind];
    return (
        <path
            data-bar={id}
            data-size={Math.abs(end - base)}
            d={barPath(x + inset, bar - 2 * inset, base, end)}
            strokeWidth={outlined ? stroke : 0}
            className={outlined ? look.expected : expected ? look.faint : look.solid}
            style={{ transformOrigin: `0 ${zero}px` }}
        />
    );
}

/** One period: what came in goes up from zero, what went out goes down. */
export function Column({ period, index, frame }: { period: Period; index: number; frame: Frame }) {
    const { y, bar, slot } = frame;
    const x = frame.x(index) + (slot - bar) / 2;
    const sides = [
        { kind: 'in' as const, done: Number(period.realizedIn), all: incomeOf(period), sign: 1 },
        { kind: 'out' as const, done: Number(period.realizedOut), all: expenseOf(period), sign: -1 },
    ];
    return sides.map(({ kind, done, all, sign }) => {
        const shared = { kind, x, bar, zero: y(0) };
        const middle = done > 0 ? y(sign * done) - sign * GAP : y(0);
        return (
            <g key={kind}>
                {done > 0 && (
                    <Bar {...shared} id={`${period.key} ${kind}`} expected={false} base={y(0)} to={y(sign * done)} />
                )}
                {all > done && (
                    <Bar {...shared} id={`${period.key} ${kind} +`} expected base={middle} to={y(sign * all)} />
                )}
            </g>
        );
    });
}

const COMPACT = new Intl.NumberFormat('pt-BR', { notation: 'compact', maximumFractionDigits: 1 });
const TEXT = 'fill-foreground-muted text-[0.6875rem] tabular-nums';

export function Grid({ frame }: { frame: Frame }) {
    return frame.ticks.map((tick) => (
        <g key={tick}>
            <line
                x1={frame.left}
                x2={frame.right}
                y1={frame.y(tick)}
                y2={frame.y(tick)}
                className={tick === 0 ? 'stroke-border-strong' : 'stroke-border'}
            />
            <text x={frame.left - 10} y={frame.y(tick) + 4} textAnchor="end" className={TEXT}>
                {COMPACT.format(tick / 100).replace('-', '−')}
            </text>
        </g>
    ));
}

const MONTH = new Intl.DateTimeFormat('pt-BR', { month: 'short', timeZone: 'UTC' });

/** "22/12", or "dez" and "jan 27" for months. */
function dateLabel({ start }: Period, grouping: Grouping): string {
    const [year, month, day] = start.split('-');
    if (grouping !== 'month') return `${day}/${month}`;
    const name = MONTH.format(Date.parse(`${start}T00:00:00Z`)).replace('.', '');
    return month === '01' ? `${name} ${year.slice(2)}` : name;
}

/** As many dates as fit, always the same distance apart; days go by whole weeks. */
export function Dates({ periods, grouping, frame }: { periods: Period[]; grouping: Grouping; frame: Frame }) {
    const natural = grouping === 'day' ? 7 : 1;
    const every = natural * Math.max(1, Math.ceil(54 / (frame.slot * natural)));
    return periods.map((period, index) => {
        const x = frame.x(index) + frame.slot / 2;
        if (index % every !== 0 || x + 16 > frame.width) return null;
        return (
            <text key={period.key} x={x} y={frame.bottom + 19} textAnchor="middle" className={TEXT}>
                {dateLabel(period, grouping)}
            </text>
        );
    });
}

const clamp = (value: number, low: number, high: number) => Math.max(low, Math.min(high, value));

/** Where what happened ends and what is expected starts. */
export function Today({ x, frame }: { x: number; frame: Frame }) {
    const { top, bottom, right } = frame;
    return (
        <>
            <rect x={x} y={top} width={right - x} height={bottom - top} className="fill-foreground/[0.03]" />
            <line x1={x} x2={x} y1={top - 8} y2={bottom} className="stroke-foreground-muted" />
            <text
                x={clamp(x, frame.left + 14, right - 6)}
                y={top - 14}
                textAnchor="middle"
                className="fill-foreground text-xs font-medium"
            >
                Hoje
            </text>
        </>
    );
}

function Mark({ point, text, frame, below }: { point: Point; text: string; frame: Frame; below: boolean }) {
    const half = text.length * 3.4;
    return (
        <>
            <circle
                cx={point.x}
                cy={point.y}
                r={5}
                strokeWidth={2}
                className="fill-accent stroke-surface dark:fill-foreground"
            />
            <text
                x={clamp(point.x, frame.left + half, frame.width - half)}
                y={below ? point.y + 21 : point.y - 13}
                textAnchor="middle"
                strokeWidth={4}
                className="fill-foreground stroke-surface text-xs font-semibold tabular-nums [paint-order:stroke]"
            >
                {text}
            </text>
        </>
    );
}

/** The expected balance: a line from today on, with its end and its lowest point in numbers. */
export function Balance({ flow, frame, points }: { flow: Flow; frame: Frame; points: Point[] }) {
    if (points.length === 0) return null;
    const path = points.map(({ x, y }, index) => `${index === 0 ? 'M' : 'L'}${x} ${y}`).join('');
    const ahead = flow.periods.filter(({ balance }) => balance !== null);
    const [last, low] = [ahead[ahead.length - 1], lowestOf(flow)!];
    const [end, lowest] = [points[points.length - 1], points[ahead.indexOf(low) + 1]];
    const apart = Math.abs(end.x - lowest.x) > 150 || Math.abs(end.y - lowest.y) > 40;
    const dips = BigInt(low.balance!) < BigInt(flow.startingBalance!) && low !== last && apart;
    const shared = { d: path, fill: 'none', strokeLinejoin: 'round', strokeLinecap: 'round' } as const;
    return (
        <g data-line>
            <path {...shared} strokeWidth={5} className="stroke-surface" />
            <path {...shared} strokeWidth={2} className="stroke-accent dark:stroke-foreground" />
            {dips && <Mark point={lowest} text={`menor: ${money(low.balance!)}`} frame={frame} below />}
            <Mark point={end} text={money(last.balance!)} frame={frame} below={end.y - 26 < frame.top} />
        </g>
    );
}
