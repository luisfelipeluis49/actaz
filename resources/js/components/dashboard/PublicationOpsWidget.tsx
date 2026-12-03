import { Link } from '@inertiajs/react';
import { formatPlainDateBR } from '../deadlines/CalculationTrail';
import { publicationReviewStrings, reviewPath, type PublicationReviewRow } from '../deadlines/PublicationReviews';
import StaleTribunals, { type StaleTribunal } from '../publications/StaleTribunals';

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

function PendingReviewsCard({ data }: { data: PublicationOpsProp }) {
    if (data.my_pending_reviews === 0) {
        return null;
    }

    return (
        <section
            aria-labelledby="publication-ops-title"
            className="mt-6 max-w-3xl rounded-xl border border-red-300 bg-red-50 p-6"
        >
            <h2 id="publication-ops-title" className="text-base font-semibold text-red-950">
                Prazos para revisar ({data.my_pending_reviews})
            </h2>
            <p className="mt-1 text-sm text-red-900">
                A publicação de origem destes prazos sob sua responsabilidade foi cancelada ou alterada.
            </p>
            <ul className="mt-3 space-y-2 text-sm">
                {data.my_reviews.map((review) => (
                    <li key={review.id}>
                        <Link
                            href={reviewPath(review.id)}
                            className="font-medium text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                        >
                            {review.deadline_title}
                        </Link>{' '}
                        <span className="text-slate-700">
                            — {review.case_label} · {publicationReviewStrings.kind[review.kind]} · prazo fatal{' '}
                            {formatPlainDateBR(review.fatal_deadline)}
                        </span>
                    </li>
                ))}
            </ul>
            <p className="mt-3 text-sm">
                <Link
                    href="/erp/juridico/prazos"
                    className="text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                >
                    Ver todos em Prazos
                </Link>
            </p>
        </section>
    );
}
