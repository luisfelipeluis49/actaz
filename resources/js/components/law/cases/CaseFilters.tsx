import { router } from '@inertiajs/react';
import { type ChangeEvent, type FormEvent, type ReactNode, useState } from 'react';

import { GlassButton } from '@/components/liquid-glass';
import { Input, Select, type SelectOption } from '@/components/ui';

import { caseStatusLabels, caseTypeLabels, clientPoloOptions } from '../../../i18n/cases';

export interface CaseFilters {
    q: string;
    status: string | null;
    case_type: string | null;
    practice_area: string | null;
    client_polo: string | null;
    responsible_user_id: number | null;
}

export type FilterForm = Record<
    'q' | 'status' | 'case_type' | 'practice_area' | 'client_polo' | 'responsible_user_id',
    string
>;

const EMPTY_FILTERS: FilterForm = {
    q: '',
    status: '',
    case_type: '',
    practice_area: '',
    client_polo: '',
    responsible_user_id: '',
};

const toOptions = (labels: Record<string, string>): SelectOption[] =>
    Object.entries(labels).map(([value, label]) => ({ value, label }));

/** Filter state for the case list; `apply` replaces the URL query (empty values are dropped). */
export function useCaseFilters(filters: CaseFilters) {
    const [form, setForm] = useState<FilterForm>({
        q: filters.q ?? '',
        status: filters.status ?? '',
        case_type: filters.case_type ?? '',
        practice_area: filters.practice_area ?? '',
        client_polo: filters.client_polo ?? '',
        responsible_user_id: filters.responsible_user_id ? String(filters.responsible_user_id) : '',
    });
    const apply = (values: FilterForm) => {
        const query = Object.fromEntries(Object.entries(values).filter(([, value]) => value !== ''));
        router.get('/erp/juridico/processos', query, { preserveState: true, replace: true });
    };
    const clear = () => {
        setForm(EMPTY_FILTERS);
        apply(EMPTY_FILTERS);
    };
    const change = (key: keyof FilterForm) => (event: ChangeEvent<HTMLInputElement | HTMLSelectElement>) =>
        setForm((current) => ({ ...current, [key]: event.target.value }));
    const hasFilters = Object.values(form).some((value) => value !== '');
    return { form, apply, clear, change, hasFilters };
}

interface Props {
    state: ReturnType<typeof useCaseFilters>;
    members: { id: number; name: string }[];
    practiceAreas: SelectOption[];
    clientPolos: string[];
}

/** A toolbar control: visually unlabelled (the placeholder names it), but labelled for assistive tech. */
function ToolbarField({
    id,
    label,
    className,
    children,
}: {
    id: string;
    label: string;
    className: string;
    children: ReactNode;
}) {
    return (
        <div className={className}>
            <label htmlFor={id} className="sr-only">
                {label}
            </label>
            {children}
        </div>
    );
}

function FilterSelect({
    id,
    label,
    empty,
    options,
    state,
}: {
    id: keyof FilterForm;
    label: string;
    empty: string;
    options: SelectOption[];
    state: Props['state'];
}) {
    return (
        <ToolbarField id={id} label={label} className="w-40">
            <Select
                id={id}
                value={state.form[id]}
                onChange={state.change(id)}
                placeholder={`${label}: ${empty.toLowerCase()}`}
                options={options}
            />
        </ToolbarField>
    );
}

function SearchField({ state }: { state: Props['state'] }) {
    return (
        <ToolbarField id="q" label="Buscar" className="w-full sm:w-72">
            <Input
                id="q"
                type="search"
                value={state.form.q}
                onChange={state.change('q')}
                placeholder="Número CNJ, título ou cliente"
            />
        </ToolbarField>
    );
}

function ClassificationFilters({ state, practiceAreas, clientPolos }: Omit<Props, 'members'>) {
    return (
        <>
            <FilterSelect
                id="status"
                label="Situação"
                empty="Todas"
                options={toOptions(caseStatusLabels)}
                state={state}
            />
            <FilterSelect id="case_type" label="Tipo" empty="Todos" options={toOptions(caseTypeLabels)} state={state} />
            <FilterSelect
                id="practice_area"
                label="Área de atuação"
                empty="Todas"
                options={practiceAreas}
                state={state}
            />
            <FilterSelect
                id="client_polo"
                label="Polo do cliente"
                empty="Todos"
                options={clientPoloOptions(clientPolos)}
                state={state}
            />
        </>
    );
}

function FilterFields({ state, members, practiceAreas, clientPolos }: Props) {
    const memberOptions = members.map((member) => ({ value: String(member.id), label: member.name }));
    return (
        <>
            <SearchField state={state} />
            <ClassificationFilters state={state} practiceAreas={practiceAreas} clientPolos={clientPolos} />
            <FilterSelect
                id="responsible_user_id"
                label="Responsável"
                empty="Todos"
                options={memberOptions}
                state={state}
            />
        </>
    );
}

/** Search and filters toolbar above the case table (#26): one 40px row of controls that wraps. */
export default function CaseFiltersForm(props: Props) {
    const { state } = props;
    const submit = (event: FormEvent) => {
        event.preventDefault();
        state.apply(state.form);
    };

    return (
        <form
            role="search"
            aria-label="Buscar casos"
            onSubmit={submit}
            className="mb-4 flex flex-wrap items-center gap-2"
        >
            <FilterFields {...props} />
            <GlassButton type="submit">Filtrar</GlassButton>
            {state.hasFilters && (
                <GlassButton type="button" onClick={state.clear}>
                    Limpar filtros
                </GlassButton>
            )}
        </form>
    );
}
