import { Link } from '@inertiajs/react';

import { Badge, buttonClasses } from '../ui';
import { formatPlainDateBR } from './calculation';
import { DatedRow } from './DatedRow';
import { AttentionIcon, DecisionSection } from './DecisionSection';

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
    badge: { cancelled: 'Publicação cancelada', changed: 'Publicação alterada' },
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
            className="ax-focus-ring relative z-10 mt-1.5 inline-flex items-center gap-1.5 rounded-pill bg-danger-subtle px-2.5 py-0.5 text-xs font-medium text-danger-emphasis underline-offset-2 hover:underline"
        >
            <AttentionIcon />
            {text}
        </Link>
    );
}

function ReviewItem({ review }: { review: PublicationReviewRow }) {
    const { fatal_deadline, deadline_title, case_label, tribunal, kind } = review;
    return (
        <DatedRow
            date={{
                day: fatal_deadline,
                tone: 'danger',
                label: `Prazo fatal atual: ${formatPlainDateBR(fatal_deadline)}`,
            }}
            name={deadline_title}
            href={reviewPath(review.id)}
            detail={
                <>
                    <span className="font-mono">{case_label}</span> · {tribunal} · Prazo fatal atual:{' '}
                    <span className="tabular-nums">{formatPlainDateBR(fatal_deadline)}</span>
                </>
            }
            end={
                <Link href={reviewPath(review.id)} className={buttonClasses('secondary', 'sm')}>
                    {publicationReviewStrings.review}
                    <span className="sr-only">: {deadline_title}</span>
                </Link>
            }
        >
            <Badge tone={kind === 'cancelled' ? 'danger' : 'warning'}>{publicationReviewStrings.badge[kind]}</Badge>
        </DatedRow>
    );
}

/** Pending publication reviews on the Prazos page, next to the #25 calendar reviews. */
export default function PublicationReviews({ reviews }: { reviews: PublicationReviewRow[] }) {
    if (reviews.length === 0) {
        return null;
    }

    return (
        <DecisionSection
            tone="danger"
            title={publicationReviewStrings.sectionTitle}
            count={reviews.length}
            intro={publicationReviewStrings.sectionIntro}
        >
            {reviews.map((review) => (
                <ReviewItem key={review.id} review={review} />
            ))}
        </DecisionSection>
    );
}
