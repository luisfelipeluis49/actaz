import { Head, Link, router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import {
    APPLIES_TO_LABEL,
    ENTRY_TYPE_LABEL,
    STATUS_LABEL,
    formatPeriod,
    type CalendarEntryRow,
    type CourtOption,
} from '../../../../components/calendar/types';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    entries: CalendarEntryRow[];
    courts: CourtOption[];
    filters: { court_id: number | null; year: number | null };
    pending_suggestions: number;
    can_manage: boolean;
}

const control =
    'mt-1 rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-sm focus-visible:outline-2 focus-visible:outline-indigo-600';

export default function CalendarIndex({ firm, entries, courts, filters, pending_suggestions, can_manage }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;
    const [revoking, setRevoking] = useState<CalendarEntryRow | null>(null);
    const [reason, setReason] = useState('');
    const [reasonError, setReasonError] = useState<string | null>(null);
    const tribunals = courts.filter((c) => c.court_unit_id === null);
    const year = filters.year ?? new Date().getFullYear();

    const applyFilter = (next: { court_id?: number | null; year?: number }) => {
        const query = { court_id: filters.court_id, year, ...next };
        router.get(
            '/erp/juridico/calendario',
            Object.fromEntries(Object.entries(query).filter(([, v]) => v !== null && v !== undefined)) as Record<
                string,
                number
            >,
            { preserveState: true, replace: true },
        );
    };

    const revoke = () => {
        if (!revoking) {
            return;
        }
        if (reason.trim() === '') {
            setReasonError('Informe o motivo da revogação.');
            return;
        }
        router.post(
            `/erp/juridico/calendario/${revoking.id}/revogacao`,
            { reason },
            {
                onSuccess: () => {
                    setRevoking(null);
                    setReason('');
                    setReasonError(null);
                },
                onError: (errors) => setReasonError(errors.reason ?? 'Não foi possível revogar.'),
            },
        );
    };

    return (
        <ErpLayout firmName={firm.name} title="Calendário forense">
            <Head title="Calendário forense — ActaZ" />

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}

            <p className="mb-6 max-w-3xl text-sm text-slate-600">
                Feriados nacionais (Leis 662/1949, 6.802/1980 e 14.759/2023), os feriados da Justiça Federal (Lei
                5.010/1966, Art. 62) e a suspensão de 20/12 a 20/01 (Art. 220 CPC) são aplicados automaticamente. Aqui
                ficam os feriados, suspensões e indisponibilidades de cada tribunal, sempre com o ato e a fonte. Dados
                de referência do ActaZ são somente leitura; as entradas do escritório valem só para o escritório.
            </p>

            <div className="mb-6 flex flex-wrap items-end gap-4">
                <div>
                    <label htmlFor="filter-court" className="block text-sm font-medium text-slate-700">
                        Tribunal
                    </label>
                    <select
                        id="filter-court"
                        value={filters.court_id ?? ''}
                        onChange={(e) =>
                            applyFilter({ court_id: e.target.value === '' ? null : Number(e.target.value) })
                        }
                        className={control}
                    >
                        <option value="">Todos</option>
                        {tribunals.map((c) => (
                            <option key={c.court_id} value={c.court_id}>
                                {c.label}
                            </option>
                        ))}
                    </select>
                </div>
                <div>
                    <label htmlFor="filter-year" className="block text-sm font-medium text-slate-700">
                        Ano
                    </label>
                    <select
                        id="filter-year"
                        value={year}
                        onChange={(e) => applyFilter({ year: Number(e.target.value) })}
                        className={control}
                    >
                        {[year - 1, year, year + 1, year + 2]
                            .filter((y, i, all) => all.indexOf(y) === i)
                            .map((y) => (
                                <option key={y} value={y}>
                                    {y}
                                </option>
                            ))}
                    </select>
                </div>
                <Link
                    href="/erp/juridico/calendario/sugestoes"
                    className="text-sm font-medium text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                >
                    Sugestões pendentes ({pending_suggestions})
                </Link>
                {can_manage && (
                    <Link
                        href="/erp/juridico/calendario/novo"
                        className="ml-auto rounded-md bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600"
                    >
                        Nova entrada
                    </Link>
                )}
            </div>

            {entries.length === 0 ? (
                <div className="rounded-xl border border-dashed border-slate-300 bg-white px-6 py-12 text-center text-sm text-slate-600">
                    Nenhuma entrada para o filtro selecionado.
                </div>
            ) : (
                <div className="overflow-x-auto rounded-xl border border-slate-200 bg-white">
                    <table className="min-w-full divide-y divide-slate-200 text-sm">
                        <caption className="sr-only">Entradas do calendário forense em {year}</caption>
                        <thead className="bg-slate-50 text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                            <tr>
                                <th scope="col" className="px-4 py-3">
                                    Período
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Entrada
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Alcance
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Fundamento e fonte
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Situação
                                </th>
                                {can_manage && (
                                    <th scope="col" className="px-4 py-3">
                                        <span className="sr-only">Ações</span>
                                    </th>
                                )}
                            </tr>
                        </thead>
                        <tbody className="divide-y divide-slate-200">
                            {entries.map((entry) => (
                                <tr key={entry.id} className="align-top">
                                    <td className="px-4 py-3 tabular-nums text-slate-900">{formatPeriod(entry)}</td>
                                    <td className="px-4 py-3">
                                        <p className="font-medium text-slate-900">{entry.title}</p>
                                        <p className="text-xs text-slate-500">
                                            {ENTRY_TYPE_LABEL[entry.entry_type]} · {APPLIES_TO_LABEL[entry.applies_to]}
                                        </p>
                                    </td>
                                    <td className="px-4 py-3 text-slate-700">
                                        {entry.scope_label}
                                        <p className="text-xs text-slate-500">
                                            {entry.is_global ? 'Referência ActaZ' : 'Do escritório'} · revisão{' '}
                                            {entry.revision}
                                        </p>
                                    </td>
                                    <td className="px-4 py-3 text-slate-700">
                                        {entry.legal_basis}
                                        {entry.source_url && (
                                            <p>
                                                <a
                                                    href={entry.source_url}
                                                    target="_blank"
                                                    rel="noreferrer noopener"
                                                    className="text-xs text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                                                >
                                                    Fonte oficial<span className="sr-only"> (abre em nova aba)</span>
                                                </a>
                                            </p>
                                        )}
                                        {entry.change_reason && (
                                            <p className="text-xs text-slate-500">Motivo: {entry.change_reason}</p>
                                        )}
                                    </td>
                                    <td className="px-4 py-3">
                                        <span
                                            className={`inline-flex rounded-full px-2.5 py-0.5 text-xs font-medium ${STATUS_LABEL[entry.status].badge}`}
                                        >
                                            {STATUS_LABEL[entry.status].label}
                                        </span>
                                    </td>
                                    {can_manage && (
                                        <td className="px-4 py-3 text-right whitespace-nowrap">
                                            {!entry.is_global && entry.status === 'active' && (
                                                <div className="flex justify-end gap-2">
                                                    <Link
                                                        href={`/erp/juridico/calendario/${entry.id}/editar`}
                                                        className="rounded-md border border-slate-300 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-indigo-600"
                                                    >
                                                        Revisar<span className="sr-only"> {entry.title}</span>
                                                    </Link>
                                                    <button
                                                        type="button"
                                                        onClick={() => setRevoking(entry)}
                                                        className="rounded-md border border-red-300 px-3 py-1.5 text-xs font-medium text-red-700 hover:bg-red-50 focus-visible:outline-2 focus-visible:outline-red-600"
                                                    >
                                                        Revogar<span className="sr-only"> {entry.title}</span>
                                                    </button>
                                                </div>
                                            )}
                                        </td>
                                    )}
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}

            {revoking && (
                <div
                    role="dialog"
                    aria-modal="true"
                    aria-labelledby="revoke-title"
                    className="fixed inset-0 z-10 flex items-center justify-center bg-slate-900/40 p-4"
                    onKeyDown={(e) => e.key === 'Escape' && setRevoking(null)}
                >
                    <div className="w-full max-w-md space-y-4 rounded-xl bg-white p-6 shadow-xl">
                        <h2 id="revoke-title" className="text-base font-semibold text-slate-900">
                            Revogar “{revoking.title}”
                        </h2>
                        <p className="text-sm text-slate-600">
                            Os prazos abertos afetados não mudam sozinhos: cada novo prazo fatal aparece em Prazos para
                            ser aceito ou descartado.
                        </p>
                        <div>
                            <label htmlFor="revoke-reason" className="block text-sm font-medium text-slate-700">
                                Motivo
                            </label>
                            <textarea
                                id="revoke-reason"
                                autoFocus
                                value={reason}
                                onChange={(e) => setReason(e.target.value)}
                                aria-invalid={Boolean(reasonError)}
                                aria-describedby={reasonError ? 'revoke-reason-error' : undefined}
                                className="mt-1 block w-full rounded-md border border-slate-300 px-3 py-2 text-sm focus-visible:outline-2 focus-visible:outline-indigo-600"
                                rows={3}
                                maxLength={1000}
                            />
                            {reasonError && (
                                <p id="revoke-reason-error" className="mt-1 text-sm text-red-700">
                                    {reasonError}
                                </p>
                            )}
                        </div>
                        <div className="flex justify-end gap-3">
                            <button
                                type="button"
                                onClick={() => setRevoking(null)}
                                className="rounded-md border border-slate-300 px-4 py-2 text-sm text-slate-700 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-indigo-600"
                            >
                                Cancelar
                            </button>
                            <button
                                type="button"
                                onClick={revoke}
                                className="rounded-md bg-red-600 px-4 py-2 text-sm font-medium text-white hover:bg-red-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-red-600"
                            >
                                Revogar entrada
                            </button>
                        </div>
                    </div>
                </div>
            )}
        </ErpLayout>
    );
}
