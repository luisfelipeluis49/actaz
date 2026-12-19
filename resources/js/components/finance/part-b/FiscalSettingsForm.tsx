import { type InertiaFormProps, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { financeText as text } from '../../../i18n/finance';
import { Button, Card, CardTitle, FormField, Select } from '../../ui';
import { type FiscalSettings, recognitionDefault } from './ledger-types';

type FiscalForm = InertiaFormProps<FiscalSettings>;

/** Changing the legal form keeps the tax regime and revenue recognition consistent with it. */
function nextForLegalForm(data: FiscalSettings, legalForm: string): FiscalSettings {
    const autonomous = legalForm === 'autonomo_pf';
    let taxRegime = data.tax_regime;
    if (autonomous && data.tax_regime !== 'carne_leao') taxRegime = 'carne_leao';
    else if (!autonomous && data.tax_regime === 'carne_leao') taxRegime = 'simples_nacional';
    return {
        ...data,
        legal_form: legalForm,
        tax_regime: taxRegime,
        revenue_recognition: autonomous ? 'caixa' : recognitionDefault(data.tax_regime),
    };
}

function nextForRegime(data: FiscalSettings, regime: string): FiscalSettings {
    return {
        ...data,
        tax_regime: regime,
        revenue_recognition: data.legal_form === 'autonomo_pf' ? 'caixa' : recognitionDefault(regime),
    };
}

function FiscalFields({ form }: { form: FiscalForm }) {
    return (
        <>
            <FormField label={text.ui.legalForm} id="forma-juridica" error={form.errors.legal_form}>
                <Select
                    value={form.data.legal_form}
                    onChange={(e) => form.setData(nextForLegalForm(form.data, e.target.value))}
                >
                    <option value="autonomo_pf">{text.ui.autonomous}</option>
                    <option value="sociedade">{text.ui.society}</option>
                    <option value="sociedade_unipessoal">{text.ui.soloSociety}</option>
                </Select>
            </FormField>
            <FormField label={text.ui.taxRegime} id="regime-tributario" error={form.errors.tax_regime}>
                <Select
                    value={form.data.tax_regime}
                    onChange={(e) => form.setData(nextForRegime(form.data, e.target.value))}
                >
                    <option value="simples_nacional">{text.ui.simples}</option>
                    <option value="lucro_presumido">{text.ui.presumed}</option>
                    <option value="lucro_real">{text.ui.real}</option>
                    <option value="carne_leao" disabled={form.data.legal_form !== 'autonomo_pf'}>
                        {text.ui.carneLeao}
                    </option>
                </Select>
            </FormField>
            <FormField label={text.ui.recognition} id="reconhecimento-receita" error={form.errors.revenue_recognition}>
                <Select
                    value={form.data.revenue_recognition}
                    disabled={form.data.legal_form === 'autonomo_pf'}
                    onChange={(e) => form.setData('revenue_recognition', e.target.value)}
                >
                    <option value="caixa">{text.ui.cash}</option>
                    <option value="competencia">{text.ui.accrual}</option>
                </Select>
            </FormField>
        </>
    );
}

export function FiscalSettingsForm({ fiscal }: { fiscal: FiscalSettings }) {
    const form = useForm(fiscal);
    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((data) => ({
            ...data,
            revenue_recognition: data.legal_form === 'autonomo_pf' ? 'caixa' : data.revenue_recognition,
        }));
        form.patch('/erp/financeiro/configuracoes');
    }
    return (
        <Card as="section" aria-labelledby="fiscal-title" className="p-5">
            <CardTitle as="h2" id="fiscal-title">
                {text.fiscal}
            </CardTitle>
            <form onSubmit={submit} className="mt-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                <FiscalFields form={form} />
                <div className="flex items-end">
                    <Button type="submit" disabled={form.processing}>
                        {text.ui.saveFiscal}
                    </Button>
                </div>
            </form>
        </Card>
    );
}
