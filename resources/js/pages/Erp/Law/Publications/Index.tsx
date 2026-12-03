import { Head, Link, usePage } from '@inertiajs/react';
import { formatPlainDateBR } from '../../../../components/deadlines/CalculationTrail';
import Pagination, { type PaginatorLink } from '../../../../components/erp/Pagination';
import {
    labelFor,
    matchReasonLabels,
    publicationFilterLabels,
    publicationStatusLabels,
} from '../../../../i18n/publications';
import StaleTribunals, { type StaleTribunal } from '../../../../components/publications/StaleTribunals';
import ErpLayout from '../../../../layouts/ErpLayout';

interface PublicationRow {
    id: number;
    tribunal: string;
    court_unit: string | null;
    case_number: string | null;
    communication_type: string | null;
    availability_date: string;
    publication_date: string | null;
    status: string;
    match_reason: string | null;
    legal_case_id: number | null;
    case_title: string | null;
    suggested_user_name: string | null;
    cancelled: boolean;
    is_new: boolean;
}

interface Props {
    firm: { id: number; name: string };
    publications: {
        data: PublicationRow[];
        links: PaginatorLink[];
        total: number;
    };
    filters: { status: string };
    counts: { key: string; count: number }[];
    stale_tribunals: StaleTribunal[];
    can_audit: boolean;
}

export default function PublicationsIndex({ firm, publications, filters, counts, stale_tribunals, can_audit }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;

    return (
        <ErpLayout firmName={firm.name} title="Publicações">
            <Head title="Publicações — ActaZ" />

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}

            <StaleTribunals tribunals={stale_tribunals} />
            {can_audit && (
                <p className="mb-4 text-sm">
                    <Link
                        href="/erp/juridico/reconciliacao-cadernos"
                        className="text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                    >
                        Auditoria da reconciliação dos cadernos do DJEN
                    </Link>
                </p>
            )}

            <p className="mb-4 max-w-3xl text-sm text-slate-600">
                Intimações capturadas do DJEN para os processos do escritório e para as inscrições na OAB dos seus
                advogados. Guardamos apenas o que corresponde ao escritório. A data de publicação é calculada pelo motor
                de prazos (Art. 224, §2º, CPC).
            </p>

            <nav aria-label="Filtros de publicações" className="mb-4 flex flex-wrap gap-2">
                {counts.map(({ key, count }) => {
                    const active = filters.status === key;
                    return (
                        <Link
                            key={key}
                            href={`/erp/juridico/publicacoes?status=${key}`}
                            aria-current={active ? 'page' : undefined}
                            className={`rounded-full border px-3 py-1 text-sm focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600 ${
                                active
                                    ? 'border-indigo-600 bg-indigo-600 text-white'
                                    : 'border-slate-300 bg-white text-slate-700 hover:bg-slate-100'
                            }`}
                        >
                            {labelFor(publicationFilterLabels, key)} <span aria-hidden="true">·</span> {count}
                        </Link>
                    );
                })}
            </nav>

            <div
                className="overflow-x-auto rounded-xl border border-slate-200 bg-white focus-visible:outline-2 focus-visible:outline-indigo-600"
                tabIndex={0}
                role="region"
                aria-label="Lista de publicações"
            >
                <table className="min-w-full divide-y divide-slate-200 text-sm">
                    <caption className="sr-only">
                        Publicações — {labelFor(publicationFilterLabels, filters.status)} ({publications.total})
                    </caption>
                    <thead className="bg-slate-50 text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                        <tr>
                            <th scope="col" className="px-4 py-3">
                                Disponibilização
                            </th>
                            <th scope="col" className="px-4 py-3">
                                Publicação
                            </th>
                            <th scope="col" className="px-4 py-3">
                                Tribunal / órgão
                            </th>
                            <th scope="col" className="px-4 py-3">
                                Processo
                            </th>
                            <th scope="col" className="px-4 py-3">
                                Tipo
                            </th>
                            <th scope="col" className="px-4 py-3">
                                Situação
                            </th>
                        </tr>
                    </thead>
                    <tbody className="divide-y divide-slate-200">
                        {publications.data.length === 0 && (
                            <tr>
                                <td colSpan={6} className="px-4 py-8 text-center text-slate-500">
                                    Nenhuma publicação neste filtro.
                                </td>
                            </tr>
                        )}
                        {publications.data.map((row) => (
                            <tr key={row.id} className={row.is_new ? 'bg-indigo-50/40' : undefined}>
                                <td className="px-4 py-3 whitespace-nowrap">
                                    <Link
                                        href={`/erp/juridico/publicacoes/${row.id}`}
                                        className="font-medium text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                                    >
                                        {formatPlainDateBR(row.availability_date)}
                                    </Link>
                                    {row.is_new && (
                                        <span className="ml-2 rounded bg-indigo-100 px-1.5 py-0.5 text-xs font-medium text-indigo-800">
                                            Nova
                                        </span>
                                    )}
                                </td>
                                <td className="px-4 py-3 whitespace-nowrap">
                                    {row.publication_date ? formatPlainDateBR(row.publication_date) : '—'}
                                </td>
                                <td className="px-4 py-3">
                                    <span className="font-medium">{row.tribunal}</span>
                                    {row.court_unit && <span className="block text-slate-500">{row.court_unit}</span>}
                                </td>
                                <td className="px-4 py-3">
                                    {row.legal_case_id && row.case_title ? (
                                        <Link
                                            href={`/erp/juridico/cases/${row.legal_case_id}`}
                                            className="text-indigo-700 hover:underline"
                                        >
                                            {row.case_title}
                                        </Link>
                                    ) : (
                                        <span className="text-slate-500">Não vinculada</span>
                                    )}
                                    {row.case_number && (
                                        <span className="block font-mono text-xs text-slate-500">
                                            {row.case_number}
                                        </span>
                                    )}
                                    {!row.legal_case_id && row.suggested_user_name && (
                                        <span className="block text-xs text-slate-500">
                                            Advogado(a): {row.suggested_user_name}
                                        </span>
                                    )}
                                </td>
                                <td className="px-4 py-3">{row.communication_type ?? '—'}</td>
                                <td className="px-4 py-3">
                                    <span className="block">{labelFor(publicationStatusLabels, row.status)}</span>
                                    {row.match_reason && (
                                        <span className="block text-xs text-slate-500">
                                            {labelFor(matchReasonLabels, row.match_reason)}
                                        </span>
                                    )}
                                    {row.cancelled && (
                                        <span className="mt-1 inline-block rounded bg-red-100 px-1.5 py-0.5 text-xs font-medium text-red-800">
                                            Cancelada na fonte
                                        </span>
                                    )}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>

            <div className="mt-4">
                <Pagination links={publications.links} />
            </div>
        </ErpLayout>
    );
}
