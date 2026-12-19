import { router } from '@inertiajs/react';

import { Button } from '../ui';
import { CalculationDetails, formatPlainDateBR, type Calculation } from './CalculationTrail';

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

function accept(review: DeadlineReviewRow) {
    if (
        window.confirm(
            `Alterar o prazo fatal de "${review.deadline_title}" de ${formatPlainDateBR(review.previous_fatal_deadline)} para ${formatPlainDateBR(review.proposed_fatal_deadline)}?`,
        )
    ) {
        router.post(`/erp/juridico/prazos/revisoes/${review.id}/aceite`);
    }
}

function dismiss(review: DeadlineReviewRow) {
    if (window.confirm(`Manter o prazo fatal atual de "${review.deadline_title}"?`)) {
        router.post(`/erp/juridico/prazos/revisoes/${review.id}/descarte`);
    }
}

function FatalChange({ review }: { review: DeadlineReviewRow }) {
    const earlier = review.proposed_fatal_deadline < review.previous_fatal_deadline;
    return (
        <p className="mt-1 text-sm">
            Prazo fatal: <span className="tabular-nums">{formatPlainDateBR(review.previous_fatal_deadline)}</span> →{' '}
            <strong className={`tabular-nums ${earlier ? 'text-danger' : 'text-foreground'}`}>
                {formatPlainDateBR(review.proposed_fatal_deadline)}
            </strong>
            {earlier && <span className="ml-2 text-xs font-semibold text-danger">(antecipa o prazo)</span>}
        </p>
    );
}

function ReviewItem({ review, canManage }: { review: DeadlineReviewRow; canManage: boolean }) {
    return (
        <li className="rounded-card border border-border bg-surface p-4 text-foreground">
            <p className="font-medium">
                {review.deadline_title} <span className="text-foreground-muted">— {review.case_label}</span>
            </p>
            <FatalChange review={review} />
            <p className="text-xs text-foreground-muted">
                Prazo interno: {formatPlainDateBR(review.previous_soft_deadline)} →{' '}
                {formatPlainDateBR(review.proposed_soft_deadline)}
            </p>
            <p className="mt-1 text-sm">{review.reason}</p>
            {review.calculation && (
                <CalculationDetails calculation={review.calculation} summary="Nova memória de cálculo" />
            )}
            {canManage && (
                <div className="mt-3 flex gap-2">
                    <Button size="sm" onClick={() => accept(review)}>
                        Aceitar novo prazo
                    </Button>
                    <Button size="sm" variant="secondary" onClick={() => dismiss(review)}>
                        Manter prazo atual
                    </Button>
                </div>
            )}
        </li>
    );
}

/** Recalculations proposed after a court calendar change (#25). Nothing changes until a user decides. */
export default function PendingReviews({ reviews, canManage }: { reviews: DeadlineReviewRow[]; canManage: boolean }) {
    if (reviews.length === 0) {
        return null;
    }

    return (
        <section
            aria-labelledby="pending-reviews-title"
            className="mb-6 rounded-card border border-warning bg-warning-subtle p-5"
        >
            <h2 id="pending-reviews-title" className="text-base font-semibold text-warning-emphasis">
                Revisões de prazo pendentes ({reviews.length})
            </h2>
            <p className="mt-1 text-sm text-warning-emphasis">
                O calendário forense mudou e o novo cálculo dá outro prazo fatal. Nada foi alterado: confira e aceite ou
                descarte cada proposta.
            </p>
            <ul className="mt-4 space-y-3">
                {reviews.map((review) => (
                    <ReviewItem key={review.id} review={review} canManage={canManage} />
                ))}
            </ul>
        </section>
    );
}
