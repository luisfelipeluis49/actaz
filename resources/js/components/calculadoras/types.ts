export interface CorrectionStep {
    year: number;
    month: number;
    rate_ppm: number;
    before: number;
    after: number;
}

export interface CorrectionData {
    principal: number;
    start: string;
    end: string;
    steps: CorrectionStep[];
    corrected: number;
    correction: number;
    days: number;
    interest_mode: 'simple' | 'compound';
    interest_rate_ppm: number;
    interest: number;
    total: number;
}

export interface SeveranceItem {
    key: string;
    quantity: number;
    unit: string;
    amount: number;
}

export interface SeveranceData {
    salary: number;
    admission: string;
    dismissal: string;
    projected_end: string;
    full_years: number;
    notice_days: number;
    thirteenth_months: number;
    vacation_period_start: string;
    vacation_months: number;
    fgts_balance: number;
    items: SeveranceItem[];
    total: number;
}

export interface FeeData {
    base: number;
    percent_ppm: number;
    fee: number;
}

export interface InstallmentRow {
    number: number;
    instalment: number;
    interest: number;
    amortization: number;
    balance: number;
}

export interface InstallmentData {
    principal: number;
    months: number;
    rate_ppm: number;
    system: 'price' | 'sac';
    rows: InstallmentRow[];
    total_paid: number;
    total_interest: number;
}

export type CalcResult =
    | { kind: 'correction'; data: CorrectionData }
    | { kind: 'severance'; data: SeveranceData }
    | { kind: 'fee'; data: FeeData }
    | { kind: 'installments'; data: InstallmentData };

export const PAGE = '/erp/juridico/calculadoras';

export const percentLabel = (ppm: number) =>
    `${(ppm / 10_000)
        .toFixed(4)
        .replace(/\.?0+$/, '')
        .replace('.', ',')}%`;

export const monthLabel = (year: number, month: number) => `${String(month).padStart(2, '0')}/${year}`;
