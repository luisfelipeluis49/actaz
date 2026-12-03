import { Head } from '@inertiajs/react';
import PublicationOpsWidget, { type PublicationOpsProp } from '../../components/dashboard/PublicationOpsWidget';
import ErpLayout from '../../layouts/ErpLayout';

interface FirmProp {
    id: number;
    name: string;
    slug: string;
}

export default function Dashboard({
    firm,
    publication_ops,
}: {
    firm: FirmProp;
    publication_ops: PublicationOpsProp | null;
}) {
    return (
        <ErpLayout firmName={firm.name} title="Painel do Escritório">
            <Head title="Painel — ActaZ" />
            <div className="rounded-xl border border-slate-200 bg-white p-8 max-w-3xl">
                <h2 className="text-lg font-semibold text-slate-900">{firm.name}</h2>
                <p className="text-sm text-slate-600 mt-2">
                    Selecione um módulo na barra lateral para acessar as áreas de CRM, Jurídico ou Administrativo.
                </p>
            </div>
            <PublicationOpsWidget data={publication_ops} />
        </ErpLayout>
    );
}
