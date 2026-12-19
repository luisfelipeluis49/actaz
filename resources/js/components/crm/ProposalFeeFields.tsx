import { feeModes, proposalText as text } from '../../i18n/proposals';
import { formatCurrencyBRL } from '../../i18n/pt-BR';
import { DecimalField, type Fee, Field, fieldClass, type PricingOptions, type Terms } from './ProposalBase';

type SetFee = <K extends keyof Fee>(key: K, value: Fee[K]) => void;

const checkboxRow = 'flex items-center gap-2 text-sm text-foreground';
const checkbox = 'ax-focus-ring size-4 accent-primary';

function ModeSelect({ mode, set }: { mode: Fee['mode']; set: SetFee }) {
    return (
        <Field label={text.mode}>
            <select
                className={fieldClass}
                value={mode ?? ''}
                onChange={(e) => set('mode', (e.target.value || null) as Fee['mode'])}
            >
                <option value="">{text.choose}</option>
                {Object.entries(feeModes).map(([key, label]) => (
                    <option key={key} value={key}>
                        {label}
                    </option>
                ))}
            </select>
        </Field>
    );
}

function amountLabel(mode: Fee['mode']) {
    if (mode === 'por_hora') return text.hourlyRate;
    if (mode === 'mensal_partido') return text.monthlyRate;
    return text.fixedAmount;
}

function UnitsField({ fee, set }: { fee: Fee; set: SetFee }) {
    return (
        <Field label={fee.mode === 'por_hora' ? text.hours : text.months}>
            <input
                type="number"
                min="1"
                max="1200"
                step="1"
                className={fieldClass}
                value={fee.units ?? ''}
                onChange={(e) => set('units', e.target.value === '' ? null : Number(e.target.value))}
            />
        </Field>
    );
}

function SuccessFields({ fee, area, set }: { fee: Fee; area?: string | null; set: SetFee }) {
    return (
        <>
            <DecimalField
                label={text.benefit}
                value={fee.benefit_cents}
                onChange={(value) => set('benefit_cents', value)}
            />
            <DecimalField
                label={text.sucumbenciaEstimate}
                value={fee.sucumbencia_cents}
                onChange={(value) => set('sucumbencia_cents', value)}
            />
            <label className={checkboxRow}>
                <input
                    type="checkbox"
                    className={checkbox}
                    checked={fee.success_in_money === true}
                    onChange={(e) => set('success_in_money', e.target.checked)}
                />
                {text.successMoney}
            </label>
            {fee.mode === 'exito' && (area === 'familia' || !area) && (
                <label className={checkboxRow}>
                    <input
                        type="checkbox"
                        className={checkbox}
                        checked={fee.family_without_economic_content}
                        onChange={(e) => set('family_without_economic_content', e.target.checked)}
                    />
                    {text.noEconomicContent}
                </label>
            )}
        </>
    );
}

function AmountFields({ fee, set }: { fee: Fee; set: SetFee }) {
    const mode = fee.mode;
    const success = mode === 'exito' || mode === 'hibrido';
    const claim = mode === 'percentual_sobre_valor_causa';
    const rate = mode === 'por_hora' || mode === 'mensal_partido';
    return (
        <>
            {(mode === 'fixo' || mode === 'hibrido' || rate) && (
                <DecimalField
                    label={amountLabel(mode)}
                    value={fee.fixed_cents}
                    onChange={(value) => set('fixed_cents', value)}
                />
            )}
            {rate && <UnitsField fee={fee} set={set} />}
            {claim && (
                <DecimalField
                    label={text.claimAmount}
                    value={fee.claim_cents}
                    onChange={(value) => set('claim_cents', value)}
                />
            )}
            {(claim || success) && (
                <DecimalField
                    label={success ? text.successPercentage : text.percentage}
                    value={fee.percentage_bps}
                    max={10000}
                    onChange={(value) => set('percentage_bps', value)}
                />
            )}
        </>
    );
}

export function FeeFields({ fee, area, onChange }: { fee: Fee; area?: string | null; onChange: (fee: Fee) => void }) {
    const success = fee.mode === 'exito' || fee.mode === 'hibrido';
    const set: SetFee = (key, value) => onChange({ ...fee, [key]: value });

    return (
        <fieldset className="grid min-w-0 grid-cols-1 gap-3 sm:grid-cols-2">
            <legend className="mb-3 font-semibold text-foreground">{text.fees}</legend>
            <ModeSelect mode={fee.mode} set={set} />
            <AmountFields fee={fee} set={set} />
            {success && <SuccessFields fee={fee} area={area} set={set} />}
            <label className={`${checkboxRow} sm:col-span-2`}>
                <input
                    type="checkbox"
                    className={checkbox}
                    checked={fee.pro_bono}
                    onChange={(e) => set('pro_bono', e.target.checked)}
                />
                {text.proBono}
            </label>
        </fieldset>
    );
}

export type Reference = Pick<Terms, 'service_uf' | 'minimum_id'>;

type ReferenceProps = {
    value: Reference;
    options: PricingOptions;
    onChange: (reference: Reference) => void;
};

function UfSelect({ value, options, onChange }: ReferenceProps) {
    return (
        <Field label={text.serviceUf}>
            <select
                className={fieldClass}
                value={value.service_uf ?? ''}
                onChange={(e) => onChange({ service_uf: e.target.value || null, minimum_id: null })}
            >
                <option value="">
                    {text.useFirmUf}
                    {options.default_uf ? ` (${options.default_uf})` : ''}
                </option>
                {options.states.map((state) => (
                    <option key={state}>{state}</option>
                ))}
            </select>
        </Field>
    );
}

function ServiceSelect({ value, options, onChange }: ReferenceProps) {
    const uf = value.service_uf ?? options.default_uf;
    const rows = options.minimums.filter((minimum) => minimum.uf === uf);
    const unavailable = value.minimum_id !== null && !rows.some((minimum) => minimum.id === value.minimum_id);
    return (
        <Field label={text.service}>
            <select
                className={fieldClass}
                value={value.minimum_id ?? ''}
                onChange={(e) =>
                    onChange({
                        service_uf: value.service_uf,
                        minimum_id: e.target.value === '' ? null : Number(e.target.value),
                    })
                }
            >
                <option value="">{text.noService}</option>
                {unavailable && (
                    <option value={value.minimum_id ?? ''} disabled>
                        {text.invalid}
                    </option>
                )}
                {rows.map((row) => (
                    <option key={row.id} value={row.id}>
                        {row.service} · {formatCurrencyBRL(row.minimum_cents)}
                    </option>
                ))}
            </select>
        </Field>
    );
}

export function ReferenceFields(props: ReferenceProps) {
    return (
        <div className="grid min-w-0 grid-cols-1 gap-3 sm:grid-cols-2">
            <UfSelect {...props} />
            <ServiceSelect {...props} />
        </div>
    );
}
