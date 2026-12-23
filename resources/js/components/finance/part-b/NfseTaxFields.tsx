import { invoicingText as text } from '../../../i18n/invoicing';
import { nfseTaxText as tax } from '../../../i18n/nfse-tax';
import { FormField, Input, Select } from '../../ui';
import { brDate, type FirmNfseSettings } from './invoicing-types';
import { issuesThroughSaoPaulo, type SettingsForm } from './useNfseSettingsForm';

const t = text.nfse;
const REDUCED = ['200', '200052'] as const;
const FULL_RATE = ['000', '000001'] as const;
const PROPOSED_OPERATION = '100301';

type Props = { form: SettingsForm; settings: FirmNfseSettings };
type PercentKey =
    | 'own_pis_rate_percent'
    | 'own_cofins_rate_percent'
    | 'simples_effective_rate_percent'
    | 'approx_federal_percent'
    | 'approx_state_percent'
    | 'approx_city_percent';

function GroupTitle({ title, note }: { title: string; note?: string }) {
    return (
        <div className="sm:col-span-2">
            <p className="text-sm font-semibold text-foreground">{title}</p>
            {note && <p className="mt-1 text-sm text-foreground-muted">{note}</p>}
        </div>
    );
}

function PercentField(props: { form: SettingsForm; name: PercentKey; label: string; max: string; hint?: string }) {
    const { form, name, label, max, hint } = props;
    return (
        <FormField label={label} hint={hint} error={form.errors[name]}>
            <Input
                type="number"
                min="0"
                max={max}
                step="0.01"
                value={form.data[name]}
                onChange={(e) => form.setData(name, e.target.value)}
            />
        </FormField>
    );
}

function choiceOf(cst: string, classification: string) {
    if (!cst && !classification) return '';
    if (cst === REDUCED[0] && classification === REDUCED[1]) return 'reduced';
    if (cst === FULL_RATE[0] && classification === FULL_RATE[1]) return 'full';
    return 'kept';
}

function ReductionRequirements({ form, settings }: Props) {
    const stored = choiceOf(settings.ibscbs_cst ?? '', settings.ibscbs_c_class_trib ?? '') === 'reduced';
    const confirmedAt = stored ? settings.ibscbs_reduction_confirmed_at : null;
    return (
        <div className="grid gap-2 rounded-control border border-border p-3 text-sm sm:col-span-2">
            <p className="font-medium text-foreground">{tax.ibscbs.requirementsTitle}</p>
            <ul className="list-disc pl-5 text-foreground-muted">
                {tax.ibscbs.requirements.map((requirement) => (
                    <li key={requirement}>{requirement}</li>
                ))}
            </ul>
            {confirmedAt ? (
                <p className="font-medium text-foreground">{tax.ibscbs.confirmed(brDate(confirmedAt.slice(0, 10)))}</p>
            ) : (
                <label className="flex items-center gap-3 font-medium text-foreground">
                    <input
                        className="ax-focus-ring size-5 shrink-0 accent-primary"
                        type="checkbox"
                        checked={form.data.confirm_ibscbs_reduction}
                        onChange={(e) => form.setData('confirm_ibscbs_reduction', e.target.checked)}
                    />
                    {tax.ibscbs.confirm}
                </label>
            )}
            {form.errors.confirm_ibscbs_reduction && (
                <p role="alert" className="font-medium text-danger">
                    {form.errors.confirm_ibscbs_reduction}
                </p>
            )}
        </div>
    );
}

function IbsCbsFields({ form, settings }: Props) {
    const { data, setData, errors } = form;
    const choice = choiceOf(data.ibscbs_cst, data.ibscbs_c_class_trib);
    const [storedCst, storedClass] = [settings.ibscbs_cst ?? '', settings.ibscbs_c_class_trib ?? ''];
    function choose(next: string) {
        const codes = { reduced: REDUCED, full: FULL_RATE, kept: [storedCst, storedClass] }[next] ?? ['', ''];
        setData('ibscbs_cst', codes[0]);
        setData('ibscbs_c_class_trib', codes[1]);
        setData('ibscbs_c_ind_op', next === '' ? '' : data.ibscbs_c_ind_op || PROPOSED_OPERATION);
        setData('confirm_ibscbs_reduction', false);
    }
    return (
        <>
            <FormField
                label={tax.ibscbs.label}
                hint={tax.ibscbs.hint}
                error={errors.ibscbs_c_class_trib ?? errors.ibscbs_cst}
            >
                <Select value={choice} onChange={(e) => choose(e.target.value)}>
                    <option value="">{tax.ibscbs.unset}</option>
                    <option value="reduced">{tax.ibscbs.reduced}</option>
                    <option value="full">{tax.ibscbs.full}</option>
                    {choiceOf(storedCst, storedClass) === 'kept' && (
                        <option value="kept">{tax.ibscbs.kept(storedCst, storedClass)}</option>
                    )}
                </Select>
            </FormField>
            <FormField label={tax.ibscbs.operation} hint={tax.ibscbs.operationHint} error={errors.ibscbs_c_ind_op}>
                <Input
                    maxLength={6}
                    inputMode="numeric"
                    value={data.ibscbs_c_ind_op}
                    onChange={(e) => setData('ibscbs_c_ind_op', e.target.value)}
                />
            </FormField>
            {choice === 'reduced' && <ReductionRequirements form={form} settings={settings} />}
        </>
    );
}

function SaoPauloTaxFields({ form }: { form: SettingsForm }) {
    return (
        <>
            <p className="text-xs text-foreground-muted sm:col-span-2">{t.cityTaxNote}</p>
            <FormField label={t.rpsTaxationLabel} error={form.errors.rps_taxation}>
                <Select value={form.data.rps_taxation} onChange={(e) => form.setData('rps_taxation', e.target.value)}>
                    <option value="">{t.rpsTaxationUnset}</option>
                    <option value="T">{t.rpsTaxationInCity}</option>
                </Select>
            </FormField>
            <PercentField form={form} name="own_pis_rate_percent" label={t.ownPisLabel} max="9.99" />
            <PercentField form={form} name="own_cofins_rate_percent" label={t.ownCofinsLabel} max="9.99" />
        </>
    );
}

function OwnTaxFields({ form }: { form: SettingsForm }) {
    return (
        <>
            <GroupTitle title={tax.own.title} note={tax.own.note} />
            <PercentField form={form} name="own_pis_rate_percent" label={t.ownPisLabel} max="9.99" />
            <PercentField form={form} name="own_cofins_rate_percent" label={t.ownCofinsLabel} max="9.99" />
            <FormField label={tax.own.base} hint={tax.own.baseHint} error={form.errors.own_tax_base}>
                <Select value={form.data.own_tax_base} onChange={(e) => form.setData('own_tax_base', e.target.value)}>
                    <option value="">{tax.own.baseUnset}</option>
                    <option value="conservadora">{tax.own.baseFull}</option>
                    <option value="tema_118">{tax.own.baseLessIss}</option>
                </Select>
            </FormField>
        </>
    );
}

function ApproximateFields({ form }: { form: SettingsForm }) {
    const { data, setData, errors } = form;
    return (
        <>
            <GroupTitle title={tax.approximate.title} note={tax.approximate.note} />
            <PercentField form={form} name="approx_federal_percent" label={tax.approximate.federal} max="100" />
            <PercentField form={form} name="approx_state_percent" label={tax.approximate.state} max="100" />
            <PercentField form={form} name="approx_city_percent" label={tax.approximate.city} max="100" />
            <FormField label={tax.approximate.sourceDate} error={errors.approx_source_date}>
                <Input
                    type="date"
                    value={data.approx_source_date}
                    onChange={(e) => setData('approx_source_date', e.target.value)}
                />
            </FormField>
            <FormField
                className="sm:col-span-2"
                label={tax.approximate.source}
                hint={tax.approximate.sourceHint}
                error={errors.approx_source}
            >
                <Input
                    maxLength={160}
                    value={data.approx_source}
                    onChange={(e) => setData('approx_source', e.target.value)}
                />
            </FormField>
        </>
    );
}

function SimplesFields({ form }: { form: SettingsForm }) {
    const { data, setData, errors } = form;
    return (
        <>
            <GroupTitle title={tax.simples.title} />
            <PercentField
                form={form}
                name="simples_effective_rate_percent"
                label={tax.simples.rate}
                hint={tax.simples.rateHint}
                max="99.99"
            />
            <FormField
                label={tax.simples.month}
                hint={tax.simples.monthHint}
                error={errors.simples_effective_rate_month}
            >
                <Input
                    type="month"
                    value={data.simples_effective_rate_month}
                    onChange={(e) => setData('simples_effective_rate_month', e.target.value)}
                />
            </FormField>
            <FormField
                className="sm:col-span-2"
                label={tax.simples.ibscbs}
                hint={tax.simples.ibscbsHint}
                error={errors.reg_ap_ibscbs_sn}
            >
                <Select value={data.reg_ap_ibscbs_sn} onChange={(e) => setData('reg_ap_ibscbs_sn', e.target.value)}>
                    <option value="">{tax.simples.ibscbsUnset}</option>
                    <option value="1">{tax.simples.inDas}</option>
                    <option value="2">{tax.simples.ibsOutside}</option>
                    <option value="3">{tax.simples.bothOutside}</option>
                </Select>
            </FormField>
        </>
    );
}

/** Only the questions the firm's own regime and issuer need. */
export function NfseTaxFields({ form, settings }: Props) {
    if (form.data.op_simp_nac === '3') return <SimplesFields form={form} />;
    if (form.data.op_simp_nac !== '1') return null;
    return (
        <>
            <IbsCbsFields form={form} settings={settings} />
            {issuesThroughSaoPaulo(form.data) ? (
                <SaoPauloTaxFields form={form} />
            ) : (
                <>
                    <OwnTaxFields form={form} />
                    <ApproximateFields form={form} />
                </>
            )}
        </>
    );
}
