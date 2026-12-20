import { Link } from '@inertiajs/react';
import { formatPlainDateBR } from '../deadlines/CalculationTrail';
import { publicationReviewStrings, reviewPath, type PublicationReviewRow } from '../deadlines/PublicationReviews';
import StaleTribunals, { type StaleTribunal } from '../publications/StaleTribunals';
import { Badge, Card, CardTitle } from '../ui';
import { dashboardLink } from './styles';

export interface PublicationOpsProp {
    my_pending_reviews: number;
    my_reviews: PublicationReviewRow[];
    stale_tribunals: StaleTribunal[];
}

/**
 * Publication operations on the dashboard (both cards stacked; the dashboard grid places them itself): reviews of the user's deadlines whose publication changed (#91) and
 * tribunals without recent DJEN batches (#90).
 */
export default function PublicationOpsWidget({ data }: { data: PublicationOpsProp | null }) {
    if (!data) {
        return null;
    }

    return (
        <div className="space-y-6">
            <PendingReviewsCard data={data} />
            <StaleTribunals tribunals={data.stale_tribunals} />
        </div>
    );
}

const MONTHS = ['JAN', 'FEV', 'MAR', 'ABR', 'MAI', 'JUN', 'JUL', 'AGO', 'SET', 'OUT', 'NOV', 'DEZ'];

const KIND_CHIP: Record<PublicationReviewRow['kind'], { tone: 'danger' | 'warning'; text: string }> = {
    cancelled: { tone: 'danger', text: 'Publicação cancelada' },
    changed: { tone: 'warning', text: 'Publicação alterada' },
};

/** Day and month of an ISO date as a stacked block; the full date stays available to screen readers. */
function DateBlock({ isoDate }: { isoDate: string }) {
    const [, month, day] = isoDate.split('-');
    const label = MONTHS[Number(month) - 1] ?? '';

    return (
        <span className="w-10 shrink-0 text-center" aria-hidden="true">
            <span className="block text-xl leading-none font-semibold text-danger-emphasis tabular-nums">{day}</span>
            <span className="block text-xs text-foreground-muted">{label}</span>
        </span>
    );
}

function ReviewItem({ review }: { review: PublicationReviewRow }) {
    const chip = KIND_CHIP[review.kind];

    return (
        <li className="flex items-center gap-4 py-3">
            <DateBlock isoDate={review.fatal_deadline} />
            <div className="min-w-0 flex-1">
                <Link href={reviewPath(review.id)} className={`${dashboardLink} block`}>
                    {review.deadline_title}
                </Link>
                <p className="text-xs text-foreground-muted">
                    {review.case_label} · {review.tribunal} · prazo fatal{' '}
                    <span className="tabular-nums">{formatPlainDateBR(review.fatal_deadline)}</span>
                </p>
                <span className="sr-only">{publicationReviewStrings.kind[review.kind]}</span>
            </div>
            <Badge tone={chip.tone} dot aria-hidden="true">
                {chip.text}
            </Badge>
        </li>
    );
}

/** Deadlines whose source publication was cancelled or changed. Renders nothing without pending reviews. */
export function PendingReviewsCard({ data }: { data: PublicationOpsProp }) {
    if (data.my_pending_reviews === 0) {
        return null;
    }

    return (
        <Card as="section" aria-labelledby="publication-ops-title" className="p-6">
            <div className="flex items-baseline justify-between gap-4">
                <CardTitle as="h2" id="publication-ops-title">
                    Prazos para revisar ({data.my_pending_reviews})
                </CardTitle>
                <Link href="/erp/juridico/prazos" className={`${dashboardLink} text-sm`}>
                    Ver todos em Prazos
                </Link>
            </div>
            <p className="mt-1 text-sm text-foreground-muted">
                A publicação de origem destes prazos sob sua responsabilidade foi cancelada ou alterada.
            </p>
            <ul className="mt-3 divide-y divide-border">
                {data.my_reviews.map((review) => (
                    <ReviewItem key={review.id} review={review} />
                ))}
            </ul>
        </Card>
    );
}
