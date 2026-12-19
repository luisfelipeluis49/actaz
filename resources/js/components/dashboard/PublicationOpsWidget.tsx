import { Link } from '@inertiajs/react';
import { formatPlainDateBR } from '../deadlines/CalculationTrail';
import { publicationReviewStrings, reviewPath, type PublicationReviewRow } from '../deadlines/PublicationReviews';
import StaleTribunals, { type StaleTribunal } from '../publications/StaleTribunals';
import { dashboardLink } from './styles';

export interface PublicationOpsProp {
    my_pending_reviews: number;
    my_reviews: PublicationReviewRow[];
    stale_tribunals: StaleTribunal[];
}

/**
 * Publication operations on the dashboard: reviews of the user's deadlines whose publication changed (#91) and
 * tribunals without recent DJEN batches (#90).
 */
export default function PublicationOpsWidget({ data }: { data: PublicationOpsProp | null }) {
    if (!data) {
        return null;
    }

    return (
        <>
            <PendingReviewsCard data={data} />
            <StaleTribunals tribunals={data.stale_tribunals} compact />
        </>
    );
}

function ReviewItem({ review }: { review: PublicationReviewRow }) {
    return (
        <li>
            <Link href={reviewPath(review.id)} className={dashboardLink}>
                {review.deadline_title}
            </Link>{' '}
            <span className="text-danger-emphasis">
                — {review.case_label} · {publicationReviewStrings.kind[review.kind]} · prazo fatal{' '}
                <span className="tabular-nums">{formatPlainDateBR(review.fatal_deadline)}</span>
            </span>
        </li>
    );
}

/** Alert card (solid): deadlines whose source publication was cancelled or changed. */
function PendingReviewsCard({ data }: { data: PublicationOpsProp }) {
    if (data.my_pending_reviews === 0) {
        return null;
    }

    return (
        <section
            aria-labelledby="publication-ops-title"
            className="mt-6 max-w-3xl rounded-card border border-danger bg-danger-subtle p-6 text-danger-emphasis"
        >
            <h2 id="publication-ops-title" className="font-serif text-xl leading-tight">
                Prazos para revisar ({data.my_pending_reviews})
            </h2>
            <p className="mt-1 text-sm">
                A publicação de origem destes prazos sob sua responsabilidade foi cancelada ou alterada.
            </p>
            <ul className="mt-3 space-y-2 text-sm">
                {data.my_reviews.map((review) => (
                    <ReviewItem key={review.id} review={review} />
                ))}
            </ul>
            <p className="mt-3 text-sm">
                <Link href="/erp/juridico/prazos" className={dashboardLink}>
                    Ver todos em Prazos
                </Link>
            </p>
        </section>
    );
}
