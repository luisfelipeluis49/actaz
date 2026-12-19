import { cn } from '../ui';

export interface TrailStep {
    date: string;
    kind: string;
    description: string;
    legal_basis: string | null;
}

export interface CalculationWarning {
    code: string;
    message: string;
}

export interface Calculation {
    fatal_date: string;
    soft_date: string;
    start_date: string;
    publication_date: string | null;
    effective_length: number;
    trail: TrailStep[];
    warnings: CalculationWarning[];
    rule_version: string;
}

/** Formats a plain `yyyy-MM-dd` date as `dd/MM/yyyy` without timezone shifts (deadline dates have no time of day). */
export function formatPlainDateBR(isoDate: string): string {
    const [year, month, day] = isoDate.split('-');
    if (!year || !month || !day) {
        return isoDate;
    }
    return `${day}/${month}/${year}`;
}

const STEP_STYLES: Record<string, string> = {
    fatal: 'font-semibold text-danger',
    soft_target: 'font-medium text-warning',
    skipped: 'text-foreground-muted',
    suspended: 'text-foreground-muted',
    postponed: 'text-info',
};

export function CalculationWarnings({ warnings }: { warnings: CalculationWarning[] }) {
    if (warnings.length === 0) {
        return null;
    }

    return (
        <ul className="space-y-2" aria-label="Avisos do cálculo">
            {warnings.map((warning) => (
                <li
                    key={warning.code}
                    className="rounded-control border border-warning bg-warning-subtle px-3 py-2 text-sm text-warning-emphasis"
                >
                    {warning.message}
                </li>
            ))}
        </ul>
    );
}

function CalculationSummary({ calculation }: { calculation: Calculation }) {
    return (
        <dl className="grid grid-cols-2 gap-3 text-sm sm:grid-cols-4">
            <div>
                <dt className="text-foreground-muted">Prazo fatal</dt>
                <dd className="font-semibold text-danger tabular-nums">{formatPlainDateBR(calculation.fatal_date)}</dd>
            </div>
            <div>
                <dt className="text-foreground-muted">Prazo interno</dt>
                <dd className="font-medium text-warning tabular-nums">{formatPlainDateBR(calculation.soft_date)}</dd>
            </div>
            <div>
                <dt className="text-foreground-muted">Publicação</dt>
                <dd>{calculation.publication_date ? formatPlainDateBR(calculation.publication_date) : '—'}</dd>
            </div>
            <div>
                <dt className="text-foreground-muted">Duração efetiva</dt>
                <dd>{calculation.effective_length}</dd>
            </div>
        </dl>
    );
}

export default function CalculationTrail({ calculation }: { calculation: Calculation }) {
    return (
        <div className="space-y-3 text-foreground">
            <CalculationSummary calculation={calculation} />

            <CalculationWarnings warnings={calculation.warnings} />

            <ol className="space-y-1 text-sm" aria-label="Memória de cálculo">
                {calculation.trail.map((step, index) => (
                    <li key={`${step.date}-${index}`} className={STEP_STYLES[step.kind] ?? 'text-foreground'}>
                        <span className="tabular-nums">{formatPlainDateBR(step.date)}</span> — {step.description}
                        {step.legal_basis ? <span className="text-foreground-muted"> ({step.legal_basis})</span> : null}
                    </li>
                ))}
            </ol>

            <p className="text-xs text-foreground-muted">
                Cálculo determinístico, versão das regras {calculation.rule_version}. Confira sempre a intimação
                original.
            </p>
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
            <div className={cn('mt-2', narrow && 'max-w-xl')}>
                <CalculationTrail calculation={calculation} />
            </div>
        </details>
    );
}
