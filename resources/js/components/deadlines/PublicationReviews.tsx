import { Link } from '@inertiajs/react';
import { formatPlainDateBR } from './CalculationTrail';

/** A deadline whose source publication was cancelled or changed, awaiting a lawyer's decision (#91). */
export interface PublicationReviewRow {
    id: number;
    kind: 'cancelled' | 'changed';
    deadline_id: number;
    deadline_title: string;
    case_label: string;
    fatal_deadline: string;
    assignee_id: number | null;
    publication_id: number;
    tribunal: string;
    flagged_at: string;
}

export const publicationReviewStrings = {
    warning: 'Publicação de origem cancelada/alterada — revisão pendente',
    kind: {
        cancelled: 'Publicação de origem cancelada — revisão pendente',
        changed: 'Publicação de origem alterada — revisão pendente',
    },
    sectionTitle: 'Publicações de origem canceladas ou alteradas',
    sectionIntro:
        'A fonte cancelou ou alterou a publicação que originou estes prazos. Nada foi alterado: decida para cada prazo se ele deve ser mantido, recalculado ou cancelado.',
    review: 'Revisar',
    // #107, #81 round 2 G4/G5: what the lawyer is told; the fatal date is never changed automatically.
    cancelledBanner:
        'Comunicação cancelada no DJEN. Pela regra do art. 280 do CPC a intimação pode ser nula até republicação, mas o prazo foi mantido ativo por segurança — confira nos autos antes de cancelar.',
    changedBanner:
        'Publicação retificada: o prazo original foi mantido por segurança; abaixo está o prazo pela retificação. A retificação só reabre o prazo se corrigiu vício essencial do art. 272, § 2º, do CPC ou conteúdo substancial — decida qual data adotar.',
    correctionTitle: 'Data contada da retificação',
    correctionOriginal: 'Prazo fatal original (continua valendo)',
    correctionAlternative: 'Prazo fatal contado da retificação (opção)',
    correctionFromAvailability: (date: string) => `Retificação disponibilizada em ${date}.`,
    correctionFromDetection: (date: string) =>
        `O DJEN não informa a data da retificação; foi usada a data em que o ActaZ detectou o novo conteúdo (${date}).`,
    useCorrection:
        'Para adotar esta data, escolha “Recalcular” na decisão: a data da retificação já vem preenchida. Sem decisão, nada muda.',
} as const;

export function reviewPath(reviewId: number): string {
    return `/erp/juridico/prazos/revisoes-publicacao/${reviewId}`;
}

/** Inline warning for a deadline with a pending publication review; links to the review. */
export function PublicationReviewWarning({
    reviewId,
    kind,
}: {
    reviewId: number | null | undefined;
    kind?: PublicationReviewRow['kind'];
}) {
    if (!reviewId) {
        return null;
    }
    const text = kind ? publicationReviewStrings.kind[kind] : publicationReviewStrings.warning;

    return (
        <Link
            href={reviewPath(reviewId)}
            className="mt-1 inline-flex items-center gap-1 rounded-md border border-red-300 bg-red-50 px-2 py-0.5 text-xs font-medium text-red-800 hover:bg-red-100 focus-visible:outline-2 focus-visible:outline-indigo-600"
        >
            <span aria-hidden="true">⚠</span>
            {text}
        </Link>
    );
}

/** Pending publication reviews on the Prazos page, next to the #25 calendar reviews. */
export default function PublicationReviews({ reviews }: { reviews: PublicationReviewRow[] }) {
    if (reviews.length === 0) {
        return null;
    }

    return (
        <section
            aria-labelledby="publication-reviews-title"
            className="mb-6 rounded-xl border border-red-300 bg-red-50 p-5"
        >
            <h2 id="publication-reviews-title" className="text-base font-semibold text-red-950">
                {publicationReviewStrings.sectionTitle} ({reviews.length})
            </h2>
            <p className="mt-1 text-sm text-red-900">{publicationReviewStrings.sectionIntro}</p>
            <ul className="mt-4 space-y-3">
                {reviews.map((review) => (
                    <li
                        key={review.id}
                        className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-red-200 bg-white p-4"
                    >
                        <div>
                            <p className="font-medium text-slate-900">
                                {review.deadline_title} <span className="text-slate-500">— {review.case_label}</span>
                            </p>
                            <p className="text-sm text-red-800">{publicationReviewStrings.kind[review.kind]}</p>
                            <p className="text-xs text-slate-600">
                                {review.tribunal} · Prazo fatal atual:{' '}
                                <span className="tabular-nums">{formatPlainDateBR(review.fatal_deadline)}</span>
                            </p>
                        </div>
                        <Link
                            href={reviewPath(review.id)}
                            className="rounded-md bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600"
                        >
                            {publicationReviewStrings.review}
                            <span className="sr-only">: {review.deadline_title}</span>
                        </Link>
                    </li>
                ))}
            </ul>
        </section>
    );
}
