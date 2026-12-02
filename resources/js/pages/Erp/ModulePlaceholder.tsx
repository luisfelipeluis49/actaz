import { Head } from '@inertiajs/react';
import { ptBR } from '../../i18n/pt-BR';
import ErpLayout from '../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    area: string;
    slug: string;
    title: string;
    description: string;
}

export default function ModulePlaceholder({ firm, area, title, description }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={title}>
            <Head title={`${title} — ActaZ`} />
            <div className="rounded-xl border border-dashed border-slate-300 bg-white p-10 max-w-2xl">
                <span className="inline-block rounded-full bg-slate-100 px-3 py-1 text-xs font-medium text-slate-700 uppercase">
                    {area} • {ptBR.emptyState.badge}
                </span>
                <h2 className="text-lg font-semibold text-slate-900 mt-4">{title}</h2>
                <p className="text-sm text-slate-600 mt-2">{description}</p>
                <p className="text-xs text-slate-500 mt-4">{ptBR.emptyState.hint}</p>
            </div>
        </ErpLayout>
    );
}
