import { Head, Link, router, usePage } from '@inertiajs/react';
import CalculationTrail, {
    formatPlainDateBR,
    type Calculation,
} from '../../../../components/deadlines/CalculationTrail';
import PendingReviews, { type DeadlineReviewRow } from '../../../../components/deadlines/PendingReviews';
import PublicationReviews, {
    PublicationReviewWarning,
    type PublicationReviewRow,
} from '../../../../components/deadlines/PublicationReviews';
import ErpLayout from '../../../../layouts/ErpLayout';

type Urgency = 'overdue' | 'today' | 'upcoming' | 'later';

interface DeadlineRow {
    id: number;
    title: string;
    kind: string;
    legal_case_id: number;
    case_title: string;
    case_number: string | null;
    assignee_name: string | null;
    soft_deadline: string;
    fatal_deadline: string;
    urgency: Urgency;
    calculation: Calculation | null;
}

interface Option {
    id: number;
    title?: string;
    name?: string;
    case_number?: string | null;
}

interface Props {
    firm: { id: number; name: string };
    deadlines: DeadlineRow[];
    cases: Option[];
    members: Option[];
    filters: { assignee_id: number | null; legal_case_id: number | null };
    today: string;
    can_manage: boolean;
    reviews: DeadlineReviewRow[];
    publication_reviews: PublicationReviewRow[];
}

const URGENCY: Record<Urgency, { label: string; row: string; badge: string }> = {
    overdue: { label: 'Vencido', row: 'bg-red-50', badge: 'bg-red-100 text-red-800' },
    today: { label: 'Vence hoje', row: 'bg-amber-50', badge: 'bg-amber-100 text-amber-900' },
    upcoming: { label: 'Próximos 5 dias úteis', row: '', badge: 'bg-yellow-100 text-yellow-900' },
    later: { label: 'No prazo', row: '', badge: 'bg-slate-100 text-slate-700' },
};

function publicationReviewFor(reviews: PublicationReviewRow[], deadlineId: number) {
    const review = reviews.find((r) => r.deadline_id === deadlineId);
    return { reviewId: review?.id, kind: review?.kind };
}

const KIND_LABEL: Record<string, string> = {
    procedural: 'Processual',
    substantive: 'Material',
};

export default function DeadlinesIndex({
    firm,
    deadlines,
    cases,
    members,
    filters,
    today,
    can_manage,
    reviews,
    publication_reviews,
}: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;

    const applyFilter = (key: 'assignee_id' | 'legal_case_id', value: string) => {
        const next = { ...filters, [key]: value === '' ? null : Number(value) };
        const query = Object.fromEntries(Object.entries(next).filter(([, v]) => v !== null)) as Record<string, number>;
        router.get('/erp/juridico/prazos', query, { preserveState: true, replace: true });
    };

    const complete = (deadline: DeadlineRow) => {
        if (window.confirm(`Marcar "${deadline.title}" como cumprido?`)) {
            router.post(`/erp/juridico/prazos/${deadline.id}/conclusao`);
        }
    };

    return (
        <ErpLayout firmName={firm.name} title="Prazos">
            <Head title="Prazos — ActaZ" />

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}

            <PendingReviews reviews={reviews} canManage={can_manage} />
            <PublicationReviews reviews={publication_reviews} />

            <div className="mb-6 flex flex-wrap items-end gap-4">
                <div>
                    <label htmlFor="filter-assignee" className="block text-sm font-medium text-slate-700">
                        Responsável
                    </label>
                    <select
                        id="filter-assignee"
                        value={filters.assignee_id ?? ''}
                        onChange={(e) => applyFilter('assignee_id', e.target.value)}
                        className="mt-1 rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-sm focus-visible:outline-2 focus-visible:outline-indigo-600"
                    >
                        <option value="">Todos</option>
                        {members.map((m) => (
                            <option key={m.id} value={m.id}>
                                {m.name}
                            </option>
                        ))}
                    </select>
                </div>
                <div>
                    <label htmlFor="filter-case" className="block text-sm font-medium text-slate-700">
                        Processo
                    </label>
                    <select
                        id="filter-case"
                        value={filters.legal_case_id ?? ''}
                        onChange={(e) => applyFilter('legal_case_id', e.target.value)}
                        className="mt-1 max-w-xs rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-sm focus-visible:outline-2 focus-visible:outline-indigo-600"
                    >
                        <option value="">Todos</option>
                        {cases.map((c) => (
                            <option key={c.id} value={c.id}>
                                {c.case_number ? `${c.case_number} — ${c.title}` : c.title}
                            </option>
                        ))}
                    </select>
                </div>
                <p className="text-sm text-slate-500">Hoje: {formatPlainDateBR(today)}</p>
                {can_manage && (
                    <Link
                        href="/erp/juridico/prazos/novo"
                        className="ml-auto rounded-md bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600"
                    >
                        Novo prazo
                    </Link>
                )}
            </div>

            {deadlines.length === 0 ? (
                <div className="rounded-xl border border-dashed border-slate-300 bg-white px-6 py-12 text-center text-sm text-slate-600">
                    Nenhum prazo em aberto.
                </div>
            ) : (
                <div className="overflow-x-auto rounded-xl border border-slate-200 bg-white">
                    <table className="min-w-full divide-y divide-slate-200 text-sm">
                        <caption className="sr-only">Prazos em aberto ordenados pelo prazo fatal</caption>
                        <thead className="bg-slate-50 text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                            <tr>
                                <th scope="col" className="px-4 py-3">
                                    Prazo fatal
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Prazo interno
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Prazo
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Processo
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Responsável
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
                            {deadlines.map((deadline) => {
                                const urgency = URGENCY[deadline.urgency];
                                return (
                                    <tr key={deadline.id} className={`align-top ${urgency.row}`}>
                                        <td className="px-4 py-3 font-semibold tabular-nums text-slate-900">
                                            {formatPlainDateBR(deadline.fatal_deadline)}
                                        </td>
                                        <td className="px-4 py-3 tabular-nums text-slate-700">
                                            {formatPlainDateBR(deadline.soft_deadline)}
                                        </td>
                                        <td className="px-4 py-3">
                                            <p className="font-medium text-slate-900">{deadline.title}</p>
                                            <p className="text-xs text-slate-500">
                                                {KIND_LABEL[deadline.kind] ?? deadline.kind}
                                            </p>
                                            <PublicationReviewWarning
                                                {...publicationReviewFor(publication_reviews, deadline.id)}
                                            />
                                            {deadline.calculation && (
                                                <details className="mt-2">
                                                    <summary className="cursor-pointer text-xs font-medium text-indigo-700 focus-visible:outline-2 focus-visible:outline-indigo-600">
                                                        Memória de cálculo
                                                    </summary>
                                                    <div className="mt-2 max-w-xl">
                                                        <CalculationTrail calculation={deadline.calculation} />
                                                    </div>
                                                </details>
                                            )}
                                        </td>
                                        <td className="px-4 py-3">
                                            <Link
                                                href={`/erp/juridico/cases/${deadline.legal_case_id}`}
                                                className="text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                                            >
                                                {deadline.case_number ?? deadline.case_title}
                                            </Link>
                                            {deadline.case_number && (
                                                <p className="text-xs text-slate-500">{deadline.case_title}</p>
                                            )}
                                        </td>
                                        <td className="px-4 py-3 text-slate-700">{deadline.assignee_name ?? '—'}</td>
                                        <td className="px-4 py-3">
                                            <span
                                                className={`inline-flex rounded-full px-2.5 py-0.5 text-xs font-medium ${urgency.badge}`}
                                            >
                                                {urgency.label}
                                            </span>
                                        </td>
                                        {can_manage && (
                                            <td className="px-4 py-3 text-right">
                                                <button
                                                    type="button"
                                                    onClick={() => complete(deadline)}
                                                    className="rounded-md border border-slate-300 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-indigo-600"
                                                >
                                                    Marcar como cumprido
                                                </button>
                                            </td>
                                        )}
                                    </tr>
                                );
                            })}
                        </tbody>
                    </table>
                </div>
            )}
        </ErpLayout>
    );
}
