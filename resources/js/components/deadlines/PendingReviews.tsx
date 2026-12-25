import { router } from '@inertiajs/react';
import { useId, useState } from 'react';

import { Button, useConfirm } from '../ui';
import CalculationTrail, { type Calculation, formatPlainDateBR } from './CalculationTrail';
import { DatedRow, RoomToggle } from './DatedRow';
import { DecisionSection } from './DecisionSection';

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
    /** The deadline is filed: the decision waits for the double check. */
    awaits_check: boolean;
}

/** Asks before either answer: both decide which fatal date counts. */
function useDecision(review: DeadlineReviewRow) {
    const confirm = useConfirm();
    const [sending, setSending] = useState<'aceite' | 'descarte' | null>(null);
    const [before, after] = [review.previous_fatal_deadline, review.proposed_fatal_deadline].map(formatPlainDateBR);
    const send = (answer: 'aceite' | 'descarte') =>
        router.post(
            `/erp/juridico/prazos/revisoes/${review.id}/${answer}`,
            {},
            { preserveScroll: true, onStart: () => setSending(answer), onFinish: () => setSending(null) },
        );
    const accept = async () => {
        const agreed = await confirm({
            title: `Alterar o prazo fatal de “${review.deadline_title}”?`,
            description: `O prazo fatal passa de ${before} para ${after}.`,
            confirmLabel: 'Aceitar novo prazo',
        });
        if (agreed) send('aceite');
    };
    const dismiss = async () => {
        const agreed = await confirm({
            title: `Manter o prazo fatal atual de “${review.deadline_title}”?`,
            description: `O prazo fatal continua em ${before} e a proposta de ${after} é descartada.`,
            confirmLabel: 'Manter prazo atual',
        });
        if (agreed) send('descarte');
    };
    return { accept, dismiss, sending };
}

/** Said wherever a review of a filed deadline stands: it is not lost, and it can't be decided yet. */
export function AwaitsCheck() {
    return (
        <p className="mt-1 max-w-2xl font-medium text-foreground">
            O prazo foi protocolado: esta revisão espera a conferência. Se o protocolo for devolvido, ela ainda pode ser
            aplicada.
        </p>
    );
}

function DateChange({ review }: { review: DeadlineReviewRow }) {
    const earlier = review.proposed_fatal_deadline < review.previous_fatal_deadline;
    return (
        <>
            <p className="text-[0.8125rem] text-foreground tabular-nums">
                Prazo fatal: {formatPlainDateBR(review.previous_fatal_deadline)} →{' '}
                <strong className="font-semibold">{formatPlainDateBR(review.proposed_fatal_deadline)}</strong>
                {earlier && <span className="font-semibold text-danger-emphasis"> (antecipa o prazo)</span>}
            </p>
            <p className="tabular-nums">
                Prazo interno: {formatPlainDateBR(review.previous_soft_deadline)} →{' '}
                {formatPlainDateBR(review.proposed_soft_deadline)}
            </p>
            <p className="mt-1 max-w-2xl leading-relaxed">{review.reason}</p>
            {review.awaits_check && <AwaitsCheck />}
        </>
    );
}

function ReviewItem({ review, canManage }: { review: DeadlineReviewRow; canManage: boolean }) {
    const [open, setOpen] = useState(false);
    const { accept, dismiss, sending } = useDecision(review);
    const room = useId();
    const { calculation, proposed_fatal_deadline: proposed } = review;
    const label = `Nova memória de cálculo: ${review.deadline_title}`;
    return (
        <DatedRow
            date={{
                day: proposed,
                tone: proposed < review.previous_fatal_deadline ? 'danger' : 'warning',
                label: `Novo prazo fatal proposto: ${formatPlainDateBR(proposed)}`,
            }}
            name={review.deadline_title}
            href={`/erp/juridico/prazos/${review.deadline_id}`}
            kind={<span className="font-mono">{review.case_label}</span>}
            detail={<DateChange review={review} />}
            end={
                <>
                    {canManage && !review.awaits_check && (
                        <>
                            <Button variant="ghost" size="sm" loading={sending === 'descarte'} onClick={dismiss}>
                                Manter prazo atual
                            </Button>
                            <Button variant="secondary" size="sm" loading={sending === 'aceite'} onClick={accept}>
                                Aceitar novo prazo
                            </Button>
                        </>
                    )}
                    {calculation && (
                        <RoomToggle open={open} onToggle={() => setOpen(!open)} room={room} label={label} />
                    )}
                </>
            }
            room={open && calculation && { id: room, label, content: <CalculationTrail calculation={calculation} /> }}
        />
    );
}

/** Recalculations proposed after a court calendar change (#25). Nothing changes until a user decides. */
export default function PendingReviews({ reviews, canManage }: { reviews: DeadlineReviewRow[]; canManage: boolean }) {
    if (reviews.length === 0) {
        return null;
    }

    return (
        <DecisionSection
            tone="warning"
            title="Revisões de prazo pendentes"
            count={reviews.length}
            intro="O calendário forense mudou e o novo cálculo dá outro prazo fatal. Nada foi alterado: confira e aceite ou descarte cada proposta."
        >
            {reviews.map((review) => (
                <ReviewItem key={review.id} review={review} canManage={canManage} />
            ))}
        </DecisionSection>
    );
}
