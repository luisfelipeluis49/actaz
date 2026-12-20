import { Head, usePage } from '@inertiajs/react';

import AgendaCard from '../../components/dashboard/AgendaCard';
import AssistantCard from '../../components/dashboard/AssistantCard';
import DashboardHeader from '../../components/dashboard/DashboardHeader';
import KpiTiles, { buildKpis } from '../../components/dashboard/KpiTiles';
import { PendingReviewsCard, type PublicationOpsProp } from '../../components/dashboard/PublicationOpsWidget';
import StagnationAlertsWidget, { type StagnationSummary } from '../../components/dashboard/StagnationAlertsWidget';
import StaleTribunals from '../../components/publications/StaleTribunals';
import ErpLayout from '../../layouts/ErpLayout';
import type { ErpPageProps } from '../../layouts/erp/useShell';

interface FirmProp {
    id: number;
    name: string;
    slug: string;
}

interface DashboardProps {
    firm: FirmProp;
    /** #31: `null` without `law.cases.view`. */
    stagnation_alerts: StagnationSummary | null;
    /** #90, #91: `null` when there is nothing to show. */
    publication_ops: PublicationOpsProp | null;
}

export default function Dashboard({ firm, stagnation_alerts, publication_ops }: DashboardProps) {
    const { auth } = usePage<ErpPageProps>().props;
    const canUseAssistant = Boolean(auth?.is_administrator) || Boolean(auth?.permissions?.includes('agentes.usar'));

    return (
        <ErpLayout firmName={firm.name} title="Início">
            <Head title="Início — ActaZ" />
            <DashboardHeader userName={auth?.user?.name} firmName={firm.name} />
            <KpiTiles kpis={buildKpis(stagnation_alerts, publication_ops)} />
            <div className="grid gap-6 lg:grid-cols-3">
                <div className="space-y-6 lg:col-span-2">
                    {publication_ops && <PendingReviewsCard data={publication_ops} />}
                    <StagnationAlertsWidget summary={stagnation_alerts} />
                    {publication_ops && <StaleTribunals tribunals={publication_ops.stale_tribunals} />}
                </div>
                <div className="space-y-6">
                    {canUseAssistant && <AssistantCard />}
                    <AgendaCard />
                </div>
            </div>
        </ErpLayout>
    );
}
