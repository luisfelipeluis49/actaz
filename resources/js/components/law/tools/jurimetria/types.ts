import { jurimetriaText as t } from '../../../../i18n/jurimetria';

export const JURIMETRIA_PATH = '/erp/juridico/jurimetria';

export interface Summary {
    n: number;
    merits: number;
    successes: number;
    settlements: number;
    success_bp: number | null;
    success_low_bp: number | null;
    success_high_bp: number | null;
    settlement_bp: number | null;
    average_days: number | null;
}

export interface Group extends Summary {
    key: string;
    label: string;
}

export interface Estimate {
    basis: 'area_court_polo' | 'area_polo' | 'area_court' | 'area';
    sample: number;
    success_bp: number;
    low_bp: number;
    high_bp: number;
    settlement_bp: number;
    similar: number;
}

export interface JurimetriaFilters {
    de: string;
    ate: string;
    responsavel: number | null;
    polo: string | null;
    processo: number | null;
}

export interface OpenCase {
    id: number;
    title: string;
    practice_area: string | null;
    court: string | null;
    client_polo: string | null;
}

export const integer = new Intl.NumberFormat('pt-BR');
export const percent = new Intl.NumberFormat('pt-BR', {
    style: 'percent',
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
});

export function pct(bp: number | null): string {
    return bp === null ? t.empty : percent.format(bp / 10000);
}

export function days(value: number | null): string {
    return value === null ? t.empty : `${integer.format(value)} ${t.days}`;
}

export function interval(low: number | null, high: number | null): string {
    return low === null || high === null ? t.empty : `${pct(low)} a ${pct(high)}`;
}
