import type { CaseOption } from './hours';

/** What a group of people charges by the hour: "Sócio", "Associado sênior". Its code never changes. */
export type Band = { id: number; code: string; name: string };
export type Member = { id: number; name: string; default_hourly_rate_cents: string | null; rate_band_id: number };
export type RatesPage = { firm: { name: string }; bands: Band[]; members: Member[]; cases: CaseOption[] };

export const RATES_URL = '/erp/horas/tarifas';
export const billingAddress = (caseId: number) => `/erp/horas/processos/${caseId}/configuracao`;

export const withoutRate = ({ default_hourly_rate_cents: cents }: Member) => !cents;
