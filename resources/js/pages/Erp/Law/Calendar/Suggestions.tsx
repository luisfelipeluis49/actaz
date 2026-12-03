import { Head, Link, router, usePage } from '@inertiajs/react';
import {
    APPLIES_TO_LABEL,
    ENTRY_TYPE_LABEL,
    formatPeriod,
    type CalendarEntryRow,
} from '../../../../components/calendar/types';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    suggestions: CalendarEntryRow[];
    can_manage: boolean;
}

const ORIGIN: Record<string, string> = {
    tjsp_json: 'Importado do TJSP',
    seed: 'Dado de referência não confirmado',
};

export default function CalendarSuggestions({ firm, suggestions, can_manage }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;

    const reject = (suggestion: CalendarEntryRow) => {
        const reason = window.prompt(`Rejeitar "${suggestion.title}"? Informe o motivo (opcional):`);
        if (reason !== null) {
            router.post(`/erp/juridico/calendario/sugestoes/${suggestion.id}/rejeicao`, {
                reason: reason.trim() === '' ? null : reason,
            });
        }
    };

    return (
        <ErpLayout firmName={firm.name} title="Sugestões do calendário forense">
            <Head title="Sugestões do calendário — ActaZ" />

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}

            <div className="mb-6 flex flex-wrap items-center gap-4">
                <p className="max-w-3xl text-sm text-slate-600">
                    Sugestões nunca entram no cálculo de prazos. Ao aprovar, você confere a fonte, ajusta o alcance e a
                    entrada passa a valer apenas para o seu escritório.
                </p>
                <Link
                    href="/erp/juridico/calendario"
                    className="ml-auto text-sm font-medium text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                >
                    Voltar ao calendário
                </Link>
            </div>

            {suggestions.length === 0 ? (
                <div className="rounded-xl border border-dashed border-slate-300 bg-white px-6 py-12 text-center text-sm text-slate-600">
                    Nenhuma sugestão pendente.
                </div>
            ) : (
                <ul className="space-y-3">
                    {suggestions.map((s) => (
                        <li key={s.id} className="rounded-xl border border-slate-200 bg-white p-4">
                            <div className="flex flex-wrap items-start gap-4">
                                <div className="min-w-0 flex-1">
                                    <p className="font-medium text-slate-900">{s.title}</p>
                                    <p className="text-sm text-slate-700">
                                        {formatPeriod(s)} · {ENTRY_TYPE_LABEL[s.entry_type]} ·{' '}
                                        {APPLIES_TO_LABEL[s.applies_to]} · {s.scope_label}
                                    </p>
                                    <p className="mt-1 text-xs text-slate-500">
                                        {ORIGIN[s.import_source ?? ''] ?? 'Sugestão'} — {s.legal_basis}
                                        {s.source_url && (
                                            <>
                                                {' '}
                                                <a
                                                    href={s.source_url}
                                                    target="_blank"
                                                    rel="noreferrer noopener"
                                                    className="text-indigo-700 underline underline-offset-2 hover:text-indigo-900 focus-visible:outline-2 focus-visible:outline-indigo-600"
                                                >
                                                    Fonte
                                                    <span className="sr-only"> (abre em nova aba)</span>
                                                </a>
                                            </>
                                        )}
                                    </p>
                                </div>
                                {can_manage && (
                                    <div className="flex gap-2">
                                        <Link
                                            href={`/erp/juridico/calendario/sugestoes/${s.id}/aprovacao`}
                                            className="rounded-md bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600"
                                        >
                                            Conferir e aprovar
                                            <span className="sr-only"> {s.title}</span>
                                        </Link>
                                        <button
                                            type="button"
                                            onClick={() => reject(s)}
                                            className="rounded-md border border-slate-300 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-indigo-600"
                                        >
                                            Rejeitar<span className="sr-only"> {s.title}</span>
                                        </button>
                                    </div>
                                )}
                            </div>
                        </li>
                    ))}
                </ul>
            )}
        </ErpLayout>
    );
}
