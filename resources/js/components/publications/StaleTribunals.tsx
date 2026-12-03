import { formatPlainDateBR } from '../deadlines/CalculationTrail';

/** A tribunal of the firm's active cases without a DJEN batch for N business days (#90). */
export interface StaleTribunal {
    acronym: string;
    name: string;
    last_sent_on: string | null;
    business_days_without_batch: number | null;
    active_cases: number;
}

function describe(tribunal: StaleTribunal): string {
    if (!tribunal.last_sent_on) {
        return 'não aparece na lista de tribunais do DJEN';
    }
    const days = tribunal.business_days_without_batch ?? 0;
    return `último envio ao DJEN em ${formatPlainDateBR(tribunal.last_sent_on)} (${days} ${
        days === 1 ? 'dia útil' : 'dias úteis'
    } sem lote)`;
}

/** Warning shown in the publications inbox and on the dashboard. Renders nothing when every tribunal is fresh. */
export default function StaleTribunals({
    tribunals,
    compact = false,
}: {
    tribunals: StaleTribunal[];
    compact?: boolean;
}) {
    if (tribunals.length === 0) {
        return null;
    }

    return (
        <section
            aria-labelledby="stale-tribunals-title"
            className={`rounded-xl border border-amber-300 bg-amber-50 p-5 ${compact ? 'mt-6 max-w-3xl' : 'mb-6'}`}
        >
            <h2 id="stale-tribunals-title" className="text-base font-semibold text-amber-950">
                Tribunais sem publicações recentes no DJEN ({tribunals.length})
            </h2>
            <p className="mt-1 text-sm text-amber-900">
                Estes tribunais têm processos ativos do escritório, mas não enviam lotes ao DJEN há alguns dias úteis.
                Intimações podem estar faltando: confira diretamente no tribunal.
            </p>
            <ul className="mt-3 space-y-1 text-sm text-slate-800">
                {tribunals.map((tribunal) => (
                    <li key={tribunal.acronym}>
                        <strong>{tribunal.acronym}</strong>
                        {tribunal.name !== tribunal.acronym && (
                            <span className="text-slate-600"> — {tribunal.name}</span>
                        )}
                        : {describe(tribunal)} · {tribunal.active_cases}{' '}
                        {tribunal.active_cases === 1 ? 'processo ativo' : 'processos ativos'}
                    </li>
                ))}
            </ul>
        </section>
    );
}
