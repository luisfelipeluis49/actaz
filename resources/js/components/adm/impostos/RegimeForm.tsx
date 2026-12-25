import { type InertiaFormProps, useForm } from '@inertiajs/react';

import type { FormEvent } from 'react';

import { financeText as text } from '../../../i18n/finance';
import { bind } from '../../finance/part-b/forms/bind';
import { type FiscalSettings, LEDGER_URL } from '../../finance/part-b/ledger-types';
import { Button, FormField, Select } from '../../ui';
import { SectionCard } from '../AdmUi';

/** Legal form, tax regime and recognition of revenue, on /erp/adm/impostos/config. */

type FiscalForm = InertiaFormProps<FiscalSettings>;

const LEGAL_FORMS = [
    { value: 'autonomo_pf', label: text.ui.autonomous },
    { value: 'sociedade', label: text.ui.society },
    { value: 'sociedade_unipessoal', label: text.ui.soloSociety },
];
const RECOGNITIONS = [
    { value: 'caixa', label: text.ui.cash },
    { value: 'competencia', label: text.ui.accrual },
];

const recognitionDefault = (regime: string) => (regime === 'lucro_real' ? 'competencia' : 'caixa');

const regimesFor = (legalForm: string) => [
    { value: 'simples_nacional', label: text.ui.simples },
    { value: 'lucro_presumido', label: text.ui.presumed },
    { value: 'lucro_real', label: text.ui.real },
    { value: 'carne_leao', label: text.ui.carneLeao, disabled: legalForm !== 'autonomo_pf' },
];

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

function Fields({ form }: { form: FiscalForm }) {
    const { data, errors } = form;
    const autonomous = data.legal_form === 'autonomo_pf';
    return (
        <>
            <FormField label={text.ui.legalForm} error={errors.legal_form}>
                <Select
                    value={data.legal_form}
                    onChange={(event) => form.setData(nextForLegalForm(data, event.target.value))}
                    options={LEGAL_FORMS}
                />
            </FormField>
            <FormField label={text.ui.taxRegime} error={errors.tax_regime}>
                <Select
                    value={data.tax_regime}
                    onChange={(event) => form.setData(nextForRegime(data, event.target.value))}
                    options={regimesFor(data.legal_form)}
                />
            </FormField>
            <FormField
                label={text.ui.recognition}
                hint={autonomous ? 'O autônomo registra pelo regime de caixa.' : undefined}
                error={errors.revenue_recognition}
            >
                <Select {...bind(form, 'revenue_recognition')} disabled={autonomous} options={RECOGNITIONS} />
            </FormField>
        </>
    );
}

export function RegimeForm({ fiscal }: { fiscal: FiscalSettings }) {
    const form = useForm<FiscalSettings>(fiscal);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((data) => ({
            ...data,
            revenue_recognition: data.legal_form === 'autonomo_pf' ? 'caixa' : data.revenue_recognition,
        }));
        form.patch(`${LEDGER_URL}/configuracoes`, { preserveScroll: true, preserveState: 'errors' });
    };
    return (
        <SectionCard title={text.fiscal}>
            <form className="grid max-w-xl gap-3" onSubmit={submit}>
                <Fields form={form} />
                <Button type="submit" variant="secondary" className="justify-self-start" disabled={form.processing}>
                    {text.ui.saveFiscal}
                </Button>
            </form>
        </SectionCard>
    );
}
