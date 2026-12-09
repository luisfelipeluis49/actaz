import { Head, Link, useForm, usePage } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';

import { buttonClass, controlClass } from '../../../../components/agenda/ui';
import { bpsToPercentInput, centsToBrlInput, impostosPtBR as t } from '../../../../i18n/impostos';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Profile {
    revision: number;
    simples_annex: string;
    rbt12_override_cents: string | null;
    rbt12_override_month: string | null;
    iss_mode: string;
    iss_rate_bps: number;
    iss_fixed_per_professional_cents: string;
    iss_professionals_count: number;
    presumption_bps: number;
    irpj_bps: number;
    irpj_additional_bps: number;
    irpj_additional_threshold_cents: string;
    csll_bps: number;
    pis_bps: number;
    cofins_bps: number;
    das_due_day: number;
    darf_due_day: number;
    iss_due_day: number;
}

type Defaults = Record<string, { irrf_bps: number; csrf_bps: number; iss_retido: boolean }>;

interface Props {
    firm: { name: string };
    fiscal: { regime: string | null; tax_regime: string; revenue_recognition: string };
    profile: Profile;
    withholding_defaults: Defaults;
    client_types: string[];
    disclaimer: string;
}

const PAGE = '/erp/adm/impostos';

export default function ImpostosConfig({ firm, fiscal, profile, withholding_defaults, disclaimer }: Props) {
    const { status, errors } = usePage<{ status?: string; errors?: Record<string, string> }>().props;
    const toast = typeof status === 'string' ? status : null;
    const pj = withholding_defaults.pessoa_juridica;
    const pf = withholding_defaults.pessoa_fisica;
    const op = withholding_defaults.orgao_publico;
    const form = useForm({
        revision: String(profile.revision),
        simples_annex: profile.simples_annex,
        rbt12_override_brl: centsToBrlInput(profile.rbt12_override_cents),
        rbt12_override_month: profile.rbt12_override_month ? profile.rbt12_override_month.slice(0, 7) : '',
        iss_mode: profile.iss_mode,
        iss_rate_percent: bpsToPercentInput(profile.iss_rate_bps),
        iss_fixed_per_professional_brl: centsToBrlInput(profile.iss_fixed_per_professional_cents) || '0,00',
        iss_professionals_count: String(profile.iss_professionals_count),
        presumption_percent: bpsToPercentInput(profile.presumption_bps),
        irpj_percent: bpsToPercentInput(profile.irpj_bps),
        irpj_additional_percent: bpsToPercentInput(profile.irpj_additional_bps),
        irpj_additional_threshold_brl: centsToBrlInput(profile.irpj_additional_threshold_cents) || '0,00',
        csll_percent: bpsToPercentInput(profile.csll_bps),
        pis_percent: bpsToPercentInput(profile.pis_bps),
        cofins_percent: bpsToPercentInput(profile.cofins_bps),
        das_due_day: String(profile.das_due_day),
        darf_due_day: String(profile.darf_due_day),
        iss_due_day: String(profile.iss_due_day),
        pessoa_juridica_irrf_percent: bpsToPercentInput(pj.irrf_bps),
        pessoa_juridica_csrf_percent: bpsToPercentInput(pj.csrf_bps),
        pessoa_juridica_iss_retido: pj.iss_retido,
        pessoa_fisica_irrf_percent: bpsToPercentInput(pf.irrf_bps),
        pessoa_fisica_csrf_percent: bpsToPercentInput(pf.csrf_bps),
        pessoa_fisica_iss_retido: pf.iss_retido,
        orgao_publico_irrf_percent: bpsToPercentInput(op.irrf_bps),
        orgao_publico_csrf_percent: bpsToPercentInput(op.csrf_bps),
        orgao_publico_iss_retido: op.iss_retido,
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${PAGE}/config`, { preserveScroll: true });
    };
    const text = (id: keyof typeof form.data, label: string, hint?: string) => (
        <Row id={id} label={label} hint={hint} error={form.errors[id]}>
            <input
                id={id}
                className={controlClass}
                value={String(form.data[id])}
                onChange={(event) => form.setData(id, event.target.value as never)}
                aria-invalid={form.errors[id] ? true : undefined}
                aria-describedby={form.errors[id] ? `${id}-error` : hint ? `${id}-hint` : undefined}
                inputMode="decimal"
            />
        </Row>
    );

    return (
        <ErpLayout firmName={firm.name} title={t.configTitle}>
            <Head title={`${t.configTitle} — ActaZ`} />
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
                {disclaimer}
            </p>
            <p className="mb-4">
                <Link className="text-sm text-indigo-700 underline" href={PAGE}>
                    {t.back}
                </Link>
            </p>

            <section className="mb-6 rounded-xl border border-slate-200 bg-white p-4 text-sm">
                <h2 className="mb-1 text-base font-semibold">{t.profile.regimeTitle}</h2>
                <p>
                    {fiscal.regime ? t.regime[fiscal.regime] : '—'} ·{' '}
                    {t.basis[fiscal.revenue_recognition] ?? fiscal.revenue_recognition}
                </p>
                <p className="mt-1 text-slate-600">{t.profile.regimeNote}</p>
                <Link className="mt-1 inline-block text-indigo-700 underline" href="/erp/financeiro">
                    {t.profile.financeLink}
                </Link>
            </section>

            {fiscal.regime === null ? (
                <p className="rounded-lg border border-slate-200 bg-white px-4 py-6 text-sm text-slate-700">
                    {t.notApplicable}
                </p>
            ) : (
                <form onSubmit={submit} className="space-y-6">
                    <p className="text-xs text-slate-600">
                        {t.profile.revision}: {profile.revision}
                    </p>

                    <fieldset className="grid gap-3 rounded-xl border border-slate-200 bg-white p-4 sm:grid-cols-2">
                        <legend className="px-1 text-base font-semibold">{t.profile.simplesTitle}</legend>
                        <Row id="simples_annex" label={t.profile.annex} error={form.errors.simples_annex}>
                            <select
                                id="simples_annex"
                                className={controlClass}
                                value={form.data.simples_annex}
                                onChange={(event) => form.setData('simples_annex', event.target.value)}
                            >
                                {Object.entries(t.profile.annexOptions).map(([value, label]) => (
                                    <option key={value} value={value}>
                                        {label}
                                    </option>
                                ))}
                            </select>
                        </Row>
                        {text('rbt12_override_brl', t.profile.rbt12, t.profile.rbt12Hint)}
                        <Row
                            id="rbt12_override_month"
                            label={t.profile.rbt12Month}
                            error={form.errors.rbt12_override_month}
                        >
                            <input
                                id="rbt12_override_month"
                                type="month"
                                className={controlClass}
                                value={form.data.rbt12_override_month}
                                onChange={(event) => form.setData('rbt12_override_month', event.target.value)}
                            />
                        </Row>
                    </fieldset>

                    <fieldset className="grid gap-3 rounded-xl border border-slate-200 bg-white p-4 sm:grid-cols-2">
                        <legend className="px-1 text-base font-semibold">{t.profile.presumidoTitle}</legend>
                        {text('presumption_percent', t.profile.presumption)}
                        {text('irpj_percent', t.profile.irpj)}
                        {text('irpj_additional_percent', t.profile.irpjAdditional)}
                        {text('irpj_additional_threshold_brl', t.profile.irpjThreshold)}
                        {text('csll_percent', t.profile.csll)}
                        {text('pis_percent', t.profile.pis)}
                        {text('cofins_percent', t.profile.cofins)}
                    </fieldset>

                    <fieldset className="grid gap-3 rounded-xl border border-slate-200 bg-white p-4 sm:grid-cols-2">
                        <legend className="px-1 text-base font-semibold">{t.profile.issTitle}</legend>
                        <Row id="iss_mode" label={t.profile.issMode} error={form.errors.iss_mode}>
                            <select
                                id="iss_mode"
                                className={controlClass}
                                value={form.data.iss_mode}
                                onChange={(event) => form.setData('iss_mode', event.target.value)}
                            >
                                {Object.entries(t.profile.issModes).map(([value, label]) => (
                                    <option key={value} value={value}>
                                        {label}
                                    </option>
                                ))}
                            </select>
                        </Row>
                        {text('iss_rate_percent', t.profile.issRate)}
                        {text('iss_fixed_per_professional_brl', t.profile.issFixed)}
                        {text('iss_professionals_count', t.profile.issProfessionals)}
                    </fieldset>

                    <fieldset className="grid gap-3 rounded-xl border border-slate-200 bg-white p-4 sm:grid-cols-3">
                        <legend className="px-1 text-base font-semibold">{t.profile.dueTitle}</legend>
                        {text('das_due_day', t.profile.dasDay)}
                        {text('darf_due_day', t.profile.darfDay)}
                        {text('iss_due_day', t.profile.issDay)}
                        <p className="text-xs text-slate-600 sm:col-span-3">{t.profile.dueNote}</p>
                    </fieldset>

                    <fieldset className="rounded-xl border border-slate-200 bg-white p-4">
                        <legend className="px-1 text-base font-semibold">{t.profile.withholdingTitle}</legend>
                        <p className="mb-3 text-xs text-slate-600">{t.profile.withholdingNote}</p>
                        {(['pessoa_juridica', 'pessoa_fisica', 'orgao_publico'] as const).map((type) => (
                            <div key={type} className="mb-3 grid gap-3 sm:grid-cols-4">
                                <p className="self-end text-sm font-medium">{t.profile.clientTypes[type]}</p>
                                {text(`${type}_irrf_percent` as keyof typeof form.data, t.profile.irrf)}
                                {text(`${type}_csrf_percent` as keyof typeof form.data, t.profile.csrf)}
                                <label className="flex items-end gap-2 pb-2 text-sm">
                                    <input
                                        type="checkbox"
                                        checked={Boolean(form.data[`${type}_iss_retido` as keyof typeof form.data])}
                                        onChange={(event) =>
                                            form.setData(
                                                `${type}_iss_retido` as keyof typeof form.data,
                                                event.target.checked as never,
                                            )
                                        }
                                    />
                                    {t.profile.issRetido}
                                </label>
                            </div>
                        ))}
                    </fieldset>

                    <button type="submit" className={buttonClass.primary} disabled={form.processing}>
                        {t.profile.save}
                    </button>
                </form>
            )}
        </ErpLayout>
    );
}

function Row({
    id,
    label,
    hint,
    error,
    children,
}: {
    id: string;
    label: string;
    hint?: string;
    error?: string;
    children: ReactNode;
}) {
    return (
        <div className="flex flex-col gap-1">
            <label htmlFor={id} className="text-sm font-medium text-slate-700">
                {label}
            </label>
            {children}
            {hint && (
                <p id={`${id}-hint`} className="text-xs text-slate-600">
                    {hint}
                </p>
            )}
            {error && (
                <p id={`${id}-error`} className="text-xs text-red-700">
                    {error}
                </p>
            )}
        </div>
    );
}
