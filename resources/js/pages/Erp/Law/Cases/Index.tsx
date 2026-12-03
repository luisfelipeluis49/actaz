import { Head, Link, router, usePage } from '@inertiajs/react';
import { type ChangeEvent, type FormEvent, useState } from 'react';
import CaseStatusBadge from '../../../../components/erp/CaseStatusBadge';
import Pagination, { type PaginatorLink } from '../../../../components/erp/Pagination';
import { caseStatusLabels, caseTypeLabels, formatTimestampBR, labelFor } from '../../../../i18n/cases';
import SealedBadge from '../../../../components/law/SealedBadge';
import ErpLayout from '../../../../layouts/ErpLayout';

interface CaseRow {
    id: number;
    title: string;
    case_type: string;
    case_number: string | null;
    subject: string | null;
    is_sealed: boolean;
    status: string;
    practice_area: string | null;
    court: string | null;
    client_name: string | null;
    responsible_name: string | null;
    updated_at: string;
}

interface Filters {
    q: string;
    status: string | null;
    case_type: string | null;
    practice_area: string | null;
    responsible_user_id: number | null;
}

interface Props {
    firm: { id: number; name: string };
    cases: { data: CaseRow[]; links: PaginatorLink[]; total: number };
    filters: Filters;
    members: { id: number; name: string }[];
    practice_areas: { value: string; label: string }[];
    can_manage: boolean;
}

type FilterForm = Record<'q' | 'status' | 'case_type' | 'practice_area' | 'responsible_user_id', string>;

const EMPTY_FILTERS: FilterForm = { q: '', status: '', case_type: '', practice_area: '', responsible_user_id: '' };

const fieldClass =
    'w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm focus:outline-none focus-visible:ring-2 focus-visible:ring-slate-900';
const primaryButton =
    'rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900';
const secondaryButton =
    'rounded-lg border border-slate-300 bg-white px-4 py-2 text-sm text-slate-700 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900';

export default function Index({ firm, cases, filters, members, practice_areas, can_manage }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;
    const [form, setForm] = useState<FilterForm>({
        q: filters.q ?? '',
        status: filters.status ?? '',
        case_type: filters.case_type ?? '',
        practice_area: filters.practice_area ?? '',
        responsible_user_id: filters.responsible_user_id ? String(filters.responsible_user_id) : '',
    });
    const hasFilters = Object.values(form).some((value) => value !== '');
    const areaLabels = Object.fromEntries(practice_areas.map((area) => [area.value, area.label]));

    const apply = (values: FilterForm) => {
        const query = Object.fromEntries(Object.entries(values).filter(([, value]) => value !== ''));
        router.get('/erp/juridico/processos', query, { preserveState: true, replace: true });
    };

    const submit = (event: FormEvent) => {
        event.preventDefault();
        apply(form);
    };

    const clear = () => {
        setForm(EMPTY_FILTERS);
        apply(EMPTY_FILTERS);
    };

    const change = (key: keyof FilterForm) => (event: ChangeEvent<HTMLInputElement | HTMLSelectElement>) =>
        setForm((current) => ({ ...current, [key]: event.target.value }));

    return (
        <ErpLayout firmName={firm.name} title="Processos & Casos">
            <Head title="Processos & Casos — ActaZ" />

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}

            <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
                <p className="text-sm text-slate-600" aria-live="polite">
                    {cases.total === 1 ? '1 caso encontrado' : `${cases.total} casos encontrados`}
                </p>
                {can_manage && (
                    <Link href="/erp/juridico/processos/novo" className={primaryButton}>
                        Novo caso
                    </Link>
                )}
            </div>

            <form
                role="search"
                aria-label="Buscar casos"
                onSubmit={submit}
                className="mb-6 grid gap-3 rounded-xl border border-slate-200 bg-white p-4 md:grid-cols-6"
            >
                <div className="md:col-span-2">
                    <label htmlFor="q" className="mb-1 block text-xs font-medium text-slate-700">
                        Buscar
                    </label>
                    <input
                        id="q"
                        type="search"
                        value={form.q}
                        onChange={change('q')}
                        placeholder="Número CNJ, título ou cliente"
                        className={fieldClass}
                    />
                </div>
                <FilterSelect
                    id="status"
                    label="Situação"
                    value={form.status}
                    onChange={change('status')}
                    empty="Todas"
                >
                    {Object.entries(caseStatusLabels).map(([value, label]) => (
                        <option key={value} value={value}>
                            {label}
                        </option>
                    ))}
                </FilterSelect>
                <FilterSelect
                    id="case_type"
                    label="Tipo"
                    value={form.case_type}
                    onChange={change('case_type')}
                    empty="Todos"
                >
                    {Object.entries(caseTypeLabels).map(([value, label]) => (
                        <option key={value} value={value}>
                            {label}
                        </option>
                    ))}
                </FilterSelect>
                <FilterSelect
                    id="practice_area"
                    label="Área de atuação"
                    value={form.practice_area}
                    onChange={change('practice_area')}
                    empty="Todas"
                >
                    {practice_areas.map((area) => (
                        <option key={area.value} value={area.value}>
                            {area.label}
                        </option>
                    ))}
                </FilterSelect>
                <FilterSelect
                    id="responsible_user_id"
                    label="Responsável"
                    value={form.responsible_user_id}
                    onChange={change('responsible_user_id')}
                    empty="Todos"
                >
                    {members.map((member) => (
                        <option key={member.id} value={member.id}>
                            {member.name}
                        </option>
                    ))}
                </FilterSelect>
                <div className="flex gap-2 md:col-span-6">
                    <button type="submit" className={primaryButton}>
                        Filtrar
                    </button>
                    {hasFilters && (
                        <button type="button" onClick={clear} className={secondaryButton}>
                            Limpar filtros
                        </button>
                    )}
                </div>
            </form>

            {cases.data.length === 0 ? (
                <div className="rounded-xl border border-dashed border-slate-300 bg-white p-10 text-center">
                    <h2 className="text-base font-semibold text-slate-900">
                        {hasFilters ? 'Nenhum caso corresponde aos filtros.' : 'Nenhum caso cadastrado ainda.'}
                    </h2>
                    <p className="mt-2 text-sm text-slate-600">
                        {hasFilters
                            ? 'Ajuste a busca ou limpe os filtros para ver todos os casos.'
                            : 'Cadastre processos judiciais e casos extrajudiciais para acompanhar prazos, tarefas e histórico.'}
                    </p>
                </div>
            ) : (
                <div className="overflow-x-auto rounded-xl border border-slate-200 bg-white">
                    <table className="min-w-full divide-y divide-slate-200 text-sm">
                        <caption className="sr-only">Casos do escritório</caption>
                        <thead className="bg-slate-50 text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                            <tr>
                                <th scope="col" className="px-4 py-3">
                                    Caso
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Cliente
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Área
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Responsável
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Situação
                                </th>
                                <th scope="col" className="px-4 py-3">
                                    Atualizado em
                                </th>
                            </tr>
                        </thead>
                        <tbody className="divide-y divide-slate-200">
                            {cases.data.map((row) => (
                                <tr key={row.id} className="hover:bg-slate-50">
                                    <td className="px-4 py-3">
                                        <Link
                                            href={`/erp/juridico/cases/${row.id}`}
                                            className="font-medium text-slate-900 underline-offset-2 hover:underline focus-visible:outline-2 focus-visible:outline-slate-900"
                                        >
                                            {row.title}
                                        </Link>
                                        {row.is_sealed && (
                                            <span className="ml-2">
                                                <SealedBadge />
                                            </span>
                                        )}
                                        <p className="mt-0.5 text-xs text-slate-500">
                                            {labelFor(caseTypeLabels, row.case_type)}
                                            {' · '}
                                            {row.case_type === 'judicial'
                                                ? (row.case_number ?? 'Sem número CNJ')
                                                : (row.subject ?? '—')}
                                        </p>
                                    </td>
                                    <td className="px-4 py-3 text-slate-700">{row.client_name ?? '—'}</td>
                                    <td className="px-4 py-3 text-slate-700">
                                        {labelFor(areaLabels, row.practice_area)}
                                    </td>
                                    <td className="px-4 py-3 text-slate-700">{row.responsible_name ?? '—'}</td>
                                    <td className="px-4 py-3">
                                        <CaseStatusBadge status={row.status} />
                                    </td>
                                    <td className="px-4 py-3 text-slate-600">{formatTimestampBR(row.updated_at)}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}

            <div className="mt-4">
                <Pagination links={cases.links} />
            </div>
        </ErpLayout>
    );
}

interface FilterSelectProps {
    id: string;
    label: string;
    value: string;
    empty: string;
    onChange: (event: ChangeEvent<HTMLSelectElement>) => void;
    children: React.ReactNode;
}

function FilterSelect({ id, label, value, empty, onChange, children }: FilterSelectProps) {
    return (
        <div>
            <label htmlFor={id} className="mb-1 block text-xs font-medium text-slate-700">
                {label}
            </label>
            <select id={id} value={value} onChange={onChange} className={fieldClass}>
                <option value="">{empty}</option>
                {children}
            </select>
        </div>
    );
}
