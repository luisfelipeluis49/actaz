import { useEffect, useState, type ReactNode } from 'react';
import { feeModes, proposalText as text, type proposalStatuses } from '../../i18n/proposals';
import { formatCurrencyBRL } from '../../i18n/pt-BR';

export const proposalPath = (id: number) => `/erp/crm/oportunidades/${id}/propostas`;
export const templatePath = '/erp/crm/propostas/modelos';
export const minimumPath = '/erp/crm/propostas/tabela-seccional';

export interface Fee {
    mode: keyof typeof feeModes | null;
    fixed_cents: number | null;
    claim_cents: number | null;
    benefit_cents: number | null;
    sucumbencia_cents: number | null;
    percentage_bps: number | null;
    units: number | null;
    success_in_money: boolean | null;
    family_without_economic_content: boolean;
    pro_bono: boolean;
}

export interface Terms {
    fee: Fee;
    object: string;
    scope: 'all' | 'specific' | null;
    instance: string;
    payment: string;
    expenses_included: boolean | null;
    court_costs_included: boolean | null;
    settlement: string;
    sucumbencia: string;
    adjustment_termination: string;
    validity_days: number | null;
    service_uf: string | null;
    minimum_id: number | null;
}

export interface Minimum {
    id: number;
    uf: string;
    service: string;
    practice_area: string | null;
    minimum_cents: number;
}

export interface Finding {
    code: string;
    severity: 'BLOCK' | 'WARN';
    message: string;
    citation: string;
}

export interface Assessment {
    contractual_cents: number | null;
    success_cents: number | null;
    combined_cents: number | null;
    minimum_cents: number | null;
    findings: Finding[];
}

export interface Parties {
    client: string;
    firm: string;
    lawyer: string | null;
    oab: string | null;
}

export interface Version {
    id: number;
    series_id: number | null;
    version: number;
    status: keyof typeof proposalStatuses;
    valid_until: string | null;
    sent_on: string | null;
    resolved_on: string | null;
}

export interface Opportunity {
    id: number;
    contact_id: number;
    title: string;
    practice_area: string;
}

export interface PricingOptions {
    states: string[];
    default_uf: string | null;
    minimums: Minimum[];
}

export const emptyFee: Fee = {
    mode: null,
    fixed_cents: null,
    claim_cents: null,
    benefit_cents: null,
    sucumbencia_cents: null,
    percentage_bps: null,
    units: null,
    success_in_money: null,
    family_without_economic_content: false,
    pro_bono: false,
};

export const fieldClass = 'min-w-0 w-full rounded-md border border-slate-500 bg-white px-3 py-2 text-slate-950';
export const buttonClass =
    'inline-flex items-center justify-center rounded-md border border-slate-500 bg-white px-3 py-2 font-medium text-slate-900 hover:bg-slate-100 disabled:opacity-60';
export const primaryClass =
    'inline-flex items-center justify-center rounded-md bg-slate-900 px-3 py-2 font-medium text-white hover:bg-slate-700 disabled:opacity-60';
export const linkClass = 'font-medium underline underline-offset-2';
export const panelClass = 'min-w-0 space-y-4 rounded-lg border border-slate-300 bg-white p-4 sm:p-5';

export function Field({ label, children }: { label: string; children: ReactNode }) {
    return (
        <label className="grid min-w-0 content-start gap-1 text-sm font-medium text-slate-900">
            {label}
            {children}
        </label>
    );
}

export function Errors({ errors }: { errors: Record<string, string | string[] | undefined> }) {
    const messages = Object.values(errors).flat().filter(Boolean);
    return messages.length ? (
        <ul role="alert" className="list-disc space-y-1 pl-5 text-sm text-red-800">
            {messages.map((message, index) => (
                <li key={index}>{message}</li>
            ))}
        </ul>
    ) : null;
}

function inputDecimal(cents: number | null) {
    if (cents === null) return '';
    return `${Math.trunc(cents / 100)},${String(cents % 100).padStart(2, '0')}`;
}

// Parse decimal digits as integer cents/basis points. The UI never sends fractional JSON numbers.
export function decimalInteger(value: string, max: number): number | null {
    const match = /^(\d{1,11})(?:[,.](\d{0,2}))?$/.exec(value.trim());
    if (!match) return null;
    const amount = Number(match[1]) * 100 + Number((match[2] ?? '').padEnd(2, '0'));
    return amount <= max ? amount : null;
}

export function DecimalField({
    label,
    value,
    onChange,
    max = 1_000_000_000_000,
    required,
}: {
    label: string;
    value: number | null;
    onChange: (value: number | null) => void;
    max?: number;
    required?: boolean;
}) {
    return (
        <Field label={label}>
            <input
                className={fieldClass}
                inputMode="decimal"
                defaultValue={inputDecimal(value)}
                maxLength={14}
                pattern="[0-9]{1,11}([,.][0-9]{0,2})?"
                required={required}
                onChange={(event) => {
                    const input = event.currentTarget;
                    const parsed = decimalInteger(input.value, max);
                    input.setCustomValidity(input.value && parsed === null ? text.invalid : '');
                    onChange(parsed);
                }}
            />
        </Field>
    );
}

export function FeeFields({ fee, area, onChange }: { fee: Fee; area?: string | null; onChange: (fee: Fee) => void }) {
    const mode = fee.mode;
    const success = mode === 'exito' || mode === 'hibrido';
    const claim = mode === 'percentual_sobre_valor_causa';
    const rate = mode === 'por_hora' || mode === 'mensal_partido';
    const set = <K extends keyof Fee>(key: K, value: Fee[K]) => onChange({ ...fee, [key]: value });

    return (
        <fieldset className="min-w-0 grid grid-cols-1 gap-3 sm:grid-cols-2">
            <legend className="mb-3 font-semibold">{text.fees}</legend>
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
            {(mode === 'fixo' || mode === 'hibrido' || rate) && (
                <DecimalField
                    label={
                        mode === 'por_hora'
                            ? text.hourlyRate
                            : mode === 'mensal_partido'
                              ? text.monthlyRate
                              : text.fixedAmount
                    }
                    value={fee.fixed_cents}
                    onChange={(value) => set('fixed_cents', value)}
                />
            )}
            {rate && (
                <Field label={mode === 'por_hora' ? text.hours : text.months}>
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
            )}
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
            {success && (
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
                    <label className="flex items-center gap-2 text-sm">
                        <input
                            type="checkbox"
                            checked={fee.success_in_money === true}
                            onChange={(e) => set('success_in_money', e.target.checked)}
                        />
                        {text.successMoney}
                    </label>
                    {mode === 'exito' && (area === 'familia' || !area) && (
                        <label className="flex items-center gap-2 text-sm">
                            <input
                                type="checkbox"
                                checked={fee.family_without_economic_content}
                                onChange={(e) => set('family_without_economic_content', e.target.checked)}
                            />
                            {text.noEconomicContent}
                        </label>
                    )}
                </>
            )}
            <label className="flex items-center gap-2 text-sm sm:col-span-2">
                <input type="checkbox" checked={fee.pro_bono} onChange={(e) => set('pro_bono', e.target.checked)} />
                {text.proBono}
            </label>
        </fieldset>
    );
}

type Reference = Pick<Terms, 'service_uf' | 'minimum_id'>;

export function ReferenceFields({
    value,
    options,
    onChange,
}: {
    value: Reference;
    options: PricingOptions;
    onChange: (reference: Reference) => void;
}) {
    const uf = value.service_uf ?? options.default_uf;
    const rows = options.minimums.filter((minimum) => minimum.uf === uf);
    const unavailable = value.minimum_id !== null && !rows.some((minimum) => minimum.id === value.minimum_id);
    return (
        <div className="min-w-0 grid grid-cols-1 gap-3 sm:grid-cols-2">
            <Field label={text.serviceUf}>
                <select
                    className={fieldClass}
                    value={value.service_uf ?? ''}
                    onChange={(e) =>
                        onChange({
                            service_uf: e.target.value || null,
                            minimum_id: null,
                        })
                    }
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
        </div>
    );
}

export function FeeResult({
    assessment,
    children,
}: {
    assessment: Assessment;
    children?: (finding: Finding) => ReactNode;
}) {
    const amounts = [
        [text.estimated, assessment.contractual_cents],
        [text.success, assessment.success_cents],
        [text.combined, assessment.combined_cents],
        [text.minimum, assessment.minimum_cents],
    ] as const;
    return (
        <>
            <dl className="grid gap-2 sm:grid-cols-2">
                {amounts.map(([label, amount]) =>
                    amount === null ? null : (
                        <div key={label} className="rounded-md bg-slate-100 p-3">
                            <dt className="text-sm text-slate-700">{label}</dt>
                            <dd className="text-lg font-semibold tabular-nums">{formatCurrencyBRL(amount)}</dd>
                        </div>
                    ),
                )}
            </dl>
            {assessment.findings.length ? (
                <ul className="space-y-2">
                    {assessment.findings.map((finding) => (
                        <li
                            key={finding.code}
                            className={
                                finding.severity === 'BLOCK'
                                    ? 'rounded-md border border-red-500 bg-red-50 p-3 text-red-950'
                                    : 'rounded-md border border-amber-600 bg-amber-50 p-3 text-amber-950'
                            }
                        >
                            <strong className="block text-sm">
                                {finding.severity === 'BLOCK' ? text.block : text.warn}
                            </strong>
                            <p className="text-sm">
                                {finding.message} <span className="whitespace-normal">({finding.citation})</span>
                            </p>
                            {children?.(finding)}
                        </li>
                    ))}
                </ul>
            ) : (
                <p className="text-sm text-slate-700">{text.noFindings}</p>
            )}
        </>
    );
}

export function LiveFees({
    opportunityId,
    fee,
    service_uf,
    minimum_id,
}: Reference & { opportunityId: number; fee: Fee }) {
    const request = JSON.stringify({ terms: { fee, service_uf, minimum_id } });
    const [result, setResult] = useState<{ request: string; assessment: Assessment | null }>();

    useEffect(() => {
        const controller = new AbortController();
        const timer = window.setTimeout(async () => {
            try {
                const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
                const response = await fetch(`${proposalPath(opportunityId)}/calculo`, {
                    method: 'POST',
                    headers: {
                        Accept: 'application/json',
                        'Content-Type': 'application/json',
                        'X-Requested-With': 'XMLHttpRequest',
                        'X-XSRF-TOKEN': decodeURIComponent(cookie?.slice('XSRF-TOKEN='.length) ?? ''),
                    },
                    body: request,
                    cache: 'no-store',
                    signal: controller.signal,
                });
                const assessment = response.ok ? ((await response.json()) as Assessment) : null;
                if (!controller.signal.aborted) setResult({ request, assessment });
            } catch {
                if (!controller.signal.aborted) setResult({ request, assessment: null });
            }
        }, 300);
        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [request, opportunityId]);

    return (
        <div aria-live="polite" className="space-y-3">
            {result?.request !== request ? (
                <p className="text-sm">{text.calculating}</p>
            ) : result.assessment ? (
                <FeeResult assessment={result.assessment} />
            ) : (
                <p className="text-sm text-red-800">{text.calculationFailed}</p>
            )}
        </div>
    );
}

export function ClauseFields({ terms, onChange }: { terms: Terms; onChange: (terms: Terms) => void }) {
    const clauses = [
        ['payment', text.payment],
        ['settlement', text.settlement],
        ['sucumbencia', text.sucumbencia],
        ['adjustment_termination', text.adjustment],
    ] as const;
    return (
        <fieldset className="min-w-0 grid grid-cols-1 gap-3 sm:grid-cols-2">
            <legend className="mb-3 font-semibold">{text.terms}</legend>
            <div className="sm:col-span-2">
                <Field label={text.object}>
                    <textarea
                        className={fieldClass}
                        maxLength={4000}
                        value={terms.object}
                        onChange={(e) => onChange({ ...terms, object: e.target.value })}
                    />
                </Field>
            </div>
            <Field label={text.scope}>
                <select
                    className={fieldClass}
                    value={terms.scope ?? ''}
                    onChange={(e) => onChange({ ...terms, scope: (e.target.value || null) as Terms['scope'] })}
                >
                    <option value="">{text.choose}</option>
                    <option value="all">{text.allInstances}</option>
                    <option value="specific">{text.specificInstance}</option>
                </select>
            </Field>
            {terms.scope === 'specific' && (
                <Field label={text.instance}>
                    <input
                        className={fieldClass}
                        maxLength={4000}
                        value={terms.instance}
                        onChange={(e) => onChange({ ...terms, instance: e.target.value })}
                    />
                </Field>
            )}
            <Field label={text.validity}>
                <input
                    className={fieldClass}
                    type="number"
                    min="1"
                    max="3650"
                    step="1"
                    value={terms.validity_days ?? ''}
                    onChange={(e) =>
                        onChange({
                            ...terms,
                            validity_days: e.target.value === '' ? null : Number(e.target.value),
                        })
                    }
                />
            </Field>
            {(
                [
                    ['expenses_included', text.expenses],
                    ['court_costs_included', text.courtCosts],
                ] as const
            ).map(([key, label]) => (
                <Field key={key} label={label}>
                    <select
                        className={fieldClass}
                        value={terms[key] === null ? '' : String(terms[key])}
                        onChange={(e) =>
                            onChange({
                                ...terms,
                                [key]: e.target.value === '' ? null : e.target.value === 'true',
                            })
                        }
                    >
                        <option value="">{text.choose}</option>
                        <option value="true">{text.yes}</option>
                        <option value="false">{text.no}</option>
                    </select>
                </Field>
            ))}
            {clauses.map(([key, label]) => (
                <Field key={key} label={label}>
                    <textarea
                        className={fieldClass}
                        rows={3}
                        maxLength={4000}
                        value={terms[key]}
                        onChange={(e) => onChange({ ...terms, [key]: e.target.value })}
                    />
                </Field>
            ))}
        </fieldset>
    );
}
