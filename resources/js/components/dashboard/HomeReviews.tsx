import { inicioText } from '../../i18n/inicio';
import { type PublicationReviewRow, reviewPath } from '../deadlines/PublicationReviews';
import type { StaleTribunal } from '../publications/StaleTribunals';
import { Badge, DateBlock, Section, SectionLink } from '../ui';
import { HomeRow } from './HomeRow';

const text = inicioText.reviews;

export type PublicationOps = {
    my_pending_reviews: number;
    my_reviews: PublicationReviewRow[];
    stale_tribunals: StaleTribunal[];
    unsearched_cases: number;
};

/** Deadlines of the user whose source publication was cancelled or changed (#91). Only while there are any. */
export function HomeReviews({ ops }: { ops: PublicationOps }) {
    if (ops.my_pending_reviews === 0) return null;
    return (
        <Section
            title={`${text.title} (${ops.my_pending_reviews})`}
            description={text.intro}
            actions={<SectionLink href="/erp/juridico/prazos">{text.all}</SectionLink>}
        >
            <ul className="divide-y divide-border">
                {ops.my_reviews.map((review) => (
                    <HomeRow
                        key={review.id}
                        href={reviewPath(review.id)}
                        title={review.deadline_title}
                        lead={<DateBlock date={review.fatal_deadline} tone="danger" />}
                        detail={`${review.case_label} · ${review.tribunal}`}
                        badge={
                            <Badge tone={review.kind === 'cancelled' ? 'danger' : 'warning'}>
                                {text.kinds[review.kind]}
                            </Badge>
                        }
                    />
                ))}
            </ul>
        </Section>
    );
}
