import { Head } from '@inertiajs/react';

import { LeadLink } from '../../../../components/deadlines/surface';
import CaseTabs from '../../../../components/law/cases/CaseTabs';
import AgreementsSection from '../../../../components/law/cases/fees/AgreementsSection';
import type { BillingPlan } from '../../../../components/law/cases/fees/billing-plan';
import BillingPlanSection from '../../../../components/law/cases/fees/BillingPlanSection';
import DestaqueSection from '../../../../components/law/cases/fees/DestaqueSection';
import EventsSection from '../../../../components/law/cases/fees/EventsSection';
import ReciprocalSection from '../../../../components/law/cases/fees/ReciprocalSection';
import FlashStatus from '../../../../components/law/cases/FlashStatus';
import type { Agreement, Destaque, FeeEvent, Member, Reciprocal } from '../../../../components/law/cases/fees/types';
import ErpLayout from '../../../../layouts/ErpLayout';

type Props = {
    firm: { name: string };
    legal_case: {
        id: number;
        title: string;
        case_number: string | null;
        is_sealed: boolean;
        status: string;
        contact_id: number | null;
    };
    agreements: Agreement[];
    /** `null` when no fee of the case was ever monthly or fixed. */
    billing_plan: BillingPlan | null;
    events: FeeEvent[];
    reciprocal: Reciprocal[];
    destaque_requests: Destaque[];
    members: Member[];
    accounts: { id: number; name: string; active: boolean }[];
    can_manage: boolean;
    can_cancel: boolean;
};

function FeeSections({ legal_case, agreements, events, members, can_manage, ...props }: Props) {
    const caseId = legal_case.id;
    return (
        <div className="space-y-6">
            <AgreementsSection caseId={caseId} agreements={agreements} canManage={can_manage} />
            {props.billing_plan && (
                <BillingPlanSection
                    caseId={caseId}
                    plan={props.billing_plan}
                    agreements={agreements}
                    canManage={can_manage}
                />
            )}
            <EventsSection
                caseId={caseId}
                events={events}
                agreements={agreements}
                members={members}
                sources={props.billing_plan?.open_sources ?? null}
                canManage={can_manage}
                canCancel={props.can_cancel}
            />
            <ReciprocalSection
                caseId={caseId}
                reciprocal={props.reciprocal}
                events={events}
                members={members}
                canManage={can_manage}
            />
            <DestaqueSection
                caseId={caseId}
                requests={props.destaque_requests}
                agreements={agreements}
                events={events}
                canManage={can_manage}
            />
        </div>
    );
}

/** Fees of one case (#43): agreements, events, reciprocal loser-pays and "destaque" requests. Sealed cases show no title. */
export default function Fees(props: Props) {
    const { firm, legal_case } = props;
    const caseLabel = legal_case.is_sealed ? 'Processo restrito' : legal_case.title;
    const caseId = legal_case.id;
    return (
        <ErpLayout
            firmName={firm.name}
            title="Honorários do processo"
            lead={<LeadLink href={`/erp/juridico/cases/${caseId}`}>‹ Voltar ao processo</LeadLink>}
            description={caseLabel}
        >
            <Head title={`Honorários — ${caseLabel}`} />
            <FlashStatus />
            <CaseTabs caseId={caseId} current="honorarios" showFees />
            <FeeSections {...props} />
        </ErpLayout>
    );
}
