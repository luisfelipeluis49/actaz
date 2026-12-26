import { Head } from '@inertiajs/react';

import { formatPlainDateBR } from '../../../../components/deadlines/CalculationTrail';
import { publicationReviewStrings } from '../../../../components/deadlines/PublicationReviews';
import { LeadLink, Notice } from '../../../../components/deadlines/surface';
import {
    type PublicationCourt,
    PublicationDeadlineForm,
} from '../../../../components/publications/PublicationDeadlineForm';
import {
    type CaseSummary,
    DetailsCard,
    type PublicationView,
    TextCard,
} from '../../../../components/publications/PublicationDetails';
import {
    CaseCard,
    DeadlinesCard,
    type GeneratedDeadline,
    TriageCard,
} from '../../../../components/publications/PublicationSidePanels';
import type { OpenDeadline } from '../../../../components/publications/StayingDeadlines';
import ErpLayout from '../../../../layouts/ErpLayout';
import FlashToast from '../../../../components/FlashToast';

interface Props {
    firm: { id: number; name: string };
    publication: PublicationView;
    linked_case: CaseSummary | null;
    cases: CaseSummary[];
    suggested_user: { id: number; name: string } | null;
    deadlines: GeneratedDeadline[];
    open_deadlines: OpenDeadline[];
    can_manage: boolean;
    can_create_deadline: boolean;
    court_units: PublicationCourt;
}

function CancelledNotice({ publication }: { publication: PublicationView }) {
    if (!publication.cancelled) {
        return null;
    }
    return (
        <Notice tone="danger" role="alert" className="mb-4">
            <strong>Publicação cancelada na fonte</strong>
            {publication.cancelled_on && <> em {formatPlainDateBR(publication.cancelled_on)}</>}
            {publication.cancellation_reason && <>: {publication.cancellation_reason}</>}.{' '}
            {publicationReviewStrings.cancelledBanner}
        </Notice>
    );
}

function MainColumn(props: Props) {
    const { publication, linked_case, suggested_user, can_create_deadline, court_units } = props;
    return (
        <div className="min-w-0 space-y-6 lg:col-span-2">
            <DetailsCard publication={publication} />
            <TextCard publication={publication} />
            {can_create_deadline && linked_case && !publication.cancelled && (
                <PublicationDeadlineForm
                    // Another linked case may have another court: its units must not carry over.
                    key={linked_case.id}
                    court={court_units}
                    action={`/erp/juridico/publicacoes/${publication.id}/prazos`}
                    publication={publication}
                    legalCase={linked_case}
                    suggestedUserId={suggested_user?.id ?? null}
                />
            )}
        </div>
    );
}

function SideColumn(props: Props) {
    const { publication, linked_case, cases, suggested_user, deadlines, can_manage, can_create_deadline } = props;
    const base = `/erp/juridico/publicacoes/${publication.id}`;
    return (
        <div className="space-y-6">
            <CaseCard
                base={base}
                linkedCase={linked_case}
                cases={cases}
                suggestedUser={suggested_user}
                canManage={can_manage}
                openDeadlines={props.open_deadlines}
            />
            <DeadlinesCard deadlines={deadlines} askToLink={can_create_deadline && !linked_case} />
            {can_manage && <TriageCard base={base} publication={publication} />}
        </div>
    );
}

export default function PublicationsShow(props: Props) {
    return (
        <ErpLayout
            firmName={props.firm.name}
            title="Publicação"
            lead={<LeadLink href="/erp/juridico/publicacoes">‹ Voltar às publicações</LeadLink>}
        >
            <Head title="Publicação — ActaZ" />
            <FlashToast />
            <CancelledNotice publication={props.publication} />

            <div className="grid gap-6 lg:grid-cols-3">
                <MainColumn {...props} />
                <SideColumn {...props} />
            </div>
        </ErpLayout>
    );
}
