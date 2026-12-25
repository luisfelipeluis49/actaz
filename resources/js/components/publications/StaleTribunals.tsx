import { formatPlainDateBR } from '../deadlines/CalculationTrail';
import { unreadableText } from '../../i18n/unreadable';
import { Notice } from '../ui';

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

/** Beside that warning: the user's cases that the import cannot search for, as no key opens their number (#519). */
export function UnsearchedCases({ count }: { count: number }) {
    if (count === 0) return null;
    return (
        <Notice tone="warning" title={unreadableText.unsearchedCases(count)} titleAs="h2">
            <p className="mt-1">{unreadableText.unsearchedCasesHelp}</p>
        </Notice>
    );
}

/** Warning of the publications inbox and of Início. Renders nothing when every tribunal is fresh. */
export default function StaleTribunals({ tribunals, className }: { tribunals: StaleTribunal[]; className?: string }) {
    if (tribunals.length === 0) return null;
    return (
        <Notice
            tone="warning"
            title={`Tribunais sem publicações recentes no DJEN (${tribunals.length})`}
            titleAs="h2"
            className={className}
        >
            <p className="mt-1">
                Estes tribunais têm processos ativos do escritório, mas não enviam lotes ao DJEN há alguns dias úteis.
                Intimações podem estar faltando: confira diretamente no tribunal.
            </p>
            <ul className="mt-2 space-y-1">
                {tribunals.map((tribunal) => (
                    <li key={tribunal.acronym}>
                        <strong className="font-semibold">{tribunal.acronym}</strong>
                        {tribunal.name !== tribunal.acronym && ` (${tribunal.name})`}: {describe(tribunal)} ·{' '}
                        {tribunal.active_cases} {tribunal.active_cases === 1 ? 'processo ativo' : 'processos ativos'}
                    </li>
                ))}
            </ul>
        </Notice>
    );
}
