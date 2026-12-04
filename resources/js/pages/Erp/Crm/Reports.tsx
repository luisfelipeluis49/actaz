import { Head, useForm, usePage } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';
import { contactSources, lossReasons, practiceAreas, reportText } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

const PATH = '/erp/crm/relatorios';

interface Props {
    firm: { name: string };
    filters: { de: string; ate: string; area: string | null; canal: string | null };
    report: {
        totals: { created: number; won: number; lost: number; open: number; conversion_bp: number | null };
        by_month: { month: string; created: number; won: number; lost: number }[];
        by_area: { area: string; created: number; won: number; lost: number; conversion_bp: number | null }[];
        by_loss_reason: { loss_reason: string; count: number }[];
        by_lawyer: {
            kind: 'member' | 'unassigned' | 'removed';
            name: string | null;
            won: number;
            lost: number;
            conversion_bp: number | null;
        }[];
        by_channel: {
            channel: string | null;
            created: number;
            won: number;
            lost: number;
            conversion_bp: number | null;
        }[];
    };
}

/** Basis points to a pt-BR percentage with one decimal, computed from integers ("33,3%"). */
function formatConversion(bp: number | null): string {
    if (bp === null) {
        return reportText.noOutcome;
    }
    const tenths = Math.floor((bp + 5) / 10);
    return `${Math.floor(tenths / 10)},${tenths % 10}%`;
}

/** `2027-01` to `01/2027`, without going through Date (which can shift the month by time zone). */
function formatMonth(month: string): string {
    const [year, number] = month.split('-');
    return `${number}/${year}`;
}

function lawyerLabel(row: Props['report']['by_lawyer'][number]): string {
    if (row.kind === 'unassigned') {
        return reportText.unassigned;
    }
    if (row.kind === 'removed') {
        return reportText.removedMember;
    }
    return row.name ?? reportText.removedMember;
}

function channelLabel(channel: string | null): string {
    if (channel === null) {
        return reportText.noSource;
    }
    return contactSources[channel] ?? channel;
}

function ReportTable({ title, children }: { title: string; children: ReactNode }) {
    return (
        <section className="space-y-2">
            <div
                className="overflow-x-auto rounded-lg border border-slate-200 bg-white"
                role="region"
                aria-label={title}
                tabIndex={0}
            >
                {children}
            </div>
        </section>
    );
}

export default function Reports({ firm, filters, report }: Props) {
    const errors = usePage().props.errors as Record<string, string> | undefined;
    const form = useForm({
        de: filters.de,
        ate: filters.ate,
        area: filters.area ?? '',
        canal: filters.canal ?? '',
    });
    const fieldErrors = { ...errors, ...form.errors } as Record<string, string | undefined>;

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        form.get(PATH, { preserveScroll: true, preserveState: true });
    }

    const { totals } = report;

    return (
        <ErpLayout firmName={firm.name} title={reportText.title}>
            <Head title={reportText.title} />
            <div className="space-y-6">
                <header className="space-y-1">
                    <h1 className="text-2xl font-semibold">{reportText.title}</h1>
                    <p className="text-sm text-slate-600">{reportText.intro}</p>
                    <p className="text-sm text-slate-600">{reportText.adminOnly}</p>
                </header>

                <form
                    onSubmit={submit}
                    noValidate
                    className="grid gap-4 rounded-lg border border-slate-200 bg-white p-4 sm:grid-cols-2 lg:grid-cols-4"
                >
                    <fieldset className="contents">
                        <legend className="sr-only">{reportText.filters}</legend>
                        <div className="grid gap-1">
                            <label htmlFor="report-de" className="text-sm font-medium">
                                {reportText.from}
                            </label>
                            <input
                                id="report-de"
                                name="de"
                                type="month"
                                value={form.data.de}
                                onChange={(e) => form.setData('de', e.target.value)}
                                aria-invalid={fieldErrors.de ? true : undefined}
                                aria-describedby={fieldErrors.de ? 'report-de-error' : undefined}
                                className="rounded-md border border-slate-300 px-2 py-1.5 text-sm"
                            />
                            {fieldErrors.de && (
                                <p id="report-de-error" className="text-sm text-red-700">
                                    {fieldErrors.de}
                                </p>
                            )}
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="report-ate" className="text-sm font-medium">
                                {reportText.to}
                            </label>
                            <input
                                id="report-ate"
                                name="ate"
                                type="month"
                                value={form.data.ate}
                                onChange={(e) => form.setData('ate', e.target.value)}
                                aria-invalid={fieldErrors.ate ? true : undefined}
                                aria-describedby={fieldErrors.ate ? 'report-ate-error' : undefined}
                                className="rounded-md border border-slate-300 px-2 py-1.5 text-sm"
                            />
                            {fieldErrors.ate && (
                                <p id="report-ate-error" className="text-sm text-red-700">
                                    {fieldErrors.ate}
                                </p>
                            )}
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="report-area" className="text-sm font-medium">
                                {reportText.area}
                            </label>
                            <select
                                id="report-area"
                                name="area"
                                value={form.data.area}
                                onChange={(e) => form.setData('area', e.target.value)}
                                aria-invalid={fieldErrors.area ? true : undefined}
                                aria-describedby={fieldErrors.area ? 'report-area-error' : undefined}
                                className="rounded-md border border-slate-300 px-2 py-1.5 text-sm"
                            >
                                <option value="">{reportText.all}</option>
                                {Object.entries(practiceAreas).map(([value, label]) => (
                                    <option key={value} value={value}>
                                        {label}
                                    </option>
                                ))}
                            </select>
                            {fieldErrors.area && (
                                <p id="report-area-error" className="text-sm text-red-700">
                                    {fieldErrors.area}
                                </p>
                            )}
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="report-canal" className="text-sm font-medium">
                                {reportText.channel}
                            </label>
                            <select
                                id="report-canal"
                                name="canal"
                                value={form.data.canal}
                                onChange={(e) => form.setData('canal', e.target.value)}
                                aria-invalid={fieldErrors.canal ? true : undefined}
                                aria-describedby={fieldErrors.canal ? 'report-canal-error' : undefined}
                                className="rounded-md border border-slate-300 px-2 py-1.5 text-sm"
                            >
                                <option value="">{reportText.all}</option>
                                {Object.entries(contactSources).map(([value, label]) => (
                                    <option key={value} value={value}>
                                        {label}
                                    </option>
                                ))}
                            </select>
                            {fieldErrors.canal && (
                                <p id="report-canal-error" className="text-sm text-red-700">
                                    {fieldErrors.canal}
                                </p>
                            )}
                        </div>
                    </fieldset>
                    <div className="flex items-end gap-3 sm:col-span-2 lg:col-span-4">
                        <button
                            type="submit"
                            disabled={form.processing}
                            className="rounded-md bg-slate-900 px-4 py-2 text-sm font-medium text-white disabled:opacity-60"
                        >
                            {reportText.apply}
                        </button>
                        <p className="text-sm text-slate-600">{reportText.defaults}</p>
                    </div>
                </form>

                <section aria-labelledby="report-totals-heading" className="space-y-2">
                    <h2 id="report-totals-heading" className="text-lg font-semibold">
                        {reportText.totals}
                    </h2>
                    <dl className="grid grid-cols-2 gap-3 md:grid-cols-5">
                        {[
                            [reportText.created, totals.created],
                            [reportText.won, totals.won],
                            [reportText.lost, totals.lost],
                            [reportText.open, totals.open],
                        ].map(([label, value]) => (
                            <div key={label as string} className="rounded-lg border border-slate-200 bg-white p-3">
                                <dt className="text-sm text-slate-600">{label}</dt>
                                <dd className="text-2xl font-semibold tabular-nums">{value}</dd>
                            </div>
                        ))}
                        <div className="rounded-lg border border-slate-200 bg-white p-3">
                            <dt className="text-sm text-slate-600">{reportText.conversion}</dt>
                            <dd className="text-2xl font-semibold tabular-nums">
                                {formatConversion(totals.conversion_bp)}
                            </dd>
                        </div>
                    </dl>
                </section>

                {totals.created === 0 ? (
                    <p className="rounded-lg border border-dashed border-slate-300 bg-white p-6 text-sm text-slate-600">
                        {reportText.empty}
                    </p>
                ) : (
                    <>
                        <ReportTable title={reportText.byMonth}>
                            <table className="min-w-full text-sm">
                                <caption className="px-3 py-2 text-left font-semibold">{reportText.byMonth}</caption>
                                <thead className="bg-slate-50 text-left">
                                    <tr>
                                        <th scope="col" className="px-3 py-2">
                                            {reportText.month}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.created}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.won}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.lost}
                                        </th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {report.by_month.map((row) => (
                                        <tr key={row.month} className="border-t border-slate-100">
                                            <th scope="row" className="px-3 py-2 text-left font-normal">
                                                {formatMonth(row.month)}
                                            </th>
                                            <td className="px-3 py-2 text-right tabular-nums">{row.created}</td>
                                            <td className="px-3 py-2 text-right tabular-nums">{row.won}</td>
                                            <td className="px-3 py-2 text-right tabular-nums">{row.lost}</td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </ReportTable>

                        <ReportTable title={reportText.byArea}>
                            <table className="min-w-full text-sm">
                                <caption className="px-3 py-2 text-left font-semibold">{reportText.byArea}</caption>
                                <thead className="bg-slate-50 text-left">
                                    <tr>
                                        <th scope="col" className="px-3 py-2">
                                            {reportText.areaColumn}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.created}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.won}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.lost}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.conversion}
                                        </th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {report.by_area.map((row) => (
                                        <tr key={row.area} className="border-t border-slate-100">
                                            <th scope="row" className="px-3 py-2 text-left font-normal">
                                                {practiceAreas[row.area as keyof typeof practiceAreas] ?? row.area}
                                            </th>
                                            <td className="px-3 py-2 text-right tabular-nums">{row.created}</td>
                                            <td className="px-3 py-2 text-right tabular-nums">{row.won}</td>
                                            <td className="px-3 py-2 text-right tabular-nums">{row.lost}</td>
                                            <td className="px-3 py-2 text-right tabular-nums">
                                                {formatConversion(row.conversion_bp)}
                                            </td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </ReportTable>

                        <ReportTable title={reportText.byLossReason}>
                            <table className="min-w-full text-sm">
                                <caption className="px-3 py-2 text-left font-semibold">
                                    {reportText.byLossReason}
                                </caption>
                                <thead className="bg-slate-50 text-left">
                                    <tr>
                                        <th scope="col" className="px-3 py-2">
                                            {reportText.reason}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.count}
                                        </th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {report.by_loss_reason.length === 0 ? (
                                        <tr>
                                            <td colSpan={2} className="px-3 py-2 text-slate-600">
                                                {reportText.empty}
                                            </td>
                                        </tr>
                                    ) : (
                                        report.by_loss_reason.map((row) => (
                                            <tr key={row.loss_reason} className="border-t border-slate-100">
                                                <th scope="row" className="px-3 py-2 text-left font-normal">
                                                    {lossReasons[row.loss_reason as keyof typeof lossReasons] ??
                                                        row.loss_reason}
                                                </th>
                                                <td className="px-3 py-2 text-right tabular-nums">{row.count}</td>
                                            </tr>
                                        ))
                                    )}
                                </tbody>
                            </table>
                        </ReportTable>

                        <ReportTable title={reportText.byLawyer}>
                            <table className="min-w-full text-sm">
                                <caption className="px-3 py-2 text-left font-semibold">{reportText.byLawyer}</caption>
                                <thead className="bg-slate-50 text-left">
                                    <tr>
                                        <th scope="col" className="px-3 py-2">
                                            {reportText.lawyer}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.won}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.lost}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.conversion}
                                        </th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {report.by_lawyer.map((row, index) => (
                                        <tr key={`${row.kind}-${index}`} className="border-t border-slate-100">
                                            <th scope="row" className="px-3 py-2 text-left font-normal">
                                                {lawyerLabel(row)}
                                            </th>
                                            <td className="px-3 py-2 text-right tabular-nums">{row.won}</td>
                                            <td className="px-3 py-2 text-right tabular-nums">{row.lost}</td>
                                            <td className="px-3 py-2 text-right tabular-nums">
                                                {formatConversion(row.conversion_bp)}
                                            </td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </ReportTable>

                        <ReportTable title={reportText.byChannel}>
                            <table className="min-w-full text-sm">
                                <caption className="px-3 py-2 text-left font-semibold">{reportText.byChannel}</caption>
                                <thead className="bg-slate-50 text-left">
                                    <tr>
                                        <th scope="col" className="px-3 py-2">
                                            {reportText.channel}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.created}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.won}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.lost}
                                        </th>
                                        <th scope="col" className="px-3 py-2 text-right">
                                            {reportText.conversion}
                                        </th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {report.by_channel.map((row, index) => (
                                        <tr
                                            key={`${row.channel ?? 'none'}-${index}`}
                                            className="border-t border-slate-100"
                                        >
                                            <th scope="row" className="px-3 py-2 text-left font-normal">
                                                {channelLabel(row.channel)}
                                            </th>
                                            <td className="px-3 py-2 text-right tabular-nums">{row.created}</td>
                                            <td className="px-3 py-2 text-right tabular-nums">{row.won}</td>
                                            <td className="px-3 py-2 text-right tabular-nums">{row.lost}</td>
                                            <td className="px-3 py-2 text-right tabular-nums">
                                                {formatConversion(row.conversion_bp)}
                                            </td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </ReportTable>
                    </>
                )}
            </div>
        </ErpLayout>
    );
}
