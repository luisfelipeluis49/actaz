import { clientPoloShortLabels } from '../../../../i18n/cases';
import { jurimetriaText as t } from '../../../../i18n/jurimetria';
import { Button, Card, FormField, Select } from '../../../ui';
import { Notice } from '../Notice';
import { type Estimate, integer, interval, type OpenCase, pct } from './types';
import type { JurimetriaForm } from './useJurimetriaForm';

function EstimateStat({ label, value }: { label: string; value: string }) {
    return (
        <div className="rounded-control border border-border bg-surface-subtle p-3">
            <dt className="text-sm text-foreground-muted">{label}</dt>
            <dd className="mt-1 text-lg font-semibold text-foreground tabular-nums">{value}</dd>
        </div>
    );
}

function EstimateResult({ estimate }: { estimate: Estimate | null }) {
    if (estimate === null) {
        return (
            <Notice tone="warning" role="status">
                {t.estimate.insufficient}
            </Notice>
        );
    }
    return (
        <div role="status" className="space-y-2">
            <p className="text-sm text-foreground-muted">{t.estimate.basis[estimate.basis]}</p>
            <dl className="grid gap-3 sm:grid-cols-4">
                <EstimateStat label={t.estimate.sample} value={integer.format(estimate.sample)} />
                <EstimateStat label={t.estimate.rate} value={pct(estimate.success_bp)} />
                <EstimateStat label={t.estimate.interval} value={interval(estimate.low_bp, estimate.high_bp)} />
                <EstimateStat label={t.estimate.settlement} value={pct(estimate.settlement_bp)} />
            </dl>
        </div>
    );
}

/** Picker label: the case title plus its client polo, when recorded (#198). */
function openCaseLabel(item: OpenCase): string {
    const polo = item.client_polo ? clientPoloShortLabels[item.client_polo] : undefined;
    return polo ? `${item.title} · ${polo}` : item.title;
}

type Props = {
    state: JurimetriaForm;
    openCases: OpenCase[];
    estimate: { case_id: number; estimate: Estimate | null } | null;
};

export function JurimetriaEstimate({ state, openCases, estimate }: Props) {
    const { form, fieldErrors, submit } = state;
    return (
        <Card as="section" aria-labelledby="juri-estimativa" className="space-y-3 p-6">
            <h2 id="juri-estimativa" className="text-lg font-semibold text-foreground">
                {t.estimate.title}
            </h2>
            <p className="text-sm text-foreground-muted">{t.estimate.help}</p>
            <form onSubmit={submit} noValidate className="flex flex-wrap items-end gap-3">
                <FormField id="juri-processo" label={t.estimate.select} error={fieldErrors.processo}>
                    <Select
                        value={form.data.processo}
                        onChange={(e) => form.setData('processo', e.target.value)}
                        placeholder={t.estimate.choose}
                        options={openCases.map((item) => ({ value: String(item.id), label: openCaseLabel(item) }))}
                    />
                </FormField>
                <Button type="submit">{t.estimate.submit}</Button>
            </form>
            {estimate && <EstimateResult estimate={estimate.estimate} />}
        </Card>
    );
}
