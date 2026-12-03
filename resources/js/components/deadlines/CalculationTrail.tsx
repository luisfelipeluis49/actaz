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
    fatal: 'font-semibold text-red-800',
    soft_target: 'font-medium text-amber-800',
    skipped: 'text-slate-500',
    suspended: 'text-slate-500',
    postponed: 'text-indigo-800',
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
                    className="rounded-md border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-900"
                >
                    {warning.message}
                </li>
            ))}
        </ul>
    );
}

export default function CalculationTrail({ calculation }: { calculation: Calculation }) {
    return (
        <div className="space-y-3">
            <dl className="grid grid-cols-2 gap-3 text-sm sm:grid-cols-4">
                <div>
                    <dt className="text-slate-500">Prazo fatal</dt>
                    <dd className="font-semibold text-red-800">{formatPlainDateBR(calculation.fatal_date)}</dd>
                </div>
                <div>
                    <dt className="text-slate-500">Prazo interno</dt>
                    <dd className="font-medium text-amber-800">{formatPlainDateBR(calculation.soft_date)}</dd>
                </div>
                <div>
                    <dt className="text-slate-500">Publicação</dt>
                    <dd>{calculation.publication_date ? formatPlainDateBR(calculation.publication_date) : '—'}</dd>
                </div>
                <div>
                    <dt className="text-slate-500">Duração efetiva</dt>
                    <dd>{calculation.effective_length}</dd>
                </div>
            </dl>

            <CalculationWarnings warnings={calculation.warnings} />

            <ol className="space-y-1 text-sm" aria-label="Memória de cálculo">
                {calculation.trail.map((step, index) => (
                    <li key={`${step.date}-${index}`} className={STEP_STYLES[step.kind] ?? 'text-slate-800'}>
                        <span className="tabular-nums">{formatPlainDateBR(step.date)}</span> — {step.description}
                        {step.legal_basis ? <span className="text-slate-500"> ({step.legal_basis})</span> : null}
                    </li>
                ))}
            </ol>

            <p className="text-xs text-slate-500">
                Cálculo determinístico, versão das regras {calculation.rule_version}. Confira sempre a intimação
                original.
            </p>
        </div>
    );
}
