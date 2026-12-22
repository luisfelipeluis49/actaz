import { type InertiaFormProps, useForm } from '@inertiajs/react';

import { Reveal } from '../../../motion';
import { FormField, Input, Select } from '../../../ui';
import { FormDialog, WIDE } from '../forms/FormDialog';
import { staying } from '../forms/staying';
import type { ChargeConfig, FinanceTitle } from '../titles-types';
import { hundredthsOf, percentText } from './percent';

/** Rates are typed as percents here and sent as the hundredths the server keeps. */
type ChargesData = {
    multa_bps: string;
    encargos_mode: string;
    contratual_monthly_bps: string;
    confirm_warning: boolean;
};
type ChargesForm = InertiaFormProps<ChargesData>;

const MODES = [
    { value: 'legal', label: 'IPCA e taxa legal (contrato omisso)' },
    { value: 'contratual', label: 'Juros mensais do contrato' },
    { value: 'nenhum', label: 'Sem encargos' },
];
/** Above this fine the server asks for a confirmation. */
const HIGH_FINE = 1000;
const INVALID = 'Informe um percentual entre 0 e 100, como 2 ou 1,5.';

function useCharges(title: FinanceTitle, config: ChargeConfig | undefined, onSaved: () => void) {
    const monthly = config?.contratual_monthly_bps;
    const form = useForm<ChargesData>({
        multa_bps: percentText(config?.multa_bps ?? 0),
        encargos_mode: config?.encargos_mode ?? 'legal',
        contratual_monthly_bps: monthly === null || monthly === undefined ? '' : percentText(monthly),
        confirm_warning: false,
    });
    const submit = () => {
        const { multa_bps: fine, contratual_monthly_bps: interest, encargos_mode: mode } = form.data;
        const contractual = mode === 'contratual';
        if (hundredthsOf(fine) === null) return form.setError('multa_bps', INVALID);
        if (contractual && hundredthsOf(interest) === null) return form.setError('contratual_monthly_bps', INVALID);
        form.transform((data) => ({
            ...data,
            multa_bps: hundredthsOf(fine),
            contratual_monthly_bps: contractual ? hundredthsOf(interest) : null,
        }));
        return form.post(`/erp/financeiro/titulos/${title.id}/encargos`, staying(onSaved));
    };
    return { form, submit };
}

function Rates({ form }: { form: ChargesForm }) {
    const { data, errors } = form;
    const contractual = data.encargos_mode === 'contratual';
    return (
        <>
            <FormField label="Correção e juros" error={errors.encargos_mode} className={WIDE}>
                <Select
                    value={data.encargos_mode}
                    onChange={(event) => form.setData('encargos_mode', event.target.value)}
                    options={MODES}
                />
            </FormField>
            {contractual && (
                <Reveal className={WIDE}>
                    <FormField label="Juros ao mês (%)" error={errors.contratual_monthly_bps}>
                        <Input
                            inputMode="decimal"
                            value={data.contratual_monthly_bps}
                            onChange={(event) => form.setData('contratual_monthly_bps', event.target.value)}
                            required
                        />
                    </FormField>
                </Reveal>
            )}
            <FormField
                label="Multa (%)"
                hint="Sugestão: 2%. Se o contrato é omisso, deixe 0%."
                error={errors.multa_bps}
                className={WIDE}
            >
                <Input
                    inputMode="decimal"
                    value={data.multa_bps}
                    onChange={(event) => form.setData('multa_bps', event.target.value)}
                    required
                />
            </FormField>
        </>
    );
}

type ChargesProps = { title: FinanceTitle; config?: ChargeConfig; onClose: () => void };

/** What is added to a receivable that is paid late. */
export function ChargesDialog({ title, config, onClose }: ChargesProps) {
    const { form, submit } = useCharges(title, config, onClose);
    const high = (hundredthsOf(form.data.multa_bps) ?? 0) > HIGH_FINE;
    return (
        <FormDialog
            title="Juros e multa"
            description={title.description}
            size="sm"
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel="Salvar encargos"
        >
            <Rates form={form} />
            {high && (
                <Reveal className={WIDE}>
                    <label className="flex items-start gap-2.5 text-sm text-foreground">
                        <input
                            type="checkbox"
                            className="mt-0.5"
                            checked={form.data.confirm_warning}
                            onChange={(event) => form.setData('confirm_warning', event.target.checked)}
                            required
                        />
                        <span>Confirmo o alerta de risco de redução judicial da multa.</span>
                    </label>
                    {form.errors.confirm_warning && (
                        <p role="alert" className="mt-1 text-sm font-medium text-danger">
                            {form.errors.confirm_warning}
                        </p>
                    )}
                </Reveal>
            )}
        </FormDialog>
    );
}
