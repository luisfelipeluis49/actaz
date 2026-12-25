import { Head, Link, usePage } from '@inertiajs/react';

import { Button, buttonClasses, EmptyState, type Filters, Notice, Segmented } from '@/components/ui';

import Pagination, { type PaginatorLink } from '../../../../components/erp/Pagination';
import CaseFiltersBar, { type CaseFilters, useCaseFilters } from '../../../../components/law/cases/CaseFilters';
import CasesTable, { type CaseRow } from '../../../../components/law/cases/CasesTable';
import FlashStatus from '../../../../components/law/cases/FlashStatus';
import { CaseIcon, SearchIcon } from '../../../../components/law/cases/icons';
import { closingDateText } from '../../../../i18n/case-access';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    cases: { data: CaseRow[]; links: PaginatorLink[]; total: number };
    filters: CaseFilters;
    members: { id: number; name: string }[];
    practice_areas: { value: string; label: string }[];
    client_polos: string[];
    can_manage: boolean;
    /** Closed cases whose retention cannot start; counted only for people who can correct them. */
    missing_closing_dates?: number;
}

const NEW_CASE = '/erp/juridico/processos/novo';

const isFiltered = ({ q, status, case_type, practice_area, client_polo, responsible_user_id }: CaseFilters) =>
    [q, status, case_type, practice_area, client_polo, responsible_user_id].some(Boolean);

/** "21 casos", or how many of them the filters of this answer leave. */
function countOf(total: number, filters: CaseFilters): string {
    const cases = `${total.toLocaleString('pt-BR')} ${total === 1 ? 'caso' : 'casos'}`;
    if (!isFiltered(filters)) return cases;
    return `${cases} ${total === 1 ? 'encontrado' : 'encontrados'}`;
}

/** Every case, or the ones the signed-in person answers for: the same choice as the filter "Responsável". */
function WhoseCases({ filters, members }: { filters: Filters; members: Props['members'] }) {
    const { auth } = usePage<{ auth?: { user?: { id?: number } | null } }>().props;
    const me = members.find((member) => member.id === auth?.user?.id);
    if (!me) return null;
    const chosen = filters.values.responsible_user_id;
    const whose = { '': 'all', [String(me.id)]: 'mine' }[chosen] ?? 'other';
    return (
        <Segmented
            label="Casos de quem"
            value={whose}
            options={[
                { value: 'all', label: 'Todos' },
                { value: 'mine', label: 'Meus' },
            ]}
            onChange={(next) => filters.set('responsible_user_id', next === 'mine' ? String(me.id) : '')}
        />
    );
}

function EmptyCases({ filters, canManage }: { filters: Filters; canManage: boolean }) {
    if (filters.active) {
        return (
            <EmptyState
                icon={<SearchIcon className="size-5" />}
                title="Nenhum caso corresponde aos filtros."
                action={
                    <Button variant="secondary" onClick={filters.clear}>
                        Limpar filtros
                    </Button>
                }
            >
                Ajuste a busca ou veja todos os casos.
            </EmptyState>
        );
    }
    return (
        <EmptyState
            icon={<CaseIcon className="size-5" />}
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

function MissingDates({ count }: { count: number }) {
    return (
        <Notice
            tone="warning"
            action={
                <Link href="/erp/juridico/processos/sem-encerramento" className={buttonClasses('secondary', 'sm')}>
                    {closingDateText.noticeAction}
                </Link>
            }
        >
            <strong>{closingDateText.notice(count)}</strong> {closingDateText.noticeHint}
        </Notice>
    );
}

export default function Index({ firm, cases, filters, members, practice_areas, client_polos, ...props }: Props) {
    const { can_manage, missing_closing_dates: undated = 0 } = props;
    const filterState = useCaseFilters(filters);
    const areaLabels = Object.fromEntries(practice_areas.map((area) => [area.value, area.label]));
    return (
        <ErpLayout
            firmName={firm.name}
            title="Processos"
            description={<p role="status">{countOf(cases.total, filters)}</p>}
            actions={
                <>
                    <WhoseCases filters={filterState} members={members} />
                    {can_manage && (
                        <Link href={NEW_CASE} className={buttonClasses('primary')}>
                            Novo caso
                        </Link>
                    )}
                </>
            }
        >
            <Head title="Processos — ActaZ" />
            <div className="space-y-6">
                <FlashStatus />
                {undated > 0 && <MissingDates count={undated} />}
                <CaseFiltersBar
                    filters={filterState}
                    members={members}
                    practiceAreas={practice_areas}
                    clientPolos={client_polos}
                />
                {cases.data.length === 0 ? (
                    <EmptyCases filters={filterState} canManage={can_manage} />
                ) : (
                    <CasesTable rows={cases.data} areaLabels={areaLabels} />
                )}
                <Pagination links={cases.links} />
            </div>
        </ErpLayout>
    );
}
