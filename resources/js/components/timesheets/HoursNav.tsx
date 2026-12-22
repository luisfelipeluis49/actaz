import { useEffect } from 'react';

import { useFinanceAccess } from '../finance/part-b/permissions';
import { SegmentedLinks } from '../ui';
import { type CaseOption, HOURS_URL } from './hours';
import { lastReported, rememberCases } from './report-case';

export type HoursPart = 'mine' | 'approvals' | 'rates' | 'report';

type HoursNavProps = {
    current: HoursPart;
    /** Cases the page can name, the likeliest one for a report first. */
    cases: CaseOption[];
    /** The case on screen, when the page is about one. */
    caseId?: number;
};

export const reportAddress = (caseId: number) => `${HOURS_URL}/relatorio?case_id=${caseId}`;

/** The parts of the hours module. Rates and the report are for administrators. */
export function HoursNav({ current, cases, caseId }: HoursNavProps) {
    const { isAdministrator } = useFinanceAccess();
    useEffect(() => rememberCases(cases), [cases]);
    const reported = caseId ?? lastReported() ?? cases[0]?.id;
    const parts = [
        { part: 'mine', label: 'Minhas horas', href: HOURS_URL },
        { part: 'approvals', label: 'Aprovações', href: `${HOURS_URL}/aprovacoes` },
        isAdministrator && { part: 'rates', label: 'Tarifas', href: `${HOURS_URL}/tarifas` },
        isAdministrator &&
            reported !== undefined && { part: 'report', label: 'Relatório', href: reportAddress(reported) },
    ].filter((item) => item !== false);
    return (
        <SegmentedLinks
            name="hours"
            label="Partes do controle de horas"
            className="print:hidden"
            items={parts.map(({ part, ...item }) => ({ ...item, current: part === current }))}
        />
    );
}
