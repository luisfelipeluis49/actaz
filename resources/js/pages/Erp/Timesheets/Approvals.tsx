import { Head } from '@inertiajs/react';
import { useMemo } from 'react';

import { useLocalFilters } from '../../../components/finance/part-b/forms/useLocalFilters';
import { CheckIcon } from '../../../components/finance/part-b/icons';
import {
    activityCount,
    ApprovalFilterBar,
    ApprovalsTable,
    matchesApproval,
} from '../../../components/timesheets/ApprovalsTable';
import { duration, type TimeEntry, totalMinutes } from '../../../components/timesheets/hours';
import { HoursNav } from '../../../components/timesheets/HoursNav';
import { Button, EmptyState } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

/** "6 atividades esperam aprovação, 9h15 ao todo". */
function approvalSummary(entries: TimeEntry[]): string {
    if (entries.length === 0) return 'Nada espera aprovação';
    const verb = entries.length === 1 ? 'espera' : 'esperam';
    return `${activityCount(entries.length)} ${verb} aprovação, ${duration(totalMinutes(entries))} ao todo`;
}

function Waiting({ entries }: { entries: TimeEntry[] }) {
    const filters = useLocalFilters({ person: '', case: '' });
    const shown = entries.filter((entry) => matchesApproval(entry, filters));
    const clear = (
        <Button variant="secondary" onClick={filters.clear}>
            Limpar filtros
        </Button>
    );
    return (
        <>
            <ApprovalFilterBar filters={filters} entries={entries} shown={shown} />
            {shown.length > 0 ? (
                <ApprovalsTable entries={shown} />
            ) : (
                <EmptyState icon={<CheckIcon />} title="Nada espera aprovação com estes filtros" action={clear} />
            )}
        </>
    );
}

export default function TimesheetsApprovals({ firm, entries }: { firm: { name: string }; entries: TimeEntry[] }) {
    const cases = useMemo(() => entries.map(({ legal_case_id: id, case_title: title }) => ({ id, title })), [entries]);
    return (
        <ErpLayout firmName={firm.name} title="Aprovação de horas" description={approvalSummary(entries)}>
            <Head title="Aprovação de horas · ActaZ" />
            <div className="space-y-6">
                <HoursNav current="approvals" cases={cases} />
                {entries.length > 0 ? (
                    <Waiting entries={entries} />
                ) : (
                    <EmptyState icon={<CheckIcon />} title="Nada espera aprovação">
                        As horas que a equipe enviar aparecem aqui.
                    </EmptyState>
                )}
            </div>
        </ErpLayout>
    );
}
