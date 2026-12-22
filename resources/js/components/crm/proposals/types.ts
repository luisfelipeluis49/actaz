import type { feeModes, proposalStatuses } from '../../../i18n/proposals';

export const proposalPath = (id: number) => `/erp/crm/oportunidades/${id}/propostas`;
export const templatePath = '/erp/crm/propostas/modelos';
export const minimumPath = '/erp/crm/propostas/tabela-seccional';

export type FeeMode = keyof typeof feeModes;

export interface Fee {
    mode: FeeMode | null;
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

/** Where the minimum fee of the service comes from. */
export type Reference = Pick<Terms, 'service_uf' | 'minimum_id'>;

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

/** Versions of one proposal share the number of the first. */
export const numberOf = ({ id, series_id }: Pick<Version, 'id' | 'series_id'>) => series_id ?? id;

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
