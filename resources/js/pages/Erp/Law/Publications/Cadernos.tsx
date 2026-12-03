import { Head, Link } from '@inertiajs/react';
import { formatPlainDateBR } from '../../../../components/deadlines/CalculationTrail';
import { formatDateBR } from '../../../../i18n/pt-BR';
import ErpLayout from '../../../../layouts/ErpLayout';

interface CadernoRun {
    id: number;
    tribunal: string;
    caderno_date: string;
    caderno_version: number | null;
    status: 'ok' | 'empty' | 'hash_mismatch' | 'failed';
    items_scanned: number;
    items_matched: number;
    matched_by_cnj: number;
    matched_by_oab: number;
    items_already_imported: number;
    items_missed: number;
    bytes: number;
    duration_ms: number;
    hash_ok: boolean | null;
    error: string | null;
    started_at: string;
}

const STATUS: Record<CadernoRun['status'], { label: string; badge: string }> = {
    ok: { label: 'Concluída', badge: 'bg-emerald-100 text-emerald-800' },
    empty: { label: 'Sem comunicações', badge: 'bg-slate-100 text-slate-700' },
    hash_mismatch: { label: 'Hash divergente', badge: 'bg-red-100 text-red-800' },
    failed: { label: 'Falhou', badge: 'bg-red-100 text-red-800' },
};

const number = new Intl.NumberFormat('pt-BR');

function megabytes(bytes: number): string {
    return `${new Intl.NumberFormat('pt-BR', { maximumFractionDigits: 1 }).format(bytes / (1024 * 1024))} MB`;
}

export default function Cadernos({ firm, runs }: { firm: { id: number; name: string }; runs: CadernoRun[] }) {
    return (
        <ErpLayout firmName={firm.name} title="Reconciliação dos cadernos do DJEN">
            <Head title="Reconciliação dos cadernos — ActaZ" />

            <p className="mb-4 text-sm">
                <Link
                    href="/erp/juridico/publicacoes"
                    className="text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                >
                    ← Voltar para Publicações
                </Link>
            </p>
            <p className="mb-6 max-w-3xl text-sm text-slate-600">
                Todo dia útil, o caderno do DJEN de cada tribunal com processos ativos do escritório é baixado, tem o
                SHA-256 conferido e é lido em fluxo. Guardamos apenas as comunicações dos processos e das inscrições na
                OAB do escritório; as demais são descartadas na leitura. &quot;Perdidas&quot; são as que as consultas
                diárias não tinham trazido e foram importadas agora.
            </p>

            {runs.length === 0 ? (
                <div className="rounded-xl border border-dashed border-slate-300 bg-white px-6 py-12 text-center text-sm text-slate-600">
                    Nenhuma reconciliação executada ainda.
                </div>
            ) : (
                <div className="overflow-x-auto rounded-xl border border-slate-200 bg-white">
                    <table className="min-w-full divide-y divide-slate-200 text-sm">
                        <caption className="sr-only">
                            Execuções da reconciliação, da mais recente para a mais antiga
                        </caption>
                        <thead className="bg-slate-50 text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                            <tr>
                                <th scope="col" className="px-4 py-3">
                                    Caderno
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Situação
                                </th>
                                <th scope="col" className="px-4 py-3 text-right">
                                    Lidas
                                </th>
                                <th scope="col" className="px-4 py-3 text-right">
                                    Do escritório (CNJ / OAB)
                                </th>
                                <th scope="col" className="px-4 py-3 text-right">
                                    Já importadas
                                </th>
                                <th scope="col" className="px-4 py-3 text-right">
                                    Perdidas
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Arquivo
                                </th>
                            </tr>
                        </thead>
                        <tbody className="divide-y divide-slate-200">
                            {runs.map((run) => (
                                <tr key={run.id} className="align-top">
                                    <td className="px-4 py-3">
                                        <p className="font-medium text-slate-900">{run.tribunal}</p>
                                        <p className="text-xs text-slate-500">
                                            {formatPlainDateBR(run.caderno_date)}
                                            {run.caderno_version !== null && ` · versão ${run.caderno_version}`}
                                        </p>
                                    </td>
                                    <td className="px-4 py-3">
                                        <span
                                            className={`inline-flex rounded-full px-2.5 py-0.5 text-xs font-medium ${STATUS[run.status].badge}`}
                                        >
                                            {STATUS[run.status].label}
                                        </span>
                                        {run.error && <p className="mt-1 text-xs text-red-700">{run.error}</p>}
                                        <p className="mt-1 text-xs text-slate-500">{formatDateBR(run.started_at)}</p>
                                    </td>
                                    <td className="px-4 py-3 text-right tabular-nums">
                                        {number.format(run.items_scanned)}
                                    </td>
                                    <td className="px-4 py-3 text-right tabular-nums">
                                        {number.format(run.items_matched)} ({run.matched_by_cnj} / {run.matched_by_oab})
                                    </td>
                                    <td className="px-4 py-3 text-right tabular-nums">
                                        {number.format(run.items_already_imported)}
                                    </td>
                                    <td
                                        className={`px-4 py-3 text-right font-semibold tabular-nums ${
                                            run.items_missed > 0 ? 'text-red-800' : 'text-slate-900'
                                        }`}
                                    >
                                        {number.format(run.items_missed)}
                                    </td>
                                    <td className="px-4 py-3 text-xs text-slate-600">
                                        {megabytes(run.bytes)} · {number.format(Math.round(run.duration_ms / 1000))} s
                                        <br />
                                        SHA-256: {run.hash_ok === null ? '—' : run.hash_ok ? 'conferido' : 'divergente'}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}
        </ErpLayout>
    );
}
