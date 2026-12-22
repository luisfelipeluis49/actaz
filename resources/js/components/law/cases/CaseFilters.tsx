import {
    FilterBar,
    FilterGroup,
    type Filters,
    FilterSearch,
    FilterSelect,
    type SelectOption,
    useFilters,
} from '@/components/ui';

import { caseStatusLabels, caseTypeLabels, clientPoloOptions } from '../../../i18n/cases';

export interface CaseFilters {
    q: string;
    status: string | null;
    case_type: string | null;
    practice_area: string | null;
    client_polo: string | null;
    responsible_user_id: number | null;
}

/** Beside "Polo do cliente" the side alone says it. */
const poloNames = { ativo: 'Ativo', passivo: 'Passivo', terceiro: 'Terceiro' };

const toOptions = (labels: Record<string, string>): SelectOption[] =>
    Object.entries(labels).map(([value, label]) => ({ value, label }));

export function useCaseFilters(filters: CaseFilters): Filters {
    const { q, status, case_type, practice_area, client_polo, responsible_user_id } = filters;
    return useFilters('/erp/juridico/processos', {
        q,
        status,
        case_type,
        practice_area,
        client_polo,
        responsible_user_id,
    });
}

interface Props {
    filters: Filters;
    members: { id: number; name: string }[];
    practiceAreas: SelectOption[];
    clientPolos: string[];
}

/** Search and choices above the case table (#26). */
export default function CaseFiltersBar({ filters, members, practiceAreas, clientPolos }: Props) {
    const people = members.map((member) => ({ value: String(member.id), label: member.name }));
    return (
        <FilterBar label="Buscar casos" filters={filters}>
            <FilterSearch name="q" label="Buscar" placeholder="Número CNJ, título ou cliente" />
            <FilterGroup>
                <FilterSelect name="status" label="Situação" empty="Todas" options={toOptions(caseStatusLabels)} />
                <FilterSelect name="case_type" label="Tipo" empty="Todos" options={toOptions(caseTypeLabels)} />
                <FilterSelect name="practice_area" label="Área" empty="Todas" options={practiceAreas} />
                <FilterSelect
                    name="client_polo"
                    label="Polo do cliente"
                    empty="Todos"
                    options={clientPoloOptions(clientPolos, poloNames)}
                />
                <FilterSelect name="responsible_user_id" label="Responsável" empty="Todos" options={people} />
            </FilterGroup>
        </FilterBar>
    );
}
