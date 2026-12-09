import { Head, useForm, usePage } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useState } from 'react';

import { buttonClass, controlClass } from '../../../../components/agenda/ui';
import { calculatorsPtBR as t } from '../../../../i18n/calculadoras';
import { formatCurrencyBRL, formatDateBR } from '../../../../i18n/pt-BR';
import ErpLayout from '../../../../layouts/ErpLayout';

interface CorrectionStep {
    year: number;
    month: number;
    rate_ppm: number;
    before: number;
    after: number;
}

interface CorrectionData {
    principal: number;
    start: string;
    end: string;
    steps: CorrectionStep[];
    corrected: number;
    correction: number;
    days: number;
    interest_mode: 'simple' | 'compound';
    interest_rate_ppm: number;
    interest: number;
    total: number;
}

interface SeveranceItem {
    key: string;
    quantity: number;
    unit: string;
    amount: number;
}

interface SeveranceData {
    salary: number;
    admission: string;
    dismissal: string;
    projected_end: string;
    full_years: number;
    notice_days: number;
    thirteenth_months: number;
    vacation_period_start: string;
    vacation_months: number;
    fgts_balance: number;
    items: SeveranceItem[];
    total: number;
}

interface FeeData {
    base: number;
    percent_ppm: number;
    fee: number;
}

interface InstallmentRow {
    number: number;
    instalment: number;
    interest: number;
    amortization: number;
    balance: number;
}

interface InstallmentData {
    principal: number;
    months: number;
    rate_ppm: number;
    system: 'price' | 'sac';
    rows: InstallmentRow[];
    total_paid: number;
    total_interest: number;
}

type CalcResult =
    | { kind: 'correction'; data: CorrectionData }
    | { kind: 'severance'; data: SeveranceData }
    | { kind: 'fee'; data: FeeData }
    | { kind: 'installments'; data: InstallmentData };

interface Props {
    firm: { id: number; name: string };
    tab: string;
    result: CalcResult | null;
}

const PAGE = '/erp/juridico/calculadoras';
const TABS = ['correcao', 'verbas', 'honorarios', 'parcelas'] as const;
type Tab = (typeof TABS)[number];

const TAB_BY_KIND: Record<CalcResult['kind'], Tab> = {
    correction: 'correcao',
    severance: 'verbas',
    fee: 'honorarios',
    installments: 'parcelas',
};

const percentLabel = (ppm: number) =>
    `${(ppm / 10_000)
        .toFixed(4)
        .replace(/\.?0+$/, '')
        .replace('.', ',')}%`;
const monthLabel = (year: number, month: number) => `${String(month).padStart(2, '0')}/${year}`;

export default function CalculadorasIndex({ firm, tab, result }: Props) {
    const { errors } = usePage<{ errors?: Record<string, string> }>().props;
    const initial: Tab = (TABS as readonly string[]).includes(tab) ? (tab as Tab) : 'correcao';
    const [active, setActive] = useState<Tab>(initial);
    const errorMessages = errors ? Object.values(errors) : [];
    const shown = result ? TAB_BY_KIND[result.kind] : null;

    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />

            <p className="mb-4 max-w-3xl text-sm text-slate-600">{t.intro}</p>
            <p className="mb-4 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-900">
                {t.legalPending}
            </p>

            {errorMessages.length > 0 && (
                <div
                    role="alert"
                    className="mb-4 rounded-lg border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-800"
                >
                    {errorMessages.join(' ')}
                </div>
            )}

            <div role="tablist" aria-label={t.pageTitle} className="mb-4 flex flex-wrap gap-2">
                {TABS.map((key) => (
                    <button
                        key={key}
                        type="button"
                        role="tab"
                        id={`calc-tab-${key}`}
                        aria-selected={active === key}
                        aria-controls={`calc-panel-${key}`}
                        onClick={() => setActive(key)}
                        className={active === key ? buttonClass.primary : buttonClass.secondary}
                    >
                        {t.tabs[key]}
                    </button>
                ))}
            </div>

            <div role="tabpanel" id={`calc-panel-${active}`} aria-labelledby={`calc-tab-${active}`}>
                {active === 'correcao' && <CorrectionPanel result={shown === 'correcao' ? result : null} />}
                {active === 'verbas' && <SeverancePanel result={shown === 'verbas' ? result : null} />}
                {active === 'honorarios' && <FeePanel result={shown === 'honorarios' ? result : null} />}
                {active === 'parcelas' && <InstallmentPanel result={shown === 'parcelas' ? result : null} />}
            </div>

            <p className="mt-6 text-xs text-slate-500">{t.disclaimer}</p>
        </ErpLayout>
    );
}

function Field({ id, label, children, hint }: { id: string; label: string; children: ReactNode; hint?: string }) {
    return (
        <div className="flex flex-col gap-1">
            <label htmlFor={id} className="text-sm font-medium text-slate-700">
                {label}
            </label>
            {children}
            {hint && <p className="text-xs text-slate-500">{hint}</p>}
        </div>
    );
}

function Section({ title, children, id }: { title: string; children: ReactNode; id: string }) {
    return (
        <section aria-labelledby={`${id}-title`} className="rounded-xl border border-slate-200 bg-white p-4">
            <h2 id={`${id}-title`} className="mb-3 text-base font-semibold">
                {title}
            </h2>
            {children}
        </section>
    );
}

function CorrectionPanel({ result }: { result: CalcResult | null }) {
    const form = useForm({
        principal: '',
        start: '',
        end: '',
        indices: '',
        interest_rate: '0',
        interest_mode: 'simple',
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${PAGE}/correcao`, { preserveScroll: true });
    };
    const data = result?.kind === 'correction' ? result.data : null;

    return (
        <div className="grid gap-6">
            <Section title={t.correction.title} id="calc-correction">
                <form onSubmit={submit} className="grid gap-3 md:grid-cols-2">
                    <Field id="calc-c-principal" label={t.correction.principal}>
                        <input
                            id="calc-c-principal"
                            className={controlClass}
                            inputMode="decimal"
                            value={form.data.principal}
                            onChange={(e) => form.setData('principal', e.target.value)}
                            required
                        />
                    </Field>
                    <div className="grid grid-cols-2 gap-3">
                        <Field id="calc-c-start" label={t.correction.start}>
                            <input
                                id="calc-c-start"
                                type="date"
                                className={controlClass}
                                value={form.data.start}
                                onChange={(e) => form.setData('start', e.target.value)}
                                required
                            />
                        </Field>
                        <Field id="calc-c-end" label={t.correction.end}>
                            <input
                                id="calc-c-end"
                                type="date"
                                className={controlClass}
                                value={form.data.end}
                                onChange={(e) => form.setData('end', e.target.value)}
                                required
                            />
                        </Field>
                    </div>
                    <Field id="calc-c-indices" label={t.correction.indices} hint={t.correction.indicesHint}>
                        <textarea
                            id="calc-c-indices"
                            rows={6}
                            className={controlClass}
                            value={form.data.indices}
                            onChange={(e) => form.setData('indices', e.target.value)}
                        />
                    </Field>
                    <div className="grid gap-3">
                        <Field id="calc-c-rate" label={t.correction.interestRate}>
                            <input
                                id="calc-c-rate"
                                inputMode="decimal"
                                className={controlClass}
                                value={form.data.interest_rate}
                                onChange={(e) => form.setData('interest_rate', e.target.value)}
                            />
                        </Field>
                        <Field id="calc-c-mode" label={t.correction.interestMode}>
                            <select
                                id="calc-c-mode"
                                className={controlClass}
                                value={form.data.interest_mode}
                                onChange={(e) => form.setData('interest_mode', e.target.value)}
                            >
                                <option value="simple">{t.correction.simple}</option>
                                <option value="compound">{t.correction.compound}</option>
                            </select>
                        </Field>
                    </div>
                    <div className="md:col-span-2">
                        <button type="submit" className={buttonClass.primary} disabled={form.processing}>
                            {t.correction.submit}
                        </button>
                    </div>
                </form>
            </Section>

            {data && (
                <Section title={t.correction.steps} id="calc-correction-result">
                    <table className="w-full text-sm">
                        <thead className="text-left text-slate-600">
                            <tr>
                                <th className="py-1">{t.correction.month}</th>
                                <th className="py-1">{t.correction.index}</th>
                                <th className="py-1 text-right">{t.correction.before}</th>
                                <th className="py-1 text-right">{t.correction.after}</th>
                            </tr>
                        </thead>
                        <tbody>
                            {data.steps.map((step) => (
                                <tr key={`${step.year}-${step.month}`} className="border-t border-slate-100">
                                    <td className="py-1">{monthLabel(step.year, step.month)}</td>
                                    <td className="py-1">{percentLabel(step.rate_ppm)}</td>
                                    <td className="py-1 text-right">{formatCurrencyBRL(step.before)}</td>
                                    <td className="py-1 text-right">{formatCurrencyBRL(step.after)}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                    <dl className="mt-4 grid gap-1 text-sm sm:grid-cols-2">
                        <dt className="text-slate-600">{t.correction.corrected}</dt>
                        <dd className="text-right">{formatCurrencyBRL(data.corrected)}</dd>
                        <dt className="text-slate-600">{t.correction.correction}</dt>
                        <dd className="text-right">{formatCurrencyBRL(data.correction)}</dd>
                        <dt className="text-slate-600">{t.correction.days}</dt>
                        <dd className="text-right">{data.days}</dd>
                        <dt className="text-slate-600">{t.correction.interest}</dt>
                        <dd className="text-right">{formatCurrencyBRL(data.interest)}</dd>
                        <dt className="font-semibold">{t.correction.total}</dt>
                        <dd className="text-right font-semibold">{formatCurrencyBRL(data.total)}</dd>
                    </dl>
                    <ul className="mt-4 list-disc pl-5 text-xs text-slate-500">
                        {t.correctionAssumptions.map((line) => (
                            <li key={line}>{line}</li>
                        ))}
                    </ul>
                </Section>
            )}
        </div>
    );
}

function SeverancePanel({ result }: { result: CalcResult | null }) {
    const form = useForm({ salary: '', admission: '', dismissal: '', fgts_balance: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${PAGE}/verbas-rescisorias`, { preserveScroll: true });
    };
    const data = result?.kind === 'severance' ? result.data : null;

    return (
        <div className="grid gap-6">
            <Section title={t.severance.title} id="calc-severance">
                <form onSubmit={submit} className="grid gap-3 md:grid-cols-2">
                    <Field id="calc-s-salary" label={t.severance.salary}>
                        <input
                            id="calc-s-salary"
                            inputMode="decimal"
                            className={controlClass}
                            value={form.data.salary}
                            onChange={(e) => form.setData('salary', e.target.value)}
                            required
                        />
                    </Field>
                    <Field id="calc-s-fgts" label={t.severance.fgts} hint={t.severance.fgtsHint}>
                        <input
                            id="calc-s-fgts"
                            inputMode="decimal"
                            className={controlClass}
                            value={form.data.fgts_balance}
                            onChange={(e) => form.setData('fgts_balance', e.target.value)}
                        />
                    </Field>
                    <Field id="calc-s-admission" label={t.severance.admission}>
                        <input
                            id="calc-s-admission"
                            type="date"
                            className={controlClass}
                            value={form.data.admission}
                            onChange={(e) => form.setData('admission', e.target.value)}
                            required
                        />
                    </Field>
                    <Field id="calc-s-dismissal" label={t.severance.dismissal}>
                        <input
                            id="calc-s-dismissal"
                            type="date"
                            className={controlClass}
                            value={form.data.dismissal}
                            onChange={(e) => form.setData('dismissal', e.target.value)}
                            required
                        />
                    </Field>
                    <div className="md:col-span-2">
                        <button type="submit" className={buttonClass.primary} disabled={form.processing}>
                            {t.severance.submit}
                        </button>
                    </div>
                </form>
            </Section>

            {data && (
                <Section title={t.severance.total} id="calc-severance-result">
                    <table className="w-full text-sm">
                        <tbody>
                            {data.items.map((item) => (
                                <tr key={item.key} className="border-t border-slate-100">
                                    <td className="py-1">{t.severance.items[item.key] ?? item.key}</td>
                                    <td className="py-1 text-right text-slate-500">
                                        {item.quantity} {t.severance.units[item.unit] ?? item.unit}
                                    </td>
                                    <td className="py-1 text-right">{formatCurrencyBRL(item.amount)}</td>
                                </tr>
                            ))}
                            <tr className="border-t border-slate-300 font-semibold">
                                <td className="py-2">{t.severance.total}</td>
                                <td />
                                <td className="py-2 text-right">{formatCurrencyBRL(data.total)}</td>
                            </tr>
                        </tbody>
                    </table>
                    <dl className="mt-4 grid gap-1 text-sm sm:grid-cols-2">
                        <dt className="text-slate-600">{t.severance.projectedEnd}</dt>
                        <dd className="text-right">{formatDateBR(data.projected_end)}</dd>
                        <dt className="text-slate-600">{t.severance.fullYears}</dt>
                        <dd className="text-right">{data.full_years}</dd>
                        <dt className="text-slate-600">{t.severance.notice}</dt>
                        <dd className="text-right">
                            {data.notice_days} {t.severance.units.days}
                        </dd>
                        <dt className="text-slate-600">{t.severance.thirteenthMonths}</dt>
                        <dd className="text-right">{data.thirteenth_months}</dd>
                        <dt className="text-slate-600">{t.severance.vacationPeriod}</dt>
                        <dd className="text-right">{formatDateBR(data.vacation_period_start)}</dd>
                        <dt className="text-slate-600">{t.severance.vacationMonths}</dt>
                        <dd className="text-right">{data.vacation_months}</dd>
                    </dl>
                    <p className="mt-4 mb-1 text-xs font-semibold text-slate-600">{t.severance.assumptionsTitle}</p>
                    <ul className="list-disc pl-5 text-xs text-slate-500">
                        {t.severance.assumptions.map((line) => (
                            <li key={line}>{line}</li>
                        ))}
                    </ul>
                </Section>
            )}
        </div>
    );
}

function FeePanel({ result }: { result: CalcResult | null }) {
    const form = useForm({ base: '', percent: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${PAGE}/honorarios`, { preserveScroll: true });
    };
    const data = result?.kind === 'fee' ? result.data : null;

    return (
        <div className="grid gap-6">
            <Section title={t.fee.title} id="calc-fee">
                <form onSubmit={submit} className="grid gap-3 md:grid-cols-2">
                    <Field id="calc-f-base" label={t.fee.base}>
                        <input
                            id="calc-f-base"
                            inputMode="decimal"
                            className={controlClass}
                            value={form.data.base}
                            onChange={(e) => form.setData('base', e.target.value)}
                            required
                        />
                    </Field>
                    <Field id="calc-f-percent" label={t.fee.percent}>
                        <input
                            id="calc-f-percent"
                            inputMode="decimal"
                            className={controlClass}
                            value={form.data.percent}
                            onChange={(e) => form.setData('percent', e.target.value)}
                            required
                        />
                    </Field>
                    <div className="md:col-span-2">
                        <button type="submit" className={buttonClass.primary} disabled={form.processing}>
                            {t.fee.submit}
                        </button>
                    </div>
                </form>
            </Section>
            {data && (
                <Section title={t.fee.result} id="calc-fee-result">
                    <p className="text-lg font-semibold">{formatCurrencyBRL(data.fee)}</p>
                    <p className="mt-1 text-sm text-slate-600">
                        {formatCurrencyBRL(data.base)} × {percentLabel(data.percent_ppm)}
                    </p>
                    <p className="mt-2 text-xs text-slate-500">{t.fee.formula}</p>
                </Section>
            )}
        </div>
    );
}

function InstallmentPanel({ result }: { result: CalcResult | null }) {
    const form = useForm({ principal: '', months: '', rate: '0', system: 'price' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${PAGE}/parcelas`, { preserveScroll: true });
    };
    const data = result?.kind === 'installments' ? result.data : null;

    return (
        <div className="grid gap-6">
            <Section title={t.installments.title} id="calc-installments">
                <form onSubmit={submit} className="grid gap-3 md:grid-cols-2">
                    <Field id="calc-i-principal" label={t.installments.principal}>
                        <input
                            id="calc-i-principal"
                            inputMode="decimal"
                            className={controlClass}
                            value={form.data.principal}
                            onChange={(e) => form.setData('principal', e.target.value)}
                            required
                        />
                    </Field>
                    <div className="grid grid-cols-2 gap-3">
                        <Field id="calc-i-months" label={t.installments.months}>
                            <input
                                id="calc-i-months"
                                inputMode="numeric"
                                className={controlClass}
                                value={form.data.months}
                                onChange={(e) => form.setData('months', e.target.value)}
                                required
                            />
                        </Field>
                        <Field id="calc-i-rate" label={t.installments.rate}>
                            <input
                                id="calc-i-rate"
                                inputMode="decimal"
                                className={controlClass}
                                value={form.data.rate}
                                onChange={(e) => form.setData('rate', e.target.value)}
                            />
                        </Field>
                    </div>
                    <Field id="calc-i-system" label={t.installments.system}>
                        <select
                            id="calc-i-system"
                            className={controlClass}
                            value={form.data.system}
                            onChange={(e) => form.setData('system', e.target.value)}
                        >
                            <option value="price">{t.installments.price}</option>
                            <option value="sac">{t.installments.sac}</option>
                        </select>
                    </Field>
                    <div className="md:col-span-2">
                        <button type="submit" className={buttonClass.primary} disabled={form.processing}>
                            {t.installments.submit}
                        </button>
                    </div>
                </form>
            </Section>
            {data && (
                <Section title={t.installments.title} id="calc-installments-result">
                    <div className="max-h-96 overflow-auto">
                        <table className="w-full text-sm">
                            <thead className="sticky top-0 bg-white text-left text-slate-600">
                                <tr>
                                    <th className="py-1">{t.installments.number}</th>
                                    <th className="py-1 text-right">{t.installments.instalment}</th>
                                    <th className="py-1 text-right">{t.installments.interest}</th>
                                    <th className="py-1 text-right">{t.installments.amortization}</th>
                                    <th className="py-1 text-right">{t.installments.balance}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {data.rows.map((row) => (
                                    <tr key={row.number} className="border-t border-slate-100">
                                        <td className="py-1">{row.number}</td>
                                        <td className="py-1 text-right">{formatCurrencyBRL(row.instalment)}</td>
                                        <td className="py-1 text-right">{formatCurrencyBRL(row.interest)}</td>
                                        <td className="py-1 text-right">{formatCurrencyBRL(row.amortization)}</td>
                                        <td className="py-1 text-right">{formatCurrencyBRL(row.balance)}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                    <dl className="mt-4 grid gap-1 text-sm sm:grid-cols-2">
                        <dt className="text-slate-600">{t.installments.totalPaid}</dt>
                        <dd className="text-right">{formatCurrencyBRL(data.total_paid)}</dd>
                        <dt className="text-slate-600">{t.installments.totalInterest}</dt>
                        <dd className="text-right">{formatCurrencyBRL(data.total_interest)}</dd>
                    </dl>
                    <p className="mt-2 text-xs text-slate-500">{t.installments.assumptions[data.system]}</p>
                </Section>
            )}
        </div>
    );
}
