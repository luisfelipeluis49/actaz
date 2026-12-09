import { Head, Link, router, usePage } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { buttonClass, controlClass } from '../../../../components/agenda/ui';
import { formatFinanceCents } from '../../../../i18n/finance-money';
import { formatPpm, impostosPtBR as t, periodLabel, shortDate } from '../../../../i18n/impostos';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Line {
    tribute: string;
    base_cents: string;
    rate_ppm: number;
    estimated_cents: string;
    credit_cents: string;
    net_due_cents: string;
    excess_credit_cents: string;
    due_on: string | null;
}

interface Computation {
    period: string;
    regime: string;
    basis: string;
    profile_revision: number;
    gross_revenue_cents: string;
    rbt12: { cents: string; source: string } | null;
    simples: { annex: string; bracket: number; nominal_ppm: number; effective_ppm: number } | null;
    lines: Line[];
    credits: { irrf_cents: string; csrf_cents: string; iss_cents: string };
    estimated_cents: string;
    credits_applied_cents: string;
    net_due_cents: string;
    excess_credit_cents: string;
    warnings: string[];
}

interface Confirmation {
    id: number;
    sequence: number;
    period: string;
    computed_sha256: string;
    net_due_cents: string;
    confirmed_by: string | null;
    confirmed_at: string;
}

interface Props {
    firm: { name: string };
    month: string;
    current_month: string;
    fiscal: { regime: string | null };
    computation: Computation | null;
    computed_sha256: string | null;
    profile_revision: number | null;
    confirmations: Confirmation[];
    selected: { row: Confirmation; computed: Computation } | null;
    can_manage: boolean;
    can_export: boolean;
    can_confirm: boolean;
    disclaimer: string;
}

const PAGE = '/erp/adm/impostos';
const money = (cents: string) => formatFinanceCents(cents);

export default function ImpostosIndex(props: Props) {
    const { status, errors } = usePage<{ status?: string; errors?: Record<string, string> }>().props;
    const toast = typeof status === 'string' ? status : null;
    const shown = props.selected?.computed ?? props.computation;
    const latest = props.confirmations[0] ?? null;

    return (
        <ErpLayout firmName={props.firm.name} title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />
            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}
            {errors && Object.keys(errors).length > 0 && (
                <div
                    role="alert"
                    className="mb-4 rounded-lg border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-800"
                >
                    {Object.values(errors).join(' ')}
                </div>
            )}

            <p
                role="note"
                className="mb-3 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm font-semibold text-amber-900"
            >
                {props.disclaimer}
            </p>
            <p className="mb-4 max-w-3xl text-sm text-slate-600">{t.intro}</p>

            {props.fiscal.regime === null || shown === null ? (
                <p className="rounded-lg border border-slate-200 bg-white px-4 py-6 text-sm text-slate-700">
                    {t.notApplicable}
                </p>
            ) : (
                <>
                    <div className="mb-4 flex flex-wrap items-end gap-3">
                        <MonthPicker month={props.month} />
                        {props.can_export && (
                            <a className={buttonClass.secondary} href={`${PAGE}/exportacao?month=${props.month}`}>
                                {t.exportCsv}
                            </a>
                        )}
                        {props.can_manage && (
                            <Link className={buttonClass.secondary} href={`${PAGE}/config`}>
                                {t.configLink}
                            </Link>
                        )}
                    </div>

                    {props.selected && (
                        <p
                            role="status"
                            className="mb-4 rounded-lg border border-indigo-200 bg-indigo-50 px-4 py-3 text-sm text-indigo-900"
                        >
                            {t.confirm.viewing.replace('{n}', String(props.selected.row.sequence))}{' '}
                            <Link className="underline" href={`${PAGE}?month=${props.month}`}>
                                {t.confirm.backToLive}
                            </Link>
                        </p>
                    )}

                    <p className="mb-3 text-sm text-slate-700">
                        {t.regime[shown.regime] ?? shown.regime} · {t.basis[shown.basis] ?? shown.basis} ·{' '}
                        {periodLabel(shown.period)}
                    </p>

                    {shown.warnings.map((warning) => (
                        <p
                            key={warning}
                            className="mb-2 rounded-lg border border-amber-200 bg-amber-50 px-4 py-2 text-sm text-amber-900"
                        >
                            {t.warnings[warning] ?? warning}
                        </p>
                    ))}

                    <section
                        aria-labelledby="tax-summary"
                        className="mb-6 rounded-xl border border-slate-200 bg-white p-4"
                    >
                        <h2 id="tax-summary" className="sr-only">
                            {t.pageTitle}
                        </h2>
                        <dl className="grid gap-3 text-sm sm:grid-cols-2 lg:grid-cols-4">
                            <Summary label={t.summary.revenue} value={money(shown.gross_revenue_cents)} />
                            <Summary label={t.summary.estimated} value={money(shown.estimated_cents)} />
                            <Summary label={t.summary.credits} value={money(shown.credits_applied_cents)} />
                            <Summary label={t.summary.net} value={money(shown.net_due_cents)} strong />
                        </dl>
                        {shown.rbt12 && (
                            <p className="mt-3 text-sm text-slate-700">
                                {t.summary.rbt12}: {money(shown.rbt12.cents)} (
                                {t.summary.rbt12Source[shown.rbt12.source]})
                            </p>
                        )}
                        {shown.simples && (
                            <p className="mt-1 text-sm text-slate-700">
                                {t.summary.simples
                                    .replace('{bracket}', String(shown.simples.bracket))
                                    .replace('{annex}', shown.simples.annex)
                                    .replace('{nominal}', formatPpm(shown.simples.nominal_ppm))
                                    .replace('{effective}', formatPpm(shown.simples.effective_ppm))}
                            </p>
                        )}
                        {shown.excess_credit_cents !== '0' && (
                            <p className="mt-1 text-sm text-slate-700">
                                {t.summary.excess}: {money(shown.excess_credit_cents)}
                            </p>
                        )}
                    </section>

                    <section
                        aria-labelledby="tax-lines"
                        className="mb-6 overflow-x-auto rounded-xl border border-slate-200 bg-white"
                    >
                        <h2 id="tax-lines" className="sr-only">
                            {t.table.tribute}
                        </h2>
                        {shown.lines.length === 0 ? (
                            <p className="px-4 py-6 text-sm text-slate-600">{t.emptyLines}</p>
                        ) : (
                            <table className="w-full text-left text-sm">
                                <thead className="bg-slate-50 text-slate-600">
                                    <tr>
                                        <th scope="col" className="p-3">
                                            {t.table.tribute}
                                        </th>
                                        <th scope="col" className="p-3 text-right">
                                            {t.table.base}
                                        </th>
                                        <th scope="col" className="p-3 text-right">
                                            {t.table.rate}
                                        </th>
                                        <th scope="col" className="p-3 text-right">
                                            {t.table.estimated}
                                        </th>
                                        <th scope="col" className="p-3 text-right">
                                            {t.table.credit}
                                        </th>
                                        <th scope="col" className="p-3 text-right">
                                            {t.table.net}
                                        </th>
                                        <th scope="col" className="p-3">
                                            {t.table.due}
                                        </th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {shown.lines.map((line) => (
                                        <tr key={line.tribute} className="border-t border-slate-200">
                                            <th scope="row" className="p-3 font-medium">
                                                {t.tributes[line.tribute] ?? line.tribute}
                                            </th>
                                            <td className="whitespace-nowrap p-3 text-right">
                                                {money(line.base_cents)}
                                            </td>
                                            <td className="whitespace-nowrap p-3 text-right">
                                                {line.rate_ppm ? formatPpm(line.rate_ppm) : '—'}
                                            </td>
                                            <td className="whitespace-nowrap p-3 text-right">
                                                {money(line.estimated_cents)}
                                            </td>
                                            <td className="whitespace-nowrap p-3 text-right">
                                                {money(line.credit_cents)}
                                            </td>
                                            <td className="whitespace-nowrap p-3 text-right font-semibold">
                                                {money(line.net_due_cents)}
                                            </td>
                                            <td className="whitespace-nowrap p-3">{shortDate(line.due_on)}</td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        )}
                    </section>

                    <section aria-labelledby="tax-confirm" className="rounded-xl border border-slate-200 bg-white p-4">
                        <h2 id="tax-confirm" className="mb-2 text-base font-semibold">
                            {t.confirm.title}
                        </h2>
                        {latest ? (
                            <p className="mb-2 text-sm text-slate-700">
                                {latest.computed_sha256 === props.computed_sha256
                                    ? t.confirm.matches
                                    : t.confirm.differs}
                            </p>
                        ) : (
                            <p className="mb-2 text-sm text-slate-700">{t.confirm.none}</p>
                        )}
                        {props.can_manage &&
                            !props.selected &&
                            (props.can_confirm && props.computed_sha256 && props.profile_revision !== null ? (
                                <ConfirmForm
                                    month={props.month}
                                    profileRevision={props.profile_revision}
                                    sha256={props.computed_sha256}
                                />
                            ) : (
                                <p className="text-sm text-slate-600">{t.confirm.notEnded}</p>
                            ))}
                        {props.confirmations.length > 0 && (
                            <div className="mt-4">
                                <h3 className="mb-1 text-sm font-semibold">{t.confirm.history}</h3>
                                <ul className="divide-y divide-slate-100 text-sm">
                                    {props.confirmations.map((row) => (
                                        <li
                                            key={row.id}
                                            className="flex flex-wrap items-center justify-between gap-2 py-2"
                                        >
                                            <span>
                                                {t.confirm.entry
                                                    .replace('{n}', String(row.sequence))
                                                    .replace('{by}', row.confirmed_by ?? '—')
                                                    .replace('{at}', row.confirmed_at)}{' '}
                                                · {money(row.net_due_cents)}
                                            </span>
                                            <Link className={buttonClass.small} href={`${PAGE}?conferencia=${row.id}`}>
                                                {t.confirm.open}
                                            </Link>
                                        </li>
                                    ))}
                                </ul>
                            </div>
                        )}
                    </section>
                </>
            )}
        </ErpLayout>
    );
}

function Summary({ label, value, strong = false }: { label: string; value: string; strong?: boolean }) {
    return (
        <div>
            <dt className="text-slate-600">{label}</dt>
            <dd className={strong ? 'text-lg font-semibold' : 'text-base font-medium'}>{value}</dd>
        </div>
    );
}

function MonthPicker({ month }: { month: string }) {
    const [value, setValue] = useState(month);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        router.get(PAGE, { month: value });
    };
    return (
        <form onSubmit={submit} className="flex items-end gap-2">
            <div className="flex flex-col gap-1">
                <label htmlFor="tax-month" className="text-sm font-medium text-slate-700">
                    {t.month}
                </label>
                <input
                    id="tax-month"
                    type="month"
                    className={controlClass}
                    value={value}
                    onChange={(event) => setValue(event.target.value)}
                    required
                />
            </div>
            <button type="submit" className={buttonClass.secondary}>
                {t.show}
            </button>
        </form>
    );
}

function ConfirmForm({ month, profileRevision, sha256 }: { month: string; profileRevision: number; sha256: string }) {
    const submit = (event: FormEvent) => {
        event.preventDefault();
        router.post(
            `${PAGE}/conferencias`,
            { month, profile_revision: String(profileRevision), computed_sha256: sha256 },
            { preserveScroll: true },
        );
    };
    return (
        <form onSubmit={submit} className="space-y-2">
            <p className="text-sm text-slate-600">{t.confirm.explain}</p>
            <button type="submit" className={buttonClass.primary}>
                {t.confirm.submit}
            </button>
        </form>
    );
}
