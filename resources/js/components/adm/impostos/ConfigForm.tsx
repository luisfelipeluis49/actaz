import { Link, useForm } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';

import { bpsToPercentInput, centsToBrlInput, impostosPtBR as t } from '../../../i18n/impostos';
import { Button, cn, FormField, Input, Select } from '../../ui';
import { textLink } from '../AdmUi';

/** Tax profile form for /erp/adm/impostos/config (Simples, Presumido, fixed ISS, due days). */

export interface TaxProfile {
    revision: number;
    simples_annex: string;
    rbt12_override_cents: string | null;
    rbt12_override_month: string | null;
    iss_fixed_per_professional_cents: string;
    iss_professionals_count: number;
    presumption_bps: number;
    irpj_bps: number;
    irpj_additional_bps: number;
    irpj_additional_threshold_cents: string;
    csll_bps: number;
    das_due_day: number;
    darf_due_day: number;
    iss_due_day: number;
}

/** What the firm answered on the invoicing page, which is the only place to change it. */
export type IssAnswers = {
    iss_fixo: boolean;
    iss_rate_bps: number | null;
    reg_ap_ibscbs_sn?: string | null;
    ibscbs_reduction?: string | null;
};

function profileData(profile: TaxProfile) {
    return {
        revision: String(profile.revision),
        simples_annex: profile.simples_annex,
        rbt12_override_brl: centsToBrlInput(profile.rbt12_override_cents),
        rbt12_override_month: profile.rbt12_override_month ? profile.rbt12_override_month.slice(0, 7) : '',
        iss_fixed_per_professional_brl: centsToBrlInput(profile.iss_fixed_per_professional_cents) || '0,00',
        iss_professionals_count: String(profile.iss_professionals_count),
        presumption_percent: bpsToPercentInput(profile.presumption_bps),
        irpj_percent: bpsToPercentInput(profile.irpj_bps),
        irpj_additional_percent: bpsToPercentInput(profile.irpj_additional_bps),
        irpj_additional_threshold_brl: centsToBrlInput(profile.irpj_additional_threshold_cents) || '0,00',
        csll_percent: bpsToPercentInput(profile.csll_bps),
        das_due_day: String(profile.das_due_day),
        darf_due_day: String(profile.darf_due_day),
        iss_due_day: String(profile.iss_due_day),
    };
}

function useConfigForm(profile: TaxProfile) {
    return useForm(profileData(profile));
}

type ConfigForm = ReturnType<typeof useConfigForm>;
type Key = keyof ConfigForm['data'];

function TextField({ form, id, label, hint }: { form: ConfigForm; id: Key; label: string; hint?: string }) {
    return (
        <FormField id={id} label={label} hint={hint} error={form.errors[id]}>
            <Input
                value={form.data[id]}
                onChange={(event) => form.setData(id, event.target.value)}
                inputMode="decimal"
            />
        </FormField>
    );
}

function Group({ legend, className, children }: { legend: string; className?: string; children: ReactNode }) {
    return (
        <fieldset
            className={cn('grid gap-3 rounded-card border border-border bg-surface p-4 sm:grid-cols-2', className)}
        >
            <legend className="px-1 font-serif text-lg text-foreground">{legend}</legend>
            {children}
        </fieldset>
    );
}

function SimplesGroup({ form, regApIbsCbsSn }: { form: ConfigForm; regApIbsCbsSn: string | null }) {
    return (
        <Group legend={t.profile.simplesTitle}>
            <div className="text-sm sm:col-span-2">
                <p className="text-foreground">{t.profile.simplesIbsCbs(regApIbsCbsSn)}</p>
                <Link className={`${textLink} mt-1 inline-block`} href="/erp/financeiro/faturamento">
                    {t.profile.invoicingLink}
                </Link>
            </div>
            <FormField id="simples_annex" label={t.profile.annex} error={form.errors.simples_annex}>
                <Select
                    value={form.data.simples_annex}
                    onChange={(event) => form.setData('simples_annex', event.target.value)}
                    options={Object.entries(t.profile.annexOptions).map(([value, label]) => ({ value, label }))}
                />
            </FormField>
            <TextField form={form} id="rbt12_override_brl" label={t.profile.rbt12} hint={t.profile.rbt12Hint} />
            <FormField id="rbt12_override_month" label={t.profile.rbt12Month} error={form.errors.rbt12_override_month}>
                <Input
                    type="month"
                    value={form.data.rbt12_override_month}
                    onChange={(event) => form.setData('rbt12_override_month', event.target.value)}
                />
            </FormField>
        </Group>
    );
}

function PresumidoGroup({ form, ibscbsReduction }: { form: ConfigForm; ibscbsReduction: string | null }) {
    return (
        <Group legend={t.profile.presumidoTitle}>
            <div className="text-sm sm:col-span-2">
                <p className="text-foreground">{t.profile.ibscbsReduction(ibscbsReduction)}</p>
                <Link className={`${textLink} mt-1 inline-block`} href="/erp/financeiro/faturamento">
                    {t.profile.invoicingLink}
                </Link>
            </div>
            <TextField form={form} id="presumption_percent" label={t.profile.presumption} />
            <TextField form={form} id="irpj_percent" label={t.profile.irpj} />
            <TextField form={form} id="irpj_additional_percent" label={t.profile.irpjAdditional} />
            <TextField form={form} id="irpj_additional_threshold_brl" label={t.profile.irpjThreshold} />
            <TextField form={form} id="csll_percent" label={t.profile.csll} />
        </Group>
    );
}

function IssGroup({ form, iss }: { form: ConfigForm; iss: IssAnswers }) {
    const rate = iss.iss_rate_bps === null ? null : bpsToPercentInput(iss.iss_rate_bps);
    return (
        <Group legend={t.profile.issTitle}>
            <div className="text-sm sm:col-span-2">
                <p className="text-foreground">{iss.iss_fixo ? t.profile.issIsFixed : t.profile.issRate(rate)}</p>
                <Link className={`${textLink} mt-1 inline-block`} href="/erp/financeiro/faturamento">
                    {t.profile.invoicingLink}
                </Link>
            </div>
            {iss.iss_fixo && (
                <>
                    <TextField form={form} id="iss_fixed_per_professional_brl" label={t.profile.issFixed} />
                    <TextField form={form} id="iss_professionals_count" label={t.profile.issProfessionals} />
                </>
            )}
        </Group>
    );
}

function DueGroup({ form }: { form: ConfigForm }) {
    return (
        <Group legend={t.profile.dueTitle} className="sm:grid-cols-3">
            <TextField form={form} id="das_due_day" label={t.profile.dasDay} />
            <TextField form={form} id="darf_due_day" label={t.profile.darfDay} />
            <TextField form={form} id="iss_due_day" label={t.profile.issDay} />
            <p className="text-xs text-foreground-muted sm:col-span-3">{t.profile.dueNote}</p>
        </Group>
    );
}

export function TaxConfigForm({ profile, iss, action }: { profile: TaxProfile; iss: IssAnswers; action: string }) {
    const form = useConfigForm(profile);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(action, { preserveScroll: true });
    };
    return (
        <form onSubmit={submit} className="space-y-6">
            <p className="text-xs text-foreground-muted">
                {t.profile.revision}: {profile.revision}
            </p>
            <SimplesGroup form={form} regApIbsCbsSn={iss.reg_ap_ibscbs_sn ?? null} />
            <PresumidoGroup form={form} ibscbsReduction={iss.ibscbs_reduction ?? null} />
            <IssGroup form={form} iss={iss} />
            <DueGroup form={form} />
            <Button type="submit" disabled={form.processing}>
                {t.profile.save}
            </Button>
        </form>
    );
}
