import { router } from '@inertiajs/react';
import CalculationTrail, { formatPlainDateBR, type Calculation } from './CalculationTrail';

export interface DeadlineReviewRow {
    id: number;
    deadline_id: number;
    deadline_title: string;
    case_label: string;
    previous_fatal_deadline: string;
    proposed_fatal_deadline: string;
    previous_soft_deadline: string;
    proposed_soft_deadline: string;
    reason: string;
    calculation: Calculation | null;
}

/** Recalculations proposed after a court calendar change (#25). Nothing changes until a user decides. */
export default function PendingReviews({ reviews, canManage }: { reviews: DeadlineReviewRow[]; canManage: boolean }) {
    if (reviews.length === 0) {
        return null;
    }

    const accept = (review: DeadlineReviewRow) => {
        if (
            window.confirm(
                `Alterar o prazo fatal de "${review.deadline_title}" de ${formatPlainDateBR(review.previous_fatal_deadline)} para ${formatPlainDateBR(review.proposed_fatal_deadline)}?`,
            )
        ) {
            router.post(`/erp/juridico/prazos/revisoes/${review.id}/aceite`);
        }
    };
    const dismiss = (review: DeadlineReviewRow) => {
        if (window.confirm(`Manter o prazo fatal atual de "${review.deadline_title}"?`)) {
            router.post(`/erp/juridico/prazos/revisoes/${review.id}/descarte`);
        }
    };

    return (
        <section
            aria-labelledby="pending-reviews-title"
            className="mb-6 rounded-xl border border-amber-300 bg-amber-50 p-5"
        >
            <h2 id="pending-reviews-title" className="text-base font-semibold text-amber-950">
                Revisões de prazo pendentes ({reviews.length})
            </h2>
            <p className="mt-1 text-sm text-amber-900">
                O calendário forense mudou e o novo cálculo dá outro prazo fatal. Nada foi alterado: confira e aceite ou
                descarte cada proposta.
            </p>
            <ul className="mt-4 space-y-3">
                {reviews.map((review) => {
                    const earlier = review.proposed_fatal_deadline < review.previous_fatal_deadline;
                    return (
                        <li key={review.id} className="rounded-lg border border-amber-200 bg-white p-4">
                            <p className="font-medium text-slate-900">
                                {review.deadline_title} <span className="text-slate-500">— {review.case_label}</span>
                            </p>
                            <p className="mt-1 text-sm">
                                Prazo fatal:{' '}
                                <span className="tabular-nums">
                                    {formatPlainDateBR(review.previous_fatal_deadline)}
                                </span>{' '}
                                →{' '}
                                <strong className={`tabular-nums ${earlier ? 'text-red-800' : 'text-slate-900'}`}>
                                    {formatPlainDateBR(review.proposed_fatal_deadline)}
                                </strong>
                                {earlier && (
                                    <span className="ml-2 text-xs font-semibold text-red-800">(antecipa o prazo)</span>
                                )}
                            </p>
                            <p className="text-xs text-slate-600">
                                Prazo interno: {formatPlainDateBR(review.previous_soft_deadline)} →{' '}
                                {formatPlainDateBR(review.proposed_soft_deadline)}
                            </p>
                            <p className="mt-1 text-sm text-slate-700">{review.reason}</p>
                            {review.calculation && (
                                <details className="mt-2">
                                    <summary className="cursor-pointer text-xs font-medium text-indigo-700 focus-visible:outline-2 focus-visible:outline-indigo-600">
                                        Nova memória de cálculo
                                    </summary>
                                    <div className="mt-2 max-w-xl">
                                        <CalculationTrail calculation={review.calculation} />
                                    </div>
                                </details>
                            )}
                            {canManage && (
                                <div className="mt-3 flex gap-2">
                                    <button
                                        type="button"
                                        onClick={() => accept(review)}
                                        className="rounded-md bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600"
                                    >
                                        Aceitar novo prazo
                                    </button>
                                    <button
                                        type="button"
                                        onClick={() => dismiss(review)}
                                        className="rounded-md border border-slate-300 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-indigo-600"
                                    >
                                        Manter prazo atual
                                    </button>
                                </div>
                            )}
                        </li>
                    );
                })}
            </ul>
        </section>
    );
}
