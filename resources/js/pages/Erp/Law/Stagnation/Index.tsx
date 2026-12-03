import { Head, Link, router, usePage } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { buttonClass, controlClass } from '../../../../components/agenda/ui';
import { formatPlainDateBR } from '../../../../components/deadlines/CalculationTrail';
import Pagination, { type PaginatorLink } from '../../../../components/erp/Pagination';
import DismissDialog from '../../../../components/stagnation/DismissDialog';
import type { StagnationAlertRow } from '../../../../components/stagnation/types';
import { stagnationAlertMessage, stagnationStrings as t } from '../../../../i18n/stagnation';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Filters {
    scope: string;
    status: string;
    practice_area: string | null;
}

interface Props {
    firm: { id: number; name: string };
    alerts: { data: StagnationAlertRow[]; links: PaginatorLink[]; total: number };
    filters: Filters;
    practice_areas: { value: string; label: string }[];
    can_manage_rules: boolean;
    today: string;
}

export default function StagnationIndex({ firm, alerts, filters, practice_areas, can_manage_rules, today }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;
    const [scope, setScope] = useState(filters.scope);
    const [alertStatus, setAlertStatus] = useState(filters.status);
    const [area, setArea] = useState(filters.practice_area ?? '');
    const [dismissing, setDismissing] = useState<StagnationAlertRow | null>(null);
    const areaLabel = (slug: string | null) => practice_areas.find((a) => a.value === slug)?.label ?? slug ?? '—';

    const applyFilters = (event: FormEvent) => {
        event.preventDefault();
        const query: Record<string, string> = { scope, status: alertStatus };
        if (area) {
            query.practice_area = area;
        }
        router.get('/erp/juridico/processos-parados', query, {
            preserveState: true,
        });
    };

    return (
        <ErpLayout firmName={firm.name} title={t.title}>
            <Head title={`${t.title} — ActaZ`} />

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}

            <div className="mb-4 flex flex-wrap items-start justify-between gap-4">
                <p className="max-w-3xl text-sm text-slate-600">{t.intro}</p>
                {can_manage_rules && (
                    <Link href="/erp/juridico/processos-parados/regras" className={buttonClass.secondary}>
                        {t.rulesLink}
                    </Link>
                )}
            </div>

            <form
                onSubmit={applyFilters}
                aria-label={t.filters.label}
                className="mb-4 flex flex-wrap items-end gap-3 rounded-xl border border-slate-200 bg-white p-4"
            >
                <div className="flex flex-col gap-1">
                    <label htmlFor="stagnation-scope" className="text-sm font-medium text-slate-700">
                        {t.filters.scope}
                    </label>
                    <select
                        id="stagnation-scope"
                        className={controlClass}
                        value={scope}
                        onChange={(e) => setScope(e.target.value)}
                    >
                        <option value="mine">{t.filters.mine}</option>
                        <option value="all">{t.filters.all}</option>
                    </select>
                </div>
                <div className="flex flex-col gap-1">
                    <label htmlFor="stagnation-status" className="text-sm font-medium text-slate-700">
                        {t.filters.status}
                    </label>
                    <select
                        id="stagnation-status"
                        className={controlClass}
                        value={alertStatus}
                        onChange={(e) => setAlertStatus(e.target.value)}
                    >
                        <option value="open">{t.filters.open}</option>
                        <option value="dismissed">{t.filters.dismissed}</option>
                    </select>
                </div>
                <div className="flex flex-col gap-1">
                    <label htmlFor="stagnation-area" className="text-sm font-medium text-slate-700">
                        {t.filters.practiceArea}
                    </label>
                    <select
                        id="stagnation-area"
                        className={controlClass}
                        value={area}
                        onChange={(e) => setArea(e.target.value)}
                    >
                        <option value="">{t.filters.anyArea}</option>
                        {practice_areas.map((option) => (
                            <option key={option.value} value={option.value}>
                                {option.label}
                            </option>
                        ))}
                    </select>
                </div>
                <button type="submit" className={buttonClass.primary}>
                    {t.filters.apply}
                </button>
            </form>

            <div
                className="overflow-x-auto rounded-xl border border-slate-200 bg-white focus-visible:outline-2 focus-visible:outline-indigo-600"
                tabIndex={0}
                role="region"
                aria-label={t.title}
            >
                <table className="min-w-full divide-y divide-slate-200 text-sm">
                    <caption className="sr-only">
                        {t.title} ({alerts.total})
                    </caption>
                    <thead className="bg-slate-50 text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                        <tr>
                            <th scope="col" className="px-4 py-3">
                                {t.columns.case}
                            </th>
                            <th scope="col" className="px-4 py-3">
                                {t.columns.responsible}
                            </th>
                            <th scope="col" className="px-4 py-3">
                                {t.lastMovementOrMilestone}
                            </th>
                            <th scope="col" className="px-4 py-3">
                                {t.columns.days}
                            </th>
                            <th scope="col" className="px-4 py-3">
                                {t.columns.threshold}
                            </th>
                            <th scope="col" className="px-4 py-3">
                                <span className="sr-only">{t.columns.actions}</span>
                            </th>
                        </tr>
                    </thead>
                    <tbody className="divide-y divide-slate-200">
                        {alerts.data.length === 0 && (
                            <tr>
                                <td colSpan={6} className="px-4 py-8 text-center text-slate-500">
                                    {t.empty}
                                </td>
                            </tr>
                        )}
                        {alerts.data.map((row) => (
                            <tr key={row.id}>
                                <td className="px-4 py-3">
                                    <Link
                                        href={`/erp/juridico/cases/${row.legal_case_id}`}
                                        className="font-medium text-indigo-700 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                                    >
                                        {row.case_title}
                                    </Link>
                                    {row.case_number && (
                                        <span className="block font-mono text-xs text-slate-500">
                                            {row.case_number}
                                        </span>
                                    )}
                                    <span className="block text-xs text-slate-500">{areaLabel(row.practice_area)}</span>
                                    <span className="mt-1 block text-xs font-medium text-slate-700">
                                        {t.kinds[row.kind] ?? row.kind}
                                    </span>
                                    {row.kind !== 'threshold' && (
                                        <span className="block text-xs text-amber-800">
                                            {stagnationAlertMessage(row, formatPlainDateBR)}
                                        </span>
                                    )}
                                    {row.status === 'dismissed' && row.dismissed_reason && (
                                        <span className="mt-1 block text-xs text-slate-600">
                                            {row.dismissed_reason}
                                        </span>
                                    )}
                                    {row.status === 'dismissed' && row.dismissed_until && (
                                        <span className="block text-xs text-slate-600">
                                            {t.dismissedUntil(formatPlainDateBR(row.dismissed_until))}
                                        </span>
                                    )}
                                </td>
                                <td className="px-4 py-3">{row.responsible_name ?? t.noResponsible}</td>
                                <td className="px-4 py-3 whitespace-nowrap">
                                    {formatPlainDateBR(row.last_movement_on)}
                                </td>
                                <td className="px-4 py-3 whitespace-nowrap font-semibold text-amber-800">
                                    {t.daysValue(row.days_without_movement)}
                                </td>
                                <td className="px-4 py-3 whitespace-nowrap">{t.daysValue(row.threshold_days)}</td>
                                <td className="px-4 py-3 text-right">
                                    {row.can_dismiss && (
                                        <button
                                            type="button"
                                            className={buttonClass.small}
                                            onClick={() => setDismissing(row)}
                                        >
                                            {t.dismiss}
                                            <span className="sr-only">: {row.case_title}</span>
                                        </button>
                                    )}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>

            <div className="mt-4">
                <Pagination links={alerts.links} />
            </div>

            {dismissing && <DismissDialog alert={dismissing} today={today} onClose={() => setDismissing(null)} />}
        </ErpLayout>
    );
}
