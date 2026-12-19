import { useForm } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';

import { bpsToPercentInput, centsToBrlInput, impostosPtBR as t } from '../../../i18n/impostos';
import { Button, cn, FormField, Input, Select } from '../../ui';
import { checkClass } from '../AdmUi';

/** Tax profile form for /erp/adm/impostos/config (Simples, Presumido, ISS, due days, withholding). */

export interface TaxProfile {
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

export type WithholdingDefaults = Record<string, { irrf_bps: number; csrf_bps: number; iss_retido: boolean }>;

const CLIENT_TYPES = ['pessoa_juridica', 'pessoa_fisica', 'orgao_publico'] as const;

function withholdingData(defaults: WithholdingDefaults) {
    const [pj, pf, op] = CLIENT_TYPES.map((type) => defaults[type]);
    return {
        pessoa_juridica_irrf_percent: bpsToPercentInput(pj.irrf_bps),
        pessoa_juridica_csrf_percent: bpsToPercentInput(pj.csrf_bps),
        pessoa_juridica_iss_retido: pj.iss_retido,
        pessoa_fisica_irrf_percent: bpsToPercentInput(pf.irrf_bps),
        pessoa_fisica_csrf_percent: bpsToPercentInput(pf.csrf_bps),
        pessoa_fisica_iss_retido: pf.iss_retido,
        orgao_publico_irrf_percent: bpsToPercentInput(op.irrf_bps),
        orgao_publico_csrf_percent: bpsToPercentInput(op.csrf_bps),
        orgao_publico_iss_retido: op.iss_retido,
    };
}

function profileData(profile: TaxProfile) {
    return {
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
    };
}

function useConfigForm(profile: TaxProfile, defaults: WithholdingDefaults) {
    return useForm({ ...profileData(profile), ...withholdingData(defaults) });
}

type ConfigForm = ReturnType<typeof useConfigForm>;
type Key = keyof ConfigForm['data'];

function TextField({ form, id, label, hint }: { form: ConfigForm; id: Key; label: string; hint?: string }) {
    return (
        <FormField id={id} label={label} hint={hint} error={form.errors[id]}>
            <Input
                value={String(form.data[id])}
                onChange={(event) => form.setData(id, event.target.value as never)}
                inputMode="decimal"
            />
        </FormField>
    );
}

function OptionField({
    form,
    id,
    label,
    options,
}: {
    form: ConfigForm;
    id: 'simples_annex' | 'iss_mode';
    label: string;
    options: Record<string, string>;
}) {
    return (
        <FormField id={id} label={label} error={form.errors[id]}>
            <Select
                value={form.data[id]}
                onChange={(event) => form.setData(id, event.target.value)}
                options={Object.entries(options).map(([value, optionLabel]) => ({ value, label: optionLabel }))}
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

function SimplesGroup({ form }: { form: ConfigForm }) {
    return (
        <Group legend={t.profile.simplesTitle}>
            <OptionField form={form} id="simples_annex" label={t.profile.annex} options={t.profile.annexOptions} />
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

function PresumidoGroup({ form }: { form: ConfigForm }) {
    return (
        <Group legend={t.profile.presumidoTitle}>
            <TextField form={form} id="presumption_percent" label={t.profile.presumption} />
            <TextField form={form} id="irpj_percent" label={t.profile.irpj} />
            <TextField form={form} id="irpj_additional_percent" label={t.profile.irpjAdditional} />
            <TextField form={form} id="irpj_additional_threshold_brl" label={t.profile.irpjThreshold} />
            <TextField form={form} id="csll_percent" label={t.profile.csll} />
            <TextField form={form} id="pis_percent" label={t.profile.pis} />
            <TextField form={form} id="cofins_percent" label={t.profile.cofins} />
        </Group>
    );
}

function IssGroup({ form }: { form: ConfigForm }) {
    return (
        <Group legend={t.profile.issTitle}>
            <OptionField form={form} id="iss_mode" label={t.profile.issMode} options={t.profile.issModes} />
            <TextField form={form} id="iss_rate_percent" label={t.profile.issRate} />
            <TextField form={form} id="iss_fixed_per_professional_brl" label={t.profile.issFixed} />
            <TextField form={form} id="iss_professionals_count" label={t.profile.issProfessionals} />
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

function WithholdingRow({ form, type }: { form: ConfigForm; type: (typeof CLIENT_TYPES)[number] }) {
    const retido = `${type}_iss_retido` as const;
    return (
        <div className="mb-3 grid gap-3 sm:grid-cols-4">
            <p className="self-end text-sm font-medium text-foreground">{t.profile.clientTypes[type]}</p>
            <TextField form={form} id={`${type}_irrf_percent`} label={t.profile.irrf} />
            <TextField form={form} id={`${type}_csrf_percent`} label={t.profile.csrf} />
            <label className="flex items-end gap-2 pb-2 text-sm text-foreground">
                <input
                    type="checkbox"
                    className={checkClass}
                    checked={Boolean(form.data[retido])}
                    onChange={(event) => form.setData(retido, event.target.checked)}
                />
                {t.profile.issRetido}
            </label>
        </div>
    );
}

function WithholdingGroup({ form }: { form: ConfigForm }) {
    return (
        <fieldset className="rounded-card border border-border bg-surface p-4">
            <legend className="px-1 font-serif text-lg text-foreground">{t.profile.withholdingTitle}</legend>
            <p className="mb-3 text-xs text-foreground-muted">{t.profile.withholdingNote}</p>
            {CLIENT_TYPES.map((type) => (
                <WithholdingRow key={type} form={form} type={type} />
            ))}
        </fieldset>
    );
}

export function TaxConfigForm({
    profile,
    defaults,
    action,
}: {
    profile: TaxProfile;
    defaults: WithholdingDefaults;
    action: string;
}) {
    const form = useConfigForm(profile, defaults);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(action, { preserveScroll: true });
    };
    return (
        <form onSubmit={submit} className="space-y-6">
            <p className="text-xs text-foreground-muted">
                {t.profile.revision}: {profile.revision}
            </p>
            <SimplesGroup form={form} />
            <PresumidoGroup form={form} />
            <IssGroup form={form} />
            <DueGroup form={form} />
            <WithholdingGroup form={form} />
            <Button type="submit" disabled={form.processing}>
                {t.profile.save}
            </Button>
        </form>
    );
}
