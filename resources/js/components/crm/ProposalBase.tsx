/** Proposal types, shared classes and base fields (#209 split of ProposalFields). */
import type { ReactNode } from 'react';
import { type feeModes, proposalText as text, type proposalStatuses } from '../../i18n/proposals';
import { buttonClasses } from '../ui';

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

export const fieldClass =
    'ax-focus-ring min-w-0 w-full rounded-control border border-border-strong bg-surface px-3 py-2 text-foreground placeholder:text-foreground-muted disabled:bg-surface-subtle aria-invalid:border-danger';
export const buttonClass = buttonClasses('secondary');
export const primaryClass = buttonClasses('primary');
export const linkClass = 'ax-focus-ring rounded-sm font-medium text-foreground underline underline-offset-2';
export const panelClass =
    'min-w-0 space-y-4 rounded-card border border-border bg-surface p-4 text-foreground shadow-elev-1 sm:p-5';

export function Field({ label, children }: { label: string; children: ReactNode }) {
    return (
        <label className="grid min-w-0 content-start gap-1 text-sm font-medium text-foreground">
            {label}
            {children}
        </label>
    );
}

export function Errors({ errors }: { errors: Record<string, string | string[] | undefined> }) {
    const messages = Object.values(errors).flat().filter(Boolean);
    return messages.length ? (
        <ul role="alert" className="list-disc space-y-1 pl-5 text-sm font-medium text-danger">
            {messages.map((message, index) => (
                <li key={index}>{message}</li>
            ))}
        </ul>
    ) : null;
}

export function inputDecimal(cents: number | null) {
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
