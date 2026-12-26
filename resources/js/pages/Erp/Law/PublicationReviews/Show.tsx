import { Head } from '@inertiajs/react';

import { DecisionForm } from '../../../../components/deadlines/review/DecisionForm';
import {
    CorrectionCard,
    DeadlineCard,
    PublicationCard,
    ReviewBanner,
    TasksCard,
} from '../../../../components/deadlines/review/ReviewCards';
import type {
    CorrectionView,
    DeadlineView,
    PublicationSummary,
    ReviewView,
    TaskSummary,
} from '../../../../components/deadlines/review/types';
import type { CourtUnits } from '../../../../components/deadlines/CourtUnitField';
import { LeadLink, SectionCard } from '../../../../components/deadlines/surface';
import ErpLayout from '../../../../layouts/ErpLayout';
import FlashToast from '../../../../components/FlashToast';

interface Props {
    firm: { id: number; name: string };
    review: ReviewView;
    deadline: DeadlineView;
    publication: PublicationSummary;
    legal_case: { id: number; title: string; case_number: string | null };
    tasks: TaskSummary[];
    suggested_trigger_date: string | null;
    /** #107 (G5): the date counted from a correction, shown for the lawyer to choose. */
    correction: CorrectionView | null;
    can_decide: boolean;
    court_units: CourtUnits;
}

function DecisionCard({ review, deadline, suggested_trigger_date, can_decide, court_units }: Props) {
    if (review.status !== 'pending') {
        return null;
    }
    return (
        <SectionCard id="decision-title" title="Decisão">
            {can_decide ? (
                <DecisionForm
                    review={review}
                    deadline={deadline}
                    suggestedTriggerDate={suggested_trigger_date}
                    courtUnits={court_units}
                />
            ) : (
                <p className="text-sm text-foreground-muted">
                    Apenas quem pode gerenciar processos decide esta revisão.
                </p>
            )}
        </SectionCard>
    );
}

export default function PublicationReviewShow(props: Props) {
    const { firm, review, deadline, publication, legal_case, tasks, correction } = props;
    return (
        <ErpLayout
            firmName={firm.name}
            title="Revisão de prazo"
            lead={<LeadLink href="/erp/juridico/prazos">← Voltar para Prazos</LeadLink>}
        >
            <Head title="Revisão de prazo — ActaZ" />
            <FlashToast />
            <ReviewBanner review={review} />

            <div className="grid gap-6 lg:grid-cols-2">
                <DeadlineCard deadline={deadline} legalCase={legal_case} />
                <PublicationCard publication={publication} />
                <TasksCard tasks={tasks} />
                {correction && <CorrectionCard correction={correction} fatalDeadline={deadline.fatal_deadline} />}
                <DecisionCard {...props} />
            </div>
        </ErpLayout>
    );
}
