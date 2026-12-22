import { weekdayName, shortMonth } from '../../agenda/dates';
import { Reveal, SmoothHeight, Swap } from '../../motion';
import { cn, DateBlock, Notice } from '../../ui';
import { type Calculation, formatPlainDateBR } from '../calculation';
import { CalculationWarnings, TrailLines } from '../CalculationTrail';
import type { LivePreview } from './useLivePreview';

function CalendarIcon() {
    return (
        <svg
            viewBox="0 0 24 24"
            className="size-6"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <path d="M5 6.5h14v13H5zM5 10.5h14M8.5 4v3.5m7-3.5v3.5" />
        </svg>
    );
}

/** An outline until there is a day to show. */
function FatalBlock({ date }: { date: string | null }) {
    return (
        <span
            aria-hidden="true"
            className={cn(
                'grid size-[4.5rem] shrink-0 place-items-center rounded-card border transition-colors duration-300',
                date
                    ? 'border-transparent bg-danger-subtle text-danger-emphasis'
                    : 'border-dashed border-border-strong text-foreground-muted',
            )}
        >
            <Swap value={date}>
                {date ? (
                    <span className="grid justify-items-center gap-1.5 leading-none">
                        <span className="text-[1.75rem] font-semibold tabular-nums">{Number(date.slice(8, 10))}</span>
                        <span className="text-[0.8125rem]">{shortMonth(date)}</span>
                    </span>
                ) : (
                    <CalendarIcon />
                )}
            </Swap>
        </span>
    );
}

/** The date the form is about, or what it still needs to find it. */
function FatalDay({ date, waiting }: { date: string | null; waiting: string }) {
    return (
        <div className="flex items-center gap-4">
            <FatalBlock date={date} />
            <div className="min-w-0">
                <p className="text-[0.8125rem] text-foreground-muted">Prazo fatal</p>
                <Swap value={date ?? waiting}>
                    {date ? (
                        <span className="grid">
                            <span className="text-2xl leading-tight font-semibold tracking-tight tabular-nums">
                                {formatPlainDateBR(date)}
                            </span>
                            <span className="text-[0.8125rem] text-foreground-muted">{weekdayName(date)}</span>
                        </span>
                    ) : (
                        <span className="mt-0.5 text-sm">{waiting}</span>
                    )}
                </Swap>
            </div>
        </div>
    );
}

function InternalDay({ date }: { date: string }) {
    return (
        <Reveal className="flex items-center gap-4">
            <span aria-hidden="true" className="grid w-[4.5rem] shrink-0 justify-items-center">
                <Swap value={date}>
                    <DateBlock date={date} tone="warning" />
                </Swap>
            </span>
            <div className="min-w-0">
                <p className="text-[0.8125rem] text-foreground-muted">Prazo interno</p>
                <p className="text-sm font-semibold tabular-nums">
                    <Swap value={date}>{formatPlainDateBR(date)}</Swap>
                </p>
            </div>
        </Reveal>
    );
}

function Explanation({ calculation }: { calculation: Calculation }) {
    return (
        <div className="w-full space-y-5 border-t border-border px-5 pt-5 pb-6">
            <CalculationWarnings warnings={calculation.warnings} />
            <TrailLines calculation={calculation} />
        </div>
    );
}

/** What stands under the dates: how they were counted, or why they could not be. */
function Below({ error, calculation }: { error: string | null; calculation: Calculation | null }) {
    const told = calculation ? JSON.stringify([calculation.trail, calculation.warnings]) : error;
    return (
        <SmoothHeight>
            {/* Never quite empty: a height that falls to zero is not followed, it would cut off. */}
            <div className="flex min-h-px">
                <Swap value={told} className="w-full [&>span]:w-full">
                    {calculation && <Explanation calculation={calculation} />}
                    {error && (
                        <Notice tone="danger" role="alert" className="mx-5 mb-5 w-full">
                            {error}
                        </Notice>
                    )}
                </Swap>
            </div>
        </SmoothHeight>
    );
}

function PanelTitle({ busy }: { busy: boolean }) {
    return (
        <div className="mb-4 flex items-baseline justify-between gap-3">
            <h2 id="preview-title" className="text-[1.0625rem] leading-snug font-semibold">
                Prévia do cálculo
            </h2>
            <span
                aria-hidden={!busy}
                className={cn('text-xs text-foreground-muted transition-opacity duration-200', !busy && 'opacity-0')}
            >
                Recalculando…
            </span>
        </div>
    );
}

/**
 * The deadline that takes shape beside the form. Its dates stay in sight while the page scrolls; an
 * old result waits dimmed until the next one takes its place.
 */
export function PreviewPanel({ preview, busy, missing }: LivePreview & { missing: string | null }) {
    const calculation = preview.ready && 'calculation' in preview ? preview.calculation : null;
    const error = preview.ready && 'error' in preview ? preview.error : null;
    const old = busy && preview.ready;
    const dimmed = cn('transition-opacity duration-300', old && 'opacity-50');
    const waiting = missing ?? (error ? 'Sem data.' : 'Calculando…');
    const corners = preview.ready ? 'rounded-t-card' : 'rounded-card';
    return (
        <section
            aria-labelledby="preview-title"
            data-surface="solid"
            className="rounded-card border border-border bg-surface text-foreground shadow-elev-1 xl:sticky xl:top-20"
        >
            <div className={cn('bg-surface p-5 xl:sticky xl:top-16 xl:z-10', corners)}>
                <PanelTitle busy={old} />
                <div aria-live="polite" aria-atomic="true" aria-busy={old} className={cn('space-y-3.5', dimmed)}>
                    <FatalDay date={calculation?.fatal_date ?? null} waiting={waiting} />
                    {calculation && <InternalDay date={calculation.soft_date} />}
                </div>
            </div>
            <div className={dimmed}>
                <Below error={error} calculation={calculation} />
            </div>
        </section>
    );
}
