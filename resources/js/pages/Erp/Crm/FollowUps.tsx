import { Head, Link, router } from '@inertiajs/react';
import { type FormEvent, useEffect, useState } from 'react';
import { CrmField, crmButton, crmField } from '../../../components/crm/Fields';
import { focusFirst } from '../../../components/crm/focus';
import {
    firstActionId,
    type FollowUp,
    FollowUpActions,
    FollowUpStatus,
    useFollowUpNotice,
} from '../../../components/crm/FollowUps';
import Pagination, { type PaginatorLink } from '../../../components/erp/Pagination';
import { formatIsoDateBR } from '../../../i18n/cases';
import { followUpResponsibleFilters, followUpStatusFilters, followUpText as text } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { name: string };
    follow_ups: { data: FollowUp[]; links: PaginatorLink[]; total: number };
    filters: { status: string; responsible: string };
    view_all: boolean;
    members: { id: number; name: string }[];
}

const resultsId = 'follow-up-results';

export default function FollowUps({ firm, follow_ups, filters, view_all, members }: Props) {
    const { region, notify } = useFollowUpNotice();
    const [nextIndex, setNextIndex] = useState<number | null>(null);

    useEffect(() => {
        if (nextIndex === null) return;
        const nextActions = follow_ups.data
            .slice(nextIndex)
            .filter((row) => row.can_handle)
            .map((row) => firstActionId(row.id));
        focusFirst([...nextActions, resultsId]);
        setNextIndex(null);
    }, [follow_ups.data, nextIndex]);

    function applyFilters(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        router.get(
            '/erp/crm/follow-ups',
            Object.fromEntries(new FormData(event.currentTarget)) as Record<string, string>,
        );
    }

    return (
        <ErpLayout firmName={firm.name} title={text.title}>
            <Head title={text.title} />
            <div className="space-y-4">
                <div className="space-y-2 text-sm text-slate-700">
                    <p>{text.intro}</p>
                    <p>{text.guidance}</p>
                </div>
                <form
                    onSubmit={applyFilters}
                    aria-label={text.filters}
                    className="grid items-end gap-3 rounded-lg border border-slate-200 bg-white p-4 sm:grid-cols-[1fr_1fr_auto]"
                >
                    <CrmField id="status" label={text.statusFilter}>
                        <select id="status" name="status" defaultValue={filters.status} className={crmField}>
                            {Object.entries(followUpStatusFilters).map(([value, label]) => (
                                <option key={value} value={value}>
                                    {label}
                                </option>
                            ))}
                        </select>
                    </CrmField>
                    {view_all ? (
                        <CrmField id="responsible" label={text.responsibleFilter}>
                            <select
                                id="responsible"
                                name="responsible"
                                defaultValue={filters.responsible}
                                className={crmField}
                            >
                                {Object.entries(followUpResponsibleFilters).map(([value, label]) => (
                                    <option key={value} value={value}>
                                        {label}
                                    </option>
                                ))}
                                {members.map(({ id, name }) => (
                                    <option key={id} value={String(id)}>
                                        {name}
                                    </option>
                                ))}
                            </select>
                        </CrmField>
                    ) : (
                        <div />
                    )}
                    <button type="submit" className={crmButton}>
                        {text.filter}
                    </button>
                </form>
                <h2 id={resultsId} tabIndex={-1} className="font-semibold focus-visible:outline-2">
                    {text.results}
                </h2>
                {region}
                {follow_ups.data.length === 0 ? (
                    <p className="rounded-lg border border-slate-200 bg-white p-4 text-sm text-slate-700">
                        {view_all ? text.none : text.noneForUser}
                    </p>
                ) : (
                    <div
                        className="max-w-full overflow-x-auto rounded-lg border border-slate-200 bg-white focus-visible:outline-2"
                        role="region"
                        aria-labelledby={resultsId}
                        tabIndex={0}
                    >
                        <table className="w-full text-left text-sm">
                            <caption className="sr-only">{text.title}</caption>
                            <thead className="border-b border-slate-200 bg-slate-100">
                                <tr>
                                    {[
                                        text.dueOn,
                                        text.contact,
                                        text.opportunity,
                                        text.responsible,
                                        text.status,
                                        text.actions,
                                    ].map((heading) => (
                                        <th key={heading} scope="col" className="px-4 py-3">
                                            {heading}
                                        </th>
                                    ))}
                                </tr>
                            </thead>
                            <tbody className="divide-y divide-slate-200">
                                {follow_ups.data.map((followUp, index) => (
                                    <tr key={followUp.id} className="align-top">
                                        <td className="px-4 py-3 whitespace-nowrap">
                                            {formatIsoDateBR(followUp.due_on)}
                                            <span className="block text-slate-700">
                                                {text.sequence(followUp.sequence)}
                                            </span>
                                        </td>
                                        <th scope="row" className="px-4 py-3 font-medium">
                                            <Link
                                                className="underline underline-offset-2"
                                                href={`/erp/crm/contacts/${followUp.contact_id}`}
                                            >
                                                {followUp.contact_name}
                                            </Link>
                                        </th>
                                        <td className="px-4 py-3">{followUp.opportunity_title}</td>
                                        <td className="px-4 py-3">
                                            {followUp.responsible_name ?? text.administrators}
                                        </td>
                                        <td className="px-4 py-3">
                                            <FollowUpStatus followUp={followUp} />
                                        </td>
                                        <td className="px-4 py-3">
                                            <FollowUpActions
                                                followUp={followUp}
                                                label={`${text.sequence(followUp.sequence)}, ${followUp.contact_name}`}
                                                onDone={notify}
                                                onRemoved={(message) => {
                                                    setNextIndex(index);
                                                    notify(message);
                                                }}
                                            />
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
                <Pagination links={follow_ups.links} />
            </div>
        </ErpLayout>
    );
}
