import { Head, usePage } from '@inertiajs/react';

import { FlashStatus } from '../../../../components/deadlines/surface';
import { CreateObligationForm } from '../../../../components/deadlines/vencimentos/CreateObligationForm';
import {
    exportHrefOf,
    ObligationFilterBar,
    useObligationFilters,
} from '../../../../components/deadlines/vencimentos/ObligationFilters';
import { ObligationGroup } from '../../../../components/deadlines/vencimentos/ObligationsTable';
import type {
    CaseOption,
    KindOption,
    Member,
    ObligationFilters,
    ObligationRow,
} from '../../../../components/deadlines/vencimentos/types';
import { buttonClasses, EmptyState, Notice } from '../../../../components/ui';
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
    if (grouped.length === 0) return <EmptyState title={t.empty}>{t.emptyHint}</EmptyState>;
    return grouped.map((section) => (
        <ObligationGroup key={section.group} group={section.group} items={section.items} members={members} />
    ));
}

function PageErrors() {
    const { errors } = usePage<{ errors?: Record<string, string> }>().props;
    if (!errors || Object.keys(errors).length === 0) return null;
    return (
        <Notice tone="danger" role="alert">
            {Object.values(errors).join(' ')}
        </Notice>
    );
}

export default function VencimentosIndex(props: Props) {
    const { firm, rows, total, truncated, kinds, members, cases, can_manage } = props;
    const filters = useObligationFilters(props.filters);
    return (
        <ErpLayout
            firmName={firm.name}
            title={t.title}
            description={t.intro}
            actions={
                <a href={exportHrefOf(filters)} className={buttonClasses('secondary')}>
                    {t.exportCsv}
                </a>
            }
        >
            <Head title={`${t.title} — ActaZ`} />
            <div className="space-y-6">
                <FlashStatus className="" />
                <PageErrors />
                <ObligationFilterBar filters={filters} kinds={kinds} members={members} cases={cases} />
                {can_manage && <CreateObligationForm kinds={kinds} members={members} cases={cases} />}
                {truncated && <Notice tone="warning">{t.truncated(rows.length, total)}</Notice>}
                <Groups rows={rows} members={members} />
            </div>
        </ErpLayout>
    );
}
