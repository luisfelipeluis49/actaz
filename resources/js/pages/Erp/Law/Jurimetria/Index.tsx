import { Head, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { outcomeLabels, jurimetriaText as t } from '../../../../i18n/jurimetria';
import ErpLayout from '../../../../layouts/ErpLayout';

const PATH = '/erp/juridico/jurimetria';

interface Summary {
    n: number;
    merits: number;
    successes: number;
    settlements: number;
    success_bp: number | null;
    success_low_bp: number | null;
    success_high_bp: number | null;
    settlement_bp: number | null;
    average_days: number | null;
}

interface Group extends Summary {
    key: string;
    label: string;
}

interface Estimate {
    basis: 'area_court' | 'area';
    sample: number;
    success_bp: number;
    low_bp: number;
    high_bp: number;
    settlement_bp: number;
    similar: number;
}

interface Props {
    firm: { name: string };
    filters: {
        de: string;
        ate: string;
        responsavel: number | null;
        processo: number | null;
    };
    members: { id: number; name: string }[];
    overview: {
        total: Summary | null;
        distribution: { outcome: string; n: number }[];
        dimensions: { key: keyof typeof t.dimensions; groups: Group[] }[];
    };
    open_cases: {
        id: number;
        title: string;
        practice_area: string | null;
        court: string | null;
    }[];
    estimate: { case_id: number; estimate: Estimate | null } | null;
}

const integer = new Intl.NumberFormat('pt-BR');
const percent = new Intl.NumberFormat('pt-BR', {
    style: 'percent',
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
});

function pct(bp: number | null): string {
    return bp === null ? t.empty : percent.format(bp / 10000);
}

function days(value: number | null): string {
    return value === null ? t.empty : `${integer.format(value)} ${t.days}`;
}

function interval(low: number | null, high: number | null): string {
    return low === null || high === null ? t.empty : `${pct(low)} a ${pct(high)}`;
}

export default function JurimetriaIndex({ firm, filters, members, overview, open_cases, estimate }: Props) {
    const errors = usePage().props.errors as Record<string, string> | undefined;
    const form = useForm({
        de: filters.de,
        ate: filters.ate,
        responsavel: filters.responsavel === null ? '' : String(filters.responsavel),
        processo: filters.processo === null ? '' : String(filters.processo),
    });
    const fieldErrors = { ...errors, ...form.errors } as Record<string, string | undefined>;

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        form.get(PATH, { preserveScroll: true, preserveState: true });
    }

    const reportQuery = new URLSearchParams({
        aba: 'exito',
        de: filters.de,
        ate: filters.ate,
    });
    if (filters.responsavel !== null) {
        reportQuery.set('responsavel', String(filters.responsavel));
    }
    const total = overview.total;

    return (
        <ErpLayout firmName={firm.name} title={t.title}>
            <Head title={`${t.title} — ActaZ`} />
            <div className="space-y-6">
                <header className="space-y-1">
                    <h1 className="text-2xl font-semibold">{t.title}</h1>
                    <p className="text-sm text-slate-600">{t.intro}</p>
                    <p className="text-sm text-slate-600">{t.privacy}</p>
                </header>

                <form
                    onSubmit={submit}
                    noValidate
                    className="grid gap-4 rounded-lg border border-slate-200 bg-white p-4 sm:grid-cols-2 lg:grid-cols-4"
                >
                    <fieldset className="contents">
                        <legend className="sr-only">{t.filters}</legend>
                        <div className="grid gap-1">
                            <label htmlFor="juri-de" className="text-sm font-medium">
                                {t.from}
                            </label>
                            <input
                                id="juri-de"
                                type="month"
                                value={form.data.de}
                                onChange={(e) => form.setData('de', e.target.value)}
                                aria-invalid={fieldErrors.de ? true : undefined}
                                className="rounded-md border border-slate-300 px-2 py-1.5 text-sm"
                            />
                            {fieldErrors.de && <p className="text-sm text-red-700">{fieldErrors.de}</p>}
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="juri-ate" className="text-sm font-medium">
                                {t.to}
                            </label>
                            <input
                                id="juri-ate"
                                type="month"
                                value={form.data.ate}
                                onChange={(e) => form.setData('ate', e.target.value)}
                                aria-invalid={fieldErrors.ate ? true : undefined}
                                className="rounded-md border border-slate-300 px-2 py-1.5 text-sm"
                            />
                            {fieldErrors.ate && <p className="text-sm text-red-700">{fieldErrors.ate}</p>}
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="juri-responsavel" className="text-sm font-medium">
                                {t.responsible}
                            </label>
                            <select
                                id="juri-responsavel"
                                value={form.data.responsavel}
                                onChange={(e) => form.setData('responsavel', e.target.value)}
                                className="rounded-md border border-slate-300 px-2 py-1.5 text-sm"
                            >
                                <option value="">{t.allMembers}</option>
                                {members.map((member) => (
                                    <option key={member.id} value={member.id}>
                                        {member.name}
                                    </option>
                                ))}
                            </select>
                            {fieldErrors.responsavel && (
                                <p className="text-sm text-red-700">{fieldErrors.responsavel}</p>
                            )}
                        </div>
                        <div className="flex items-end">
                            <button
                                type="submit"
                                className="rounded-md bg-slate-900 px-3 py-1.5 text-sm font-medium text-white"
                            >
                                {t.apply}
                            </button>
                        </div>
                    </fieldset>
                </form>

                <section aria-labelledby="juri-resumo" className="space-y-3">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <h2 id="juri-resumo" className="text-lg font-semibold">
                            {t.totals.n}
                        </h2>
                        <a
                            href={`/erp/relatorios?${reportQuery.toString()}`}
                            className="text-sm font-medium text-indigo-700 underline"
                        >
                            {t.reportsLink}
                        </a>
                    </div>
                    {total === null ? (
                        <p className="rounded-lg border border-slate-200 bg-white p-4 text-sm text-slate-600">
                            {t.insufficientHistory}
                        </p>
                    ) : (
                        <>
                            <dl className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                                <div className="rounded-lg border border-slate-200 bg-white p-4">
                                    <dt className="text-sm text-slate-600">{t.totals.n}</dt>
                                    <dd className="mt-1 text-xl font-semibold">{integer.format(total.n)}</dd>
                                </div>
                                <div className="rounded-lg border border-slate-200 bg-white p-4">
                                    <dt className="text-sm text-slate-600">{t.totals.success}</dt>
                                    <dd className="mt-1 text-xl font-semibold">{pct(total.success_bp)}</dd>
                                    <dd className="text-xs text-slate-500">
                                        {t.columns.interval}: {interval(total.success_low_bp, total.success_high_bp)}
                                    </dd>
                                </div>
                                <div className="rounded-lg border border-slate-200 bg-white p-4">
                                    <dt className="text-sm text-slate-600">{t.totals.settlement}</dt>
                                    <dd className="mt-1 text-xl font-semibold">{pct(total.settlement_bp)}</dd>
                                </div>
                                <div className="rounded-lg border border-slate-200 bg-white p-4">
                                    <dt className="text-sm text-slate-600">{t.totals.days}</dt>
                                    <dd className="mt-1 text-xl font-semibold">{days(total.average_days)}</dd>
                                </div>
                            </dl>
                            <p className="text-xs text-slate-500">{t.successHelp}</p>
                        </>
                    )}
                </section>

                {overview.distribution.length > 0 && (
                    <section aria-labelledby="juri-distribuicao" className="space-y-2">
                        <h2 id="juri-distribuicao" className="text-lg font-semibold">
                            {t.distribution}
                        </h2>
                        <ul className="grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
                            {overview.distribution.map((row) => (
                                <li
                                    key={row.outcome}
                                    className="flex items-center justify-between rounded-lg border border-slate-200 bg-white px-3 py-2 text-sm"
                                >
                                    <span>{outcomeLabels[row.outcome] ?? row.outcome}</span>
                                    <span className="font-semibold tabular-nums">{integer.format(row.n)}</span>
                                </li>
                            ))}
                        </ul>
                    </section>
                )}

                {total !== null &&
                    overview.dimensions.map((dimension) => (
                        <section key={dimension.key} aria-labelledby={`juri-${dimension.key}`} className="space-y-2">
                            <h2 id={`juri-${dimension.key}`} className="text-lg font-semibold">
                                {t.dimensions[dimension.key]}
                            </h2>
                            <div className="overflow-x-auto rounded-lg border border-slate-200 bg-white" tabIndex={0}>
                                <table className="min-w-full text-sm">
                                    <caption className="sr-only">{t.dimensions[dimension.key]}</caption>
                                    <thead className="bg-slate-50 text-left">
                                        <tr>
                                            <th scope="col" className="px-3 py-2 font-medium">
                                                {t.columns.group}
                                            </th>
                                            <th scope="col" className="px-3 py-2 font-medium">
                                                {t.columns.n}
                                            </th>
                                            <th scope="col" className="px-3 py-2 font-medium">
                                                {t.columns.success}
                                            </th>
                                            <th scope="col" className="px-3 py-2 font-medium">
                                                {t.columns.interval}
                                            </th>
                                            <th scope="col" className="px-3 py-2 font-medium">
                                                {t.columns.settlement}
                                            </th>
                                            <th scope="col" className="px-3 py-2 font-medium">
                                                {t.columns.days}
                                            </th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {dimension.groups.length === 0 && (
                                            <tr>
                                                <td colSpan={6} className="px-3 py-4 text-slate-600">
                                                    {t.noData}
                                                </td>
                                            </tr>
                                        )}
                                        {dimension.groups.map((group) => (
                                            <tr key={group.key} className="border-t border-slate-100">
                                                <th scope="row" className="px-3 py-2 text-left font-normal">
                                                    {group.label}
                                                </th>
                                                <td className="px-3 py-2 tabular-nums">{integer.format(group.n)}</td>
                                                <td className="px-3 py-2 tabular-nums">{pct(group.success_bp)}</td>
                                                <td className="px-3 py-2 tabular-nums">
                                                    {interval(group.success_low_bp, group.success_high_bp)}
                                                </td>
                                                <td className="px-3 py-2 tabular-nums">{pct(group.settlement_bp)}</td>
                                                <td className="px-3 py-2 tabular-nums">{days(group.average_days)}</td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        </section>
                    ))}

                <section
                    aria-labelledby="juri-estimativa"
                    className="space-y-3 rounded-xl border border-slate-200 bg-white p-6"
                >
                    <h2 id="juri-estimativa" className="text-lg font-semibold">
                        {t.estimate.title}
                    </h2>
                    <p className="text-sm text-slate-600">{t.estimate.help}</p>
                    <form onSubmit={submit} noValidate className="flex flex-wrap items-end gap-3">
                        <div className="grid gap-1">
                            <label htmlFor="juri-processo" className="text-sm font-medium">
                                {t.estimate.select}
                            </label>
                            <select
                                id="juri-processo"
                                value={form.data.processo}
                                onChange={(e) => form.setData('processo', e.target.value)}
                                aria-invalid={fieldErrors.processo ? true : undefined}
                                className="rounded-md border border-slate-300 px-2 py-1.5 text-sm"
                            >
                                <option value="">{t.estimate.choose}</option>
                                {open_cases.map((item) => (
                                    <option key={item.id} value={item.id}>
                                        {item.title}
                                    </option>
                                ))}
                            </select>
                            {fieldErrors.processo && <p className="text-sm text-red-700">{fieldErrors.processo}</p>}
                        </div>
                        <button
                            type="submit"
                            className="rounded-md bg-slate-900 px-3 py-1.5 text-sm font-medium text-white"
                        >
                            {t.estimate.submit}
                        </button>
                    </form>
                    {estimate &&
                        (estimate.estimate === null ? (
                            <p
                                role="status"
                                className="rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-900"
                            >
                                {t.estimate.insufficient}
                            </p>
                        ) : (
                            <div role="status" className="space-y-2">
                                <p className="text-sm text-slate-600">
                                    {estimate.estimate.basis === 'area_court'
                                        ? t.estimate.basisAreaCourt
                                        : t.estimate.basisArea}
                                </p>
                                <dl className="grid gap-3 sm:grid-cols-4">
                                    <div className="rounded-lg border border-slate-200 p-3">
                                        <dt className="text-sm text-slate-600">{t.estimate.sample}</dt>
                                        <dd className="mt-1 text-lg font-semibold">
                                            {integer.format(estimate.estimate.sample)}
                                        </dd>
                                    </div>
                                    <div className="rounded-lg border border-slate-200 p-3">
                                        <dt className="text-sm text-slate-600">{t.estimate.rate}</dt>
                                        <dd className="mt-1 text-lg font-semibold">
                                            {pct(estimate.estimate.success_bp)}
                                        </dd>
                                    </div>
                                    <div className="rounded-lg border border-slate-200 p-3">
                                        <dt className="text-sm text-slate-600">{t.estimate.interval}</dt>
                                        <dd className="mt-1 text-lg font-semibold">
                                            {interval(estimate.estimate.low_bp, estimate.estimate.high_bp)}
                                        </dd>
                                    </div>
                                    <div className="rounded-lg border border-slate-200 p-3">
                                        <dt className="text-sm text-slate-600">{t.estimate.settlement}</dt>
                                        <dd className="mt-1 text-lg font-semibold">
                                            {pct(estimate.estimate.settlement_bp)}
                                        </dd>
                                    </div>
                                </dl>
                            </div>
                        ))}
                </section>
            </div>
        </ErpLayout>
    );
}
