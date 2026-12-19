import { Head, usePage } from '@inertiajs/react';

import { FlashStatus } from '../../../../components/deadlines/surface';
import { CreateObligationForm } from '../../../../components/deadlines/vencimentos/CreateObligationForm';
import { ObligationFilterBar } from '../../../../components/deadlines/vencimentos/ObligationFilters';
import { ObligationGroup } from '../../../../components/deadlines/vencimentos/ObligationsTable';
import type {
    CaseOption,
    KindOption,
    Member,
    ObligationFilters,
    ObligationRow,
} from '../../../../components/deadlines/vencimentos/types';
import { vencimentosStrings as t } from '../../../../i18n/vencimentos';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    rows: ObligationRow[];
    total: number;
    truncated: boolean;
    filters: ObligationFilters;
    kinds: KindOption[];
    members: Member[];
    cases: CaseOption[];
    can_manage: boolean;
    today: string;
}

const GROUP_ORDER: ObligationRow['group'][] = ['overdue', 'week', 'thirty', 'later', 'closed'];

function Groups({ rows, members }: { rows: ObligationRow[]; members: Member[] }) {
    const grouped = GROUP_ORDER.map((group) => ({ group, items: rows.filter((row) => row.group === group) })).filter(
        (section) => section.items.length > 0,
    );
    if (grouped.length === 0) {
        return (
            <p className="rounded-card border border-border bg-surface p-6 text-center text-sm text-foreground-muted">
                {t.empty}
            </p>
        );
    }
    return grouped.map((section) => (
        <ObligationGroup key={section.group} group={section.group} items={section.items} members={members} />
    ));
}

export default function VencimentosIndex({
    firm,
    rows,
    total,
    truncated,
    filters,
    kinds,
    members,
    cases,
    can_manage,
}: Props) {
    const { errors } = usePage<{ errors?: Record<string, string> }>().props;
    return (
        <ErpLayout firmName={firm.name} title={t.title}>
            <Head title={`${t.title} — ActaZ`} />
            <FlashStatus />
            <ObligationFilterBar filters={filters} kinds={kinds} members={members} cases={cases} />

            {can_manage && <CreateObligationForm kinds={kinds} members={members} cases={cases} />}

            {truncated && <p className="mb-3 text-sm text-warning">{t.truncated(rows.length, total)}</p>}

            <Groups rows={rows} members={members} />
            {errors && Object.keys(errors).length > 0 && (
                <p role="alert" className="mb-3 text-sm font-medium text-danger">
                    {Object.values(errors).join(' ')}
                </p>
            )}
        </ErpLayout>
    );
}
