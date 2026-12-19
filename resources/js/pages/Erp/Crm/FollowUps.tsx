import { Head } from '@inertiajs/react';
import { useEffect, useState } from 'react';
import { focusFirst } from '../../../components/crm/focus';
import { FollowUpFilters, FollowUpTable } from '../../../components/crm/FollowUpTable';
import { firstActionId, type FollowUp, useFollowUpNotice } from '../../../components/crm/FollowUps';
import Pagination, { type PaginatorLink } from '../../../components/erp/Pagination';
import { followUpText as text } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { name: string };
    follow_ups: { data: FollowUp[]; links: PaginatorLink[]; total: number };
    filters: { status: string; responsible: string };
    view_all: boolean;
    members: { id: number; name: string }[];
}

const resultsId = 'follow-up-results';

// After a row leaves the list, focus the next actionable row (or the results heading).
function useNextRowFocus(rows: FollowUp[]) {
    const [nextIndex, setNextIndex] = useState<number | null>(null);
    useEffect(() => {
        if (nextIndex === null) return;
        const nextActions = rows
            .slice(nextIndex)
            .filter((row) => row.can_handle)
            .map((row) => firstActionId(row.id));
        focusFirst([...nextActions, resultsId]);
        setNextIndex(null);
    }, [rows, nextIndex]);
    return setNextIndex;
}

export default function FollowUps({ firm, follow_ups, filters, view_all, members }: Props) {
    const { region, notify } = useFollowUpNotice();
    const setNextIndex = useNextRowFocus(follow_ups.data);

    return (
        <ErpLayout firmName={firm.name} title={text.title}>
            <Head title={text.title} />
            <div className="space-y-4">
                <div className="space-y-2 text-sm text-foreground-muted">
                    <p>{text.intro}</p>
                    <p>{text.guidance}</p>
                </div>
                <FollowUpFilters filters={filters} viewAll={view_all} members={members} />
                <h2
                    id={resultsId}
                    tabIndex={-1}
                    className="ax-focus-ring rounded-sm font-serif text-xl text-foreground"
                >
                    {text.results}
                </h2>
                {region}
                {follow_ups.data.length === 0 ? (
                    <p className="rounded-card border border-border bg-surface p-4 text-sm text-foreground-muted">
                        {view_all ? text.none : text.noneForUser}
                    </p>
                ) : (
                    <FollowUpTable
                        rows={follow_ups.data}
                        notify={notify}
                        onRemoved={(index, message) => {
                            setNextIndex(index);
                            notify(message);
                        }}
                    />
                )}
                <Pagination links={follow_ups.links} />
            </div>
        </ErpLayout>
    );
}
