import { cn, Notice } from '../ui';
import {
    type Calculation,
    type CalculationWarning,
    dateRange,
    formatPlainDateBR,
    runsOf,
    type TrailRun,
} from './calculation';

export { type Calculation, type CalculationWarning, formatPlainDateBR, type TrailStep } from './calculation';

const QUIET = { mark: 'bg-border-strong', text: 'text-foreground-muted' };
const MILESTONE = { mark: 'bg-surface ring-2 ring-inset ring-accent', text: 'text-foreground' };

/** The mark and the weight of each kind of step; the words carry the meaning. */
const LOOKS: Record<string, { mark: string; text: string }> = {
    trigger: MILESTONE,
    publication: MILESTONE,
    start_day: MILESTONE,
    counted: { mark: 'bg-accent', text: 'text-foreground' },
    skipped: QUIET,
    suspended: QUIET,
    postponed: { mark: 'bg-info', text: 'text-info-emphasis' },
    doubled: { mark: 'bg-info', text: 'text-info-emphasis' },
    fatal: { mark: 'bg-danger', text: 'font-semibold text-danger-emphasis' },
    soft_target: { mark: 'bg-warning', text: 'font-medium text-warning-emphasis' },
};

export function CalculationWarnings({ warnings }: { warnings: CalculationWarning[] }) {
    if (warnings.length === 0) {
        return null;
    }

    return (
        <Notice tone="warning">
            <ul className="space-y-2 text-[0.8125rem] leading-relaxed" aria-label="Avisos do cálculo">
                {warnings.map((warning) => (
                    <li key={warning.code}>{warning.message}</li>
                ))}
            </ul>
        </Notice>
    );
}

const sentence = (text: string) => text.charAt(0).toLocaleUpperCase('pt-BR') + text.slice(1);

/** One line of the count. In a wide place the articles of law get their own column, in a narrow one they follow the text. */
function Run({ run }: { run: TrailRun }) {
    const look = LOOKS[run.kind] ?? LOOKS.counted;
    return (
        <li className="relative grid grid-cols-[0.5rem_minmax(0,1fr)] gap-x-4 pb-3 text-[0.8125rem] leading-5 before:absolute before:top-4 before:-bottom-1 before:left-[0.21875rem] before:w-px before:bg-border-strong/60 last:pb-0 last:before:hidden @md:grid-cols-[0.5rem_9rem_minmax(0,1fr)] @3xl:grid-cols-[0.5rem_9rem_minmax(0,1fr)_minmax(0,17rem)]">
            <span aria-hidden="true" className={cn('relative mt-1.5 size-2 rounded-full', look.mark)} />
            <span className="text-foreground-muted tabular-nums">{dateRange(run.from, run.to)}</span>
            <div className="col-start-2 @md:col-start-3 @3xl:contents">
                {/* The first space stays with the text, so an article that wraps starts at the margin. */}
                <span className={look.text}>{sentence(run.text)}&nbsp;</span>{' '}
                {run.basis && <span className="text-xs leading-5 text-foreground-muted">{run.basis}</span>}
            </div>
        </li>
    );
}

/** The days of the count, from the event to the due date, each with its article of law. */
export function TrailLines({ calculation }: { calculation: Calculation }) {
    return (
        <div className="@container space-y-4">
            <ol aria-label="Memória de cálculo">
                {runsOf(calculation.trail).map((run, index) => (
                    <Run key={`${run.kind}-${run.from}-${index}`} run={run} />
                ))}
            </ol>
            <p className="text-xs leading-relaxed text-foreground-muted">
                Cálculo determinístico, versão das regras {calculation.rule_version}. Confira sempre a intimação
                original.
            </p>
        </div>
    );
}

function CalculationSummary({ calculation }: { calculation: Calculation }) {
    const { fatal_date, soft_date, publication_date, effective_length } = calculation;
    const items = [
        { label: 'Prazo fatal', value: formatPlainDateBR(fatal_date), strong: true },
        { label: 'Prazo interno', value: formatPlainDateBR(soft_date), strong: true },
        {
            label: 'Publicação',
            value: publication_date ? formatPlainDateBR(publication_date) : '—',
            strong: Boolean(publication_date),
        },
        { label: 'Duração efetiva', value: effective_length, strong: false },
    ];
    // The columns follow the width of the panel, not of the window, and a date never breaks in two (#426).
    return (
        <dl className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,7rem),1fr))] gap-x-6 gap-y-4">
            {items.map(({ label, value, strong }) => (
                <div key={label}>
                    <dt className="text-[0.8125rem] text-foreground-muted">{label}</dt>
                    <dd className={cn('mt-0.5 text-sm whitespace-nowrap tabular-nums', strong && 'font-semibold')}>
                        {value}
                    </dd>
                </div>
            ))}
        </dl>
    );
}

export default function CalculationTrail({ calculation }: { calculation: Calculation }) {
    return (
        <div className="space-y-5 text-foreground">
            <CalculationSummary calculation={calculation} />
            <CalculationWarnings warnings={calculation.warnings} />
            <TrailLines calculation={calculation} />
        </div>
    );
}

/** Collapsible "Memória de cálculo" block: summary toggle plus the solid calculation trail. */
export function CalculationDetails({
    calculation,
    summary = 'Memória de cálculo',
    className = 'mt-2',
    narrow = true,
}: {
    calculation: Calculation;
    summary?: string;
    className?: string;
    narrow?: boolean;
}) {
    return (
        <details className={className}>
            <summary className="ax-focus-ring cursor-pointer rounded-sm text-xs font-medium text-primary">
                {summary}
            </summary>
            <div className={cn('mt-3', narrow && 'max-w-xl')}>
                <CalculationTrail calculation={calculation} />
            </div>
        </details>
    );
}
