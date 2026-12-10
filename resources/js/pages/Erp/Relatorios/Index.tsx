import { Head, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { lossReasons } from '../../../i18n/crm';
import { reportsText } from '../../../i18n/relatorios';
import ErpLayout from '../../../layouts/ErpLayout';

const PATH = '/erp/relatorios';

type Format = 'text' | 'int' | 'brl' | 'pct_bp' | 'days';

interface Metric {
    label: string;
    format: Format;
    value: number | null;
}

interface Column {
    label: string;
    format: Format;
}

interface Props {
    firm: { name: string };
    tabs: string[];
    tab: string;
    filters: { de: string; ate: string; responsavel: number | null };
    members: { id: number; name: string }[];
    report: {
        metrics: Metric[];
        columns: Column[];
        rows: (string | number | null)[][];
    };
}

const brl = new Intl.NumberFormat('pt-BR', {
    style: 'currency',
    currency: 'BRL',
});
const integer = new Intl.NumberFormat('pt-BR');
const percent = new Intl.NumberFormat('pt-BR', {
    style: 'percent',
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
});

/** Formats a cell by the server's format key. Money arrives in cents and conversion in basis points. */
function formatValue(value: string | number | null, format: Format): string {
    if (value === null || value === undefined) {
        return reportsText.empty;
    }
    if (typeof value === 'string') {
        return value;
    }
    switch (format) {
        case 'brl':
            return brl.format(value / 100);
        case 'pct_bp':
            return percent.format(value / 10000);
        case 'days':
            return `${integer.format(value)} ${reportsText.days}`;
        default:
            return integer.format(value);
    }
}

/** Loss-reason keys show their pt-BR label; other cells show as the server sent them. */
function cellText(value: string | number | null, column: Column, rowLabelColumn: boolean): string {
    const labels = lossReasons as Record<string, string>;
    if (rowLabelColumn && typeof value === 'string' && labels[value]) {
        return labels[value];
    }
    return formatValue(value, column.format);
}

export default function RelatoriosIndex({ firm, tabs, tab, filters, members, report }: Props) {
    const errors = usePage().props.errors as Record<string, string> | undefined;
    const form = useForm({
        de: filters.de,
        ate: filters.ate,
        responsavel: filters.responsavel === null ? '' : String(filters.responsavel),
    });
    const fieldErrors = { ...errors, ...form.errors } as Record<string, string | undefined>;
    const usesResponsible = tab === 'kpis' || tab === 'tarefas' || tab === 'exito';
    const query = new URLSearchParams({ de: filters.de, ate: filters.ate });
    if (usesResponsible && filters.responsavel !== null) {
        query.set('responsavel', String(filters.responsavel));
    }
    const suffix = query.toString();

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        form.get(`${PATH}?aba=${encodeURIComponent(tab)}`, {
            preserveScroll: true,
            preserveState: true,
        });
    }

    return (
        <ErpLayout firmName={firm.name} title={reportsText.title}>
            <Head title={reportsText.title} />
            <div className="space-y-6">
                <header className="space-y-1">
                    <h1 className="text-2xl font-semibold">{reportsText.title}</h1>
                    <p className="text-sm text-slate-600">{reportsText.intro}</p>
                </header>

                <nav aria-label={reportsText.tabsLabel}>
                    <ul className="flex flex-wrap gap-2">
                        {tabs.map((key) => {
                            const active = key === tab;
                            const label = reportsText.tabs[key as keyof typeof reportsText.tabs] ?? key;
                            return (
                                <li key={key}>
                                    <a
                                        href={`${PATH}?aba=${key}&${suffix}`}
                                        aria-current={active ? 'page' : undefined}
                                        className={`inline-block rounded-md px-3 py-1.5 text-sm font-medium ${
                                            active
                                                ? 'bg-slate-900 text-white'
                                                : 'border border-slate-300 bg-white text-slate-700 hover:bg-slate-50'
                                        }`}
                                    >
                                        {label}
                                    </a>
                                </li>
                            );
                        })}
                    </ul>
                </nav>

                <form
                    onSubmit={submit}
                    noValidate
                    className="grid gap-4 rounded-lg border border-slate-200 bg-white p-4 sm:grid-cols-2 lg:grid-cols-4"
                >
                    <fieldset className="contents">
                        <legend className="sr-only">{reportsText.filters}</legend>
                        <div className="grid gap-1">
                            <label htmlFor="relatorio-de" className="text-sm font-medium">
                                {reportsText.from}
                            </label>
                            <input
                                id="relatorio-de"
                                name="de"
                                type="month"
                                value={form.data.de}
                                onChange={(e) => form.setData('de', e.target.value)}
                                aria-invalid={fieldErrors.de ? true : undefined}
                                className="rounded-md border border-slate-300 px-2 py-1.5 text-sm"
                            />
                            {fieldErrors.de && <p className="text-sm text-red-700">{fieldErrors.de}</p>}
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="relatorio-ate" className="text-sm font-medium">
                                {reportsText.to}
                            </label>
                            <input
                                id="relatorio-ate"
                                name="ate"
                                type="month"
                                value={form.data.ate}
                                onChange={(e) => form.setData('ate', e.target.value)}
                                aria-invalid={fieldErrors.ate ? true : undefined}
                                className="rounded-md border border-slate-300 px-2 py-1.5 text-sm"
                            />
                            {fieldErrors.ate && <p className="text-sm text-red-700">{fieldErrors.ate}</p>}
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="relatorio-responsavel" className="text-sm font-medium">
                                {reportsText.responsible}
                            </label>
                            <select
                                id="relatorio-responsavel"
                                name="responsavel"
                                value={form.data.responsavel}
                                onChange={(e) => form.setData('responsavel', e.target.value)}
                                disabled={!usesResponsible}
                                aria-describedby={usesResponsible ? undefined : 'relatorio-responsavel-hint'}
                                className="rounded-md border border-slate-300 px-2 py-1.5 text-sm disabled:bg-slate-100"
                            >
                                <option value="">{reportsText.allMembers}</option>
                                {members.map((member) => (
                                    <option key={member.id} value={member.id}>
                                        {member.name}
                                    </option>
                                ))}
                            </select>
                            {!usesResponsible && (
                                <p id="relatorio-responsavel-hint" className="text-xs text-slate-500">
                                    {reportsText.notAvailable}
                                </p>
                            )}
                        </div>
                        <div className="flex items-end">
                            <button
                                type="submit"
                                className="rounded-md bg-slate-900 px-3 py-1.5 text-sm font-medium text-white"
                            >
                                {reportsText.apply}
                            </button>
                        </div>
                    </fieldset>
                </form>

                <section aria-labelledby="relatorio-resumo" className="space-y-3">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <h2 id="relatorio-resumo" className="text-lg font-semibold">
                            {reportsText.tabs[tab as keyof typeof reportsText.tabs] ?? tab}
                        </h2>
                        <a
                            href={`${PATH}/${tab}/csv?${suffix}`}
                            className="rounded-md border border-slate-300 bg-white px-3 py-1.5 text-sm font-medium text-slate-700 hover:bg-slate-50"
                        >
                            {reportsText.exportCsv}
                        </a>
                    </div>

                    {tab === 'exito' && <p className="text-sm text-slate-600">{reportsText.successNote}</p>}

                    <dl className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                        {report.metrics.map((metric) => (
                            <div key={metric.label} className="rounded-lg border border-slate-200 bg-white p-4">
                                <dt className="text-sm text-slate-600">{metric.label}</dt>
                                <dd className="mt-1 text-xl font-semibold">
                                    {formatValue(metric.value, metric.format)}
                                </dd>
                            </div>
                        ))}
                    </dl>

                    <div className="overflow-x-auto rounded-lg border border-slate-200 bg-white" tabIndex={0}>
                        <table className="min-w-full text-sm">
                            <caption className="sr-only">
                                {reportsText.tabs[tab as keyof typeof reportsText.tabs] ?? tab}
                            </caption>
                            <thead className="bg-slate-50 text-left">
                                <tr>
                                    {report.columns.map((column) => (
                                        <th key={column.label} scope="col" className="px-3 py-2 font-medium">
                                            {column.label}
                                        </th>
                                    ))}
                                </tr>
                            </thead>
                            <tbody>
                                {report.rows.length === 0 && (
                                    <tr>
                                        <td colSpan={report.columns.length} className="px-3 py-4 text-slate-600">
                                            {reportsText.noData}
                                        </td>
                                    </tr>
                                )}
                                {report.rows.map((row, rowIndex) => (
                                    <tr key={rowIndex} className="border-t border-slate-100">
                                        {row.map((value, cellIndex) => {
                                            const column = report.columns[cellIndex];
                                            const isFirst = cellIndex === 0;
                                            return isFirst ? (
                                                <th
                                                    key={cellIndex}
                                                    scope="row"
                                                    className="px-3 py-2 text-left font-normal"
                                                >
                                                    {cellText(value, column, tab === 'perdas')}
                                                </th>
                                            ) : (
                                                <td key={cellIndex} className="px-3 py-2">
                                                    {formatValue(value, column.format)}
                                                </td>
                                            );
                                        })}
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </section>
            </div>
        </ErpLayout>
    );
}
