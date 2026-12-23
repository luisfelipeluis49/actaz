import type { ReactNode } from 'react';

import { feeModes, termsText as text } from '../../../i18n/proposals';
import { formatCurrencyBRL } from '../../../i18n/pt-BR';
import { AgreedFeeInfo } from '../../finance/AgreedFeeInfo';
import { Lively } from '../../motion';
import { FormField, Select } from '../../ui';
import { CheckRow } from '../CheckRow';
import { AmountField, CountField } from './AmountField';
import type { Unit } from './amounts';
import type { Fee, FeeMode, PricingOptions, Reference } from './types';

type MoneyName = 'fixed' | 'claim' | 'percentage' | 'benefit' | 'sucumbencia';
type AmountName = MoneyName | 'units';

type AmountKey = 'fixed_cents' | 'claim_cents' | 'percentage_bps' | 'benefit_cents' | 'sucumbencia_cents';
type AmountSpec = {
    key: AmountKey;
    label: (fee: Fee) => string;
    unit?: Unit;
    id?: string;
    hint?: string;
    aside?: ReactNode;
};

const AMOUNTS: Record<MoneyName, AmountSpec> = {
    fixed: {
        key: 'fixed_cents',
        id: 'terms-fixed',
        aside: <AgreedFeeInfo />,
        label: ({ mode }) => (mode && FIXED_LABEL[mode]) ?? text.fixed,
    },
    claim: { key: 'claim_cents', label: () => text.claim },
    percentage: {
        key: 'percentage_bps',
        id: 'terms-percentage',
        aside: <AgreedFeeInfo general />,
        unit: '%',
        label: (fee) => (isSuccess(fee) ? text.successPercentage : text.percentage),
    },
    benefit: { key: 'benefit_cents', label: () => text.benefit },
    sucumbencia: {
        key: 'sucumbencia_cents',
        id: 'terms-sucumbencia-estimate',
        label: () => text.sucumbenciaEstimate,
        hint: text.sucumbenciaHint,
    },
};

/** The values each way of charging asks for. The hybrid one adds its fixed part last, so the others stay put. */
const ASKED: Record<FeeMode, AmountName[]> = {
    fixo: ['fixed'],
    percentual_sobre_valor_causa: ['claim', 'percentage'],
    exito: ['percentage', 'benefit', 'sucumbencia'],
    por_hora: ['fixed', 'units'],
    mensal_partido: ['fixed', 'units'],
    hibrido: ['percentage', 'benefit', 'sucumbencia', 'fixed'],
};

const FIXED_LABEL: Partial<Record<FeeMode, string>> = { por_hora: text.hourly, mensal_partido: text.monthly };

const isSuccess = ({ mode }: Fee) => mode === 'exito' || mode === 'hibrido';

type SetFee = (changes: Partial<Fee>) => void;
type AmountProps = { name: AmountName; fee: Fee; set: SetFee };

function Amount({ name, fee, set }: AmountProps) {
    if (name === 'units') {
        const label = fee.mode === 'por_hora' ? text.hours : text.months;
        return <CountField label={label} value={fee.units} onChange={(units) => set({ units })} max={1200} />;
    }
    const { key, unit, ...field } = AMOUNTS[name];
    return (
        <AmountField
            {...field}
            label={field.label(fee)}
            unit={unit}
            value={fee[key]}
            onChange={(value) => set({ [key]: value })}
        />
    );
}

/** Pro bono work only exists as a fixed fee of zero, so choosing it first also answers how to charge. */
const proBono = (fee: Fee, on: boolean): Partial<Fee> =>
    on && !fee.mode ? { pro_bono: on, mode: 'fixo', fixed_cents: 0 } : { pro_bono: on };

/** What the lawyer declares about the fee. */
function Declarations({ fee, set, area }: { fee: Fee; set: SetFee; area?: string | null }) {
    const withoutContent = fee.mode === 'exito' && (!area || area === 'familia');
    return (
        <Lively as="div" className="relative flex flex-wrap gap-x-8 gap-y-2.5">
            <CheckRow
                key="pro-bono"
                id="terms-pro-bono"
                checked={fee.pro_bono}
                onChange={(on) => set(proBono(fee, on))}
            >
                {text.proBono}
            </CheckRow>
            {isSuccess(fee) && (
                <CheckRow
                    key="money"
                    id="terms-money"
                    checked={fee.success_in_money === true}
                    onChange={(success_in_money) => set({ success_in_money })}
                >
                    {text.successMoney}
                </CheckRow>
            )}
            {withoutContent && (
                <CheckRow
                    key="content"
                    checked={fee.family_without_economic_content}
                    onChange={(on) => set({ family_without_economic_content: on })}
                >
                    {text.noEconomicContent}
                </CheckRow>
            )}
        </Lively>
    );
}

type FeeFieldsProps = {
    fee: Fee;
    onChange: (fee: Fee) => void;
    area?: string | null;
    /** What stands for "not chosen yet". */
    empty?: string;
    /** The way of charging cannot wait. */
    required?: boolean;
    /** A field that goes before these, in the same grid. */
    children?: ReactNode;
};

const modes = Object.entries(feeModes).map(([value, label]) => ({ value, label }));

/** How the firm charges. Another way of charging asks for other values: the fields change places. */
export function FeeFields({ fee, onChange, area, empty = text.choose, required, children }: FeeFieldsProps) {
    const set: SetFee = (changes) => onChange({ ...fee, ...changes });
    return (
        <div className="space-y-4">
            <Lively as="div" className="relative grid items-start gap-4 sm:grid-cols-2">
                {children}
                <FormField key="mode" id="terms-mode" label={text.mode} required={required}>
                    <Select
                        value={fee.mode ?? ''}
                        placeholder={empty}
                        options={modes}
                        onChange={({ target }) => set({ mode: (target.value || null) as Fee['mode'] })}
                    />
                </FormField>
                {fee.mode && ASKED[fee.mode].map((name) => <Amount key={name} {...{ name, fee, set }} />)}
            </Lively>
            <Declarations {...{ fee, set, area }} />
        </div>
    );
}

type ReferenceProps = { value: Reference; options: PricingOptions; onChange: (reference: Reference) => void };

/** The row of the OAB table the fee is compared with. */
export function ReferenceFields({ value, options, onChange }: ReferenceProps) {
    const uf = value.service_uf ?? options.default_uf;
    const rows = options.minimums.filter((minimum) => minimum.uf === uf);
    const gone = value.minimum_id !== null && !rows.some(({ id }) => id === value.minimum_id);
    const services = rows.map((row) => ({
        value: String(row.id),
        label: `${row.service} (${formatCurrencyBRL(row.minimum_cents)})`,
    }));
    const missing = gone ? [{ value: String(value.minimum_id), label: text.unavailable, disabled: true }] : [];
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <FormField label={text.serviceUf}>
                <Select
                    value={value.service_uf ?? ''}
                    placeholder={text.firmUf(options.default_uf)}
                    options={options.states.map((state) => ({ value: state, label: state }))}
                    onChange={({ target }) => onChange({ service_uf: target.value || null, minimum_id: null })}
                />
            </FormField>
            <FormField
                id="terms-service"
                label={text.service}
                hint={rows.length === 0 ? text.noneForUf(uf) : undefined}
            >
                <Select
                    value={value.minimum_id ?? ''}
                    placeholder={text.noService}
                    options={[...missing, ...services]}
                    onChange={({ target }) =>
                        onChange({
                            service_uf: value.service_uf,
                            minimum_id: target.value === '' ? null : Number(target.value),
                        })
                    }
                />
            </FormField>
        </div>
    );
}
