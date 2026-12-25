import type { Flow, Period } from './flow';

export const HEIGHT = 320;
/** Room for the scale on the left, "Hoje" above, the dates below and the last mark on the right. */
const LEFT = 60;
const RIGHT = 8;
const TOP = 28;
const BOTTOM = 28;
const THICKEST = 24;

/** Where each amount and each period is drawn. Cents become numbers only here, to be pixels. */
export type Frame = {
    width: number;
    left: number;
    right: number;
    top: number;
    bottom: number;
    slot: number;
    bar: number;
    ticks: number[];
    y: (cents: number) => number;
    /** The left edge of a period. */
    x: (index: number) => number;
};

const total = (one: string, other: string) => Number(one) + Number(other);
export const incomeOf = (period: Period) => total(period.realizedIn, period.projectedIn);
export const expenseOf = (period: Period) => total(period.realizedOut, period.projectedOut);

/** Round steps that hold every value and zero, about five of them. */
export function ticksFor(values: number[]): number[] {
    const [low, high] = [Math.min(0, ...values), Math.max(0, ...values)];
    const rough = (high - low || 1) / 5;
    const power = 10 ** Math.floor(Math.log10(rough));
    const step = power * ([1, 2, 2.5, 5].find((round) => round * power >= rough) ?? 10);
    const [first, last] = [Math.floor(low / step), Math.ceil(high / step)];
    return Array.from({ length: last - first + 1 }, (_, i) => (first + i) * step);
}

function valuesOf({ periods, startingBalance }: Flow): number[] {
    const bars = periods.flatMap((period) => [incomeOf(period), -expenseOf(period)]);
    const line = [startingBalance, ...periods.map(({ balance }) => balance)].filter((cents) => cents !== null);
    return [...bars, ...line.map(Number)];
}

export function frameOf(flow: Flow, width: number): Frame {
    const ticks = ticksFor(valuesOf(flow));
    const [low, high] = [ticks[0], ticks[ticks.length - 1]];
    const bottom = HEIGHT - BOTTOM;
    const right = width - RIGHT;
    const slot = (right - LEFT) / Math.max(1, flow.periods.length);
    return {
        width,
        left: LEFT,
        right,
        top: TOP,
        bottom,
        slot,
        bar: Math.max(1, Math.min(THICKEST, slot * 0.62)),
        ticks,
        y: (cents) => bottom - ((cents - low) / (high - low)) * (bottom - TOP),
        x: (index) => LEFT + index * slot,
    };
}

export type Point = { x: number; y: number };

/** From what the accounts hold now to what is expected at the end of each period. */
export function balancePoints(flow: Flow, frame: Frame, today: number): Point[] {
    if (flow.startingBalance === null) return [];
    const ahead = flow.periods.flatMap(({ balance }, index) =>
        balance === null ? [] : [{ x: frame.x(index + 1), y: frame.y(Number(balance)) }],
    );
    return ahead.length === 0 ? [] : [{ x: today, y: frame.y(Number(flow.startingBalance)) }, ...ahead];
}

const ROUND = 4;

/** A bar from the baseline to its value: square where it stands, round at its end. */
export function barPath(x: number, width: number, base: number, end: number): string {
    const round = Math.min(ROUND, width / 2, Math.abs(end - base));
    const turn = end < base ? round : -round;
    const [near, far] = [x + round, x + width - round];
    return `M${x} ${base}V${end + turn}Q${x} ${end} ${near} ${end}H${far}Q${x + width} ${end} ${x + width} ${end + turn}V${base}Z`;
}
