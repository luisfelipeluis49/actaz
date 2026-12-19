import { Head } from '@inertiajs/react';
import PublicationOpsWidget, { type PublicationOpsProp } from '../../components/dashboard/PublicationOpsWidget';
import { Card, CardTitle } from '../../components/ui';
import ErpLayout from '../../layouts/ErpLayout';
import StagnationAlertsWidget, { type StagnationSummary } from '../../components/dashboard/StagnationAlertsWidget';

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
    return (
        <ErpLayout firmName={firm.name} title="Painel do Escritório">
            <Head title="Painel — ActaZ" />
            <Card surface="glass" className="max-w-3xl p-8">
                <CardTitle as="h2">{firm.name}</CardTitle>
                <p className="mt-2 text-sm text-foreground-muted">
                    Selecione um módulo na barra lateral para acessar as áreas de CRM, Jurídico ou Administrativo.
                </p>
            </Card>
            <StagnationAlertsWidget summary={stagnation_alerts} />
            <PublicationOpsWidget data={publication_ops} />
        </ErpLayout>
    );
}
