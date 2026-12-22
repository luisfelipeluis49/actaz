import {
    type KeyboardEvent,
    type PointerEvent,
    type RefObject,
    useLayoutEffect,
    useMemo,
    useRef,
    useState,
} from 'react';

import { canAnimate, TEMPO } from '../../../motion';
import { daysBetween } from '../dates';
import type { Flow, Grouping } from './flow';
import { FlowTooltip, spoken } from './FlowTooltip';
import { balancePoints, type Frame, frameOf, HEIGHT } from './frame';
import { Balance, Column, Dates, Grid, Today } from './marks';
import { Swatch } from './Swatch';

/** Until the page has measured the chart, and where nothing is ever measured. */
const USUAL_WIDTH = 960;

function useWidth(ref: RefObject<HTMLElement | null>): number {
    const [width, setWidth] = useState(USUAL_WIDTH);
    useLayoutEffect(() => {
        const box = ref.current;
        if (!box) return undefined;
        const measure = () => setWidth(box.clientWidth || USUAL_WIDTH);
        measure();
        if (typeof ResizeObserver === 'undefined') return undefined;
        const observer = new ResizeObserver(measure);
        observer.observe(box);
        return () => observer.disconnect();
    }, [ref]);
    return width;
}

/** Later bars start a little after: the whole row is up within this time. */
const WAVE_MS = 160;

/** Bars grow out of zero, or from the size they had when only the amounts changed; the line is drawn. */
function useGrowth(ref: RefObject<SVGSVGElement | null>, flow: Flow) {
    const sizes = useRef(new Map<string, number>());
    useLayoutEffect(() => {
        const bars = [...(ref.current?.querySelectorAll<SVGPathElement>('[data-bar]') ?? [])];
        const before = sizes.current;
        sizes.current = new Map(bars.map(({ dataset }) => [dataset.bar!, Number(dataset.size)]));
        if (!canAnimate()) return;
        bars.forEach((bar, index) => {
            const ratio = (before.get(bar.dataset.bar!) ?? 0) / Number(bar.dataset.size);
            if (ratio === 1) return;
            const timing = { ...TEMPO.move, delay: (index / bars.length) * WAVE_MS, fill: 'backwards' } as const;
            bar.animate([{ transform: `scaleY(${ratio})` }, { transform: 'none' }], timing);
        });
        const drawn = [{ clipPath: 'inset(-20px 100% -20px 0)' }, { clipPath: 'inset(-20px -20px -20px 0)' }];
        ref.current?.querySelector('[data-line]')?.animate(drawn, { ...TEMPO.surface, delay: 80, fill: 'backwards' });
    }, [ref, flow]);
}

/** Where today is inside its period, so a month half gone is drawn half gone. */
function todayAt(flow: Flow, frame: Frame, now: string): number | null {
    const period = flow.periods[flow.current];
    if (!period) return null;
    const days = daysBetween(period.start, period.end) + 1;
    return frame.x(flow.current) + (frame.slot * (daysBetween(period.start, now) + 0.5)) / days;
}

/** The period the person looks at: under the pointer, or reached with the arrow keys. */
function useExploring(flow: Flow, frame: Frame) {
    const [active, setActive] = useState<number | null>(null);
    const last = flow.periods.length - 1;
    const from = active ?? Math.max(0, flow.current);
    const go = (index: number) => setActive(Math.max(0, Math.min(last, index)));
    const leave = () => setActive(null);
    const onKeyDown = (event: KeyboardEvent) => {
        if (event.key === 'Escape') return leave();
        const steps: Record<string, number> = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 };
        const target = { Home: 0, End: last }[event.key] ?? (steps[event.key] && from + steps[event.key]);
        if (target === undefined) return undefined;
        event.preventDefault();
        return go(target);
    };
    const onPointerMove = ({ nativeEvent }: PointerEvent) => go(Math.floor(nativeEvent.offsetX / frame.slot));
    const handlers = { onKeyDown, onPointerMove, onPointerLeave: leave, onBlur: leave, onFocus: () => go(from) };
    return { active: active !== null && active <= last ? active : null, from: Math.min(from, last), handlers };
}

function Cursor({ index, frame }: { index: number; frame: Frame }) {
    const width = Math.max(frame.slot, 10);
    const x = frame.x(index) + (frame.slot - width) / 2;
    return (
        <rect
            y={frame.top}
            width={width}
            height={frame.bottom - frame.top}
            rx={4}
            className="fill-foreground/8 transition-transform duration-(--ax-duration-move) ease-(--ax-ease-move)"
            style={{ transform: `translateX(${x}px)` }}
        />
    );
}

const SERIES = [
    { kind: 'in', expected: false, label: 'Entradas' },
    { kind: 'out', expected: false, label: 'Saídas' },
    { kind: 'in', expected: true, label: 'Previsto' },
    { kind: 'balance', expected: true, label: 'Saldo previsto' },
] as const;

export function Legend() {
    return (
        <ul className="flex flex-wrap gap-x-5 gap-y-1.5 text-xs text-foreground-muted">
            {SERIES.map((series) => (
                <li key={series.label} className="flex items-center gap-2">
                    <Swatch {...series} />
                    {series.label}
                </li>
            ))}
        </ul>
    );
}

type ChartProps = { flow: Flow; grouping: Grouping; now: string };

/** The money of each period as bars around zero and the balance they lead to. The table says the same. */
export function FlowChart({ flow, grouping, now }: ChartProps) {
    const box = useRef<HTMLDivElement>(null);
    const picture = useRef<SVGSVGElement>(null);
    const width = useWidth(box);
    const frame = useMemo(() => frameOf(flow, width), [flow, width]);
    const { active, from, handlers } = useExploring(flow, frame);
    useGrowth(picture, flow);
    const today = todayAt(flow, frame, now);
    const { periods } = flow;
    return (
        <div ref={box} className="relative">
            <svg ref={picture} aria-hidden="true" width={width} height={HEIGHT} className="block">
                {today !== null && <Today x={today} frame={frame} />}
                <Grid frame={frame} />
                {active !== null && <Cursor index={active} frame={frame} />}
                {/* Other periods are another picture: it comes in whole, and the page around it stays still. */}
                <g key={`${grouping} ${periods[0].key} ${periods.length}`}>
                    {periods.map((period, index) => (
                        <Column key={period.key} period={period} index={index} frame={frame} />
                    ))}
                    <Dates periods={periods} grouping={grouping} frame={frame} />
                </g>
                <Balance flow={flow} frame={frame} points={balancePoints(flow, frame, today ?? frame.left)} />
            </svg>
            <div
                {...handlers}
                role="slider"
                tabIndex={0}
                aria-label="Períodos do gráfico"
                aria-valuemin={1}
                aria-valuemax={periods.length}
                aria-valuenow={from + 1}
                aria-valuetext={spoken(periods[from], grouping)}
                className="ax-focus-ring absolute inset-y-0 rounded-control"
                style={{ left: frame.left, width: frame.right - frame.left }}
            />
            {active !== null && <FlowTooltip {...{ period: periods[active], index: active, grouping, frame }} />}
        </div>
    );
}
