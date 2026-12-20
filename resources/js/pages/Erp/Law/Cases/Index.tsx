import { Head, Link } from '@inertiajs/react';

import { GlassButton } from '@/components/liquid-glass';

import Pagination, { type PaginatorLink } from '../../../../components/erp/Pagination';
import CaseFiltersForm, { type CaseFilters, useCaseFilters } from '../../../../components/law/cases/CaseFilters';
import CasesTable, { type CaseRow } from '../../../../components/law/cases/CasesTable';
import FlashStatus from '../../../../components/law/cases/FlashStatus';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    cases: { data: CaseRow[]; links: PaginatorLink[]; total: number };
    filters: CaseFilters;
    members: { id: number; name: string }[];
    practice_areas: { value: string; label: string }[];
    client_polos: string[];
    can_manage: boolean;
}

function EmptyCases({ hasFilters }: { hasFilters: boolean }) {
    return (
        <div className="rounded-card border border-dashed border-border-strong bg-surface p-10 text-center">
            <h2 className="font-serif text-xl text-foreground">
                {hasFilters ? 'Nenhum caso corresponde aos filtros.' : 'Nenhum caso cadastrado ainda.'}
            </h2>
            <p className="mt-2 text-sm text-foreground-muted">
                {hasFilters
                    ? 'Ajuste a busca ou limpe os filtros para ver todos os casos.'
                    : 'Cadastre processos judiciais e casos extrajudiciais para acompanhar prazos, tarefas e histórico.'}
            </p>
        </div>
    );
}

export default function Index({ firm, cases, filters, members, practice_areas, client_polos, can_manage }: Props) {
    const filterState = useCaseFilters(filters);
    const areaLabels = Object.fromEntries(practice_areas.map((area) => [area.value, area.label]));

    return (
        <ErpLayout firmName={firm.name} title="Processos & Casos">
            <Head title="Processos & Casos — ActaZ" />
            <FlashStatus />
            <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
                <p className="text-sm text-foreground-muted" aria-live="polite">
                    {cases.total === 1 ? '1 caso encontrado' : `${cases.total} casos encontrados`}
                </p>
                {can_manage && (
                    <GlassButton asChild material="tinted" className="bg-primary text-primary-foreground">
                        <Link href="/erp/juridico/processos/novo">Novo caso</Link>
                    </GlassButton>
                )}
            </div>
            <CaseFiltersForm
                state={filterState}
                members={members}
                practiceAreas={practice_areas}
                clientPolos={client_polos}
            />
            {cases.data.length === 0 ? (
                <EmptyCases hasFilters={filterState.hasFilters} />
            ) : (
                <CasesTable rows={cases.data} areaLabels={areaLabels} />
            )}
            <div className="mt-4">
                <Pagination links={cases.links} />
            </div>
        </ErpLayout>
    );
}
