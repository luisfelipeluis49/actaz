import { Head, Link } from '@inertiajs/react';

import { buttonClasses, EmptyState } from '@/components/ui';

import Pagination, { type PaginatorLink } from '../../../../components/erp/Pagination';
import CaseFiltersBar, { type CaseFilters, useCaseFilters } from '../../../../components/law/cases/CaseFilters';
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

const NEW_CASE = '/erp/juridico/processos/novo';

function EmptyCases({ filtered, canManage }: { filtered: boolean; canManage: boolean }) {
    if (filtered) {
        return (
            <EmptyState title="Nenhum caso corresponde aos filtros.">
                Ajuste a busca ou limpe os filtros para ver todos os casos.
            </EmptyState>
        );
    }
    return (
        <EmptyState
            title="Nenhum caso cadastrado ainda."
            action={
                canManage && (
                    <Link href={NEW_CASE} className={buttonClasses('primary')}>
                        Cadastrar o primeiro caso
                    </Link>
                )
            }
        >
            Cadastre processos judiciais e casos extrajudiciais para acompanhar prazos, tarefas e histórico.
        </EmptyState>
    );
}

export default function Index({ firm, cases, filters, members, practice_areas, client_polos, can_manage }: Props) {
    const filterState = useCaseFilters(filters);
    const areaLabels = Object.fromEntries(practice_areas.map((area) => [area.value, area.label]));
    const total = cases.total === 1 ? '1 caso encontrado' : `${cases.total} casos encontrados`;
    const newCase = can_manage && (
        <Link href={NEW_CASE} className={buttonClasses('primary')}>
            Novo caso
        </Link>
    );

    return (
        <ErpLayout
            firmName={firm.name}
            title="Processos & Casos"
            description={<p role="status">{total}</p>}
            actions={newCase}
        >
            <Head title="Processos & Casos — ActaZ" />
            <div className="space-y-4">
                <FlashStatus />
                <CaseFiltersBar
                    filters={filterState}
                    members={members}
                    practiceAreas={practice_areas}
                    clientPolos={client_polos}
                />
                {cases.data.length === 0 ? (
                    <EmptyCases filtered={filterState.active} canManage={can_manage} />
                ) : (
                    <CasesTable rows={cases.data} areaLabels={areaLabels} />
                )}
                <Pagination links={cases.links} />
            </div>
        </ErpLayout>
    );
}
