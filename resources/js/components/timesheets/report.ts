export type ReportLine = {
    date: string;
    description: string;
    minutes: number;
    billable: boolean;
    band: string;
    member_name: string | null;
    rate_cents: string | null;
    amount_cents: string | null;
};
export type Subtotal = { band: string; hours: string; rate_cents: string; amount_cents: string };
export type HoursReport = {
    lines: ReportLine[];
    subtotals: Subtotal[];
    total_hours: string;
    billable_hours: string;
    non_billable_hours: string;
    total_amount_cents: string;
    /** The case keeps people and rates from the client. */
    masked: boolean;
    /** Masked, but with more than one rate: the client has to see what each band comes to. */
    warning: boolean;
};
export type ReportPage = {
    firm: { name: string };
    case_id: number;
    report_title: string;
    report: HoursReport;
    from: string;
    until: string;
};

export const REPORT_URL = '/erp/horas/relatorio';

/** The server writes hours as "10:30". */
export const hoursText = (text: string) => text.replace(':', 'h');

/** What the server puts in place of a date nobody chose. */
const OPEN_START = '1900-01-01';
const OPEN_END = '2999-12-31';

export const chosenPeriod = ({ from, until }: Pick<ReportPage, 'from' | 'until'>) => ({
    from: from === OPEN_START ? '' : from,
    until: until === OPEN_END ? '' : until,
});
