import { Head } from '@inertiajs/react';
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
}

export default function Dashboard({ firm, stagnation_alerts }: DashboardProps) {
    return (
        <ErpLayout firmName={firm.name} title="Painel do Escritório">
            <Head title="Painel — ActaZ" />
            <div className="rounded-xl border border-slate-200 bg-white p-8 max-w-3xl">
                <h2 className="text-lg font-semibold text-slate-900">{firm.name}</h2>
                <p className="text-sm text-slate-600 mt-2">
                    Selecione um módulo na barra lateral para acessar as áreas de CRM, Jurídico ou Administrativo.
                </p>
            </div>
            <StagnationAlertsWidget summary={stagnation_alerts} />
        </ErpLayout>
    );
}
