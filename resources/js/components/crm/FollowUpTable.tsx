import { Link, router } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { followUpResponsibleFilters, followUpStatusFilters, followUpText as text } from '../../i18n/crm';
import { formatIsoDateBR } from '../../i18n/cases';
import { Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../ui';
import { CrmField, crmButton, crmField } from './Fields';
import { type FollowUp, FollowUpActions, FollowUpStatus } from './FollowUps';

type Filters = { status: string; responsible: string };
type Members = { id: number; name: string }[];

function applyFilters(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    router.get('/erp/crm/follow-ups', Object.fromEntries(new FormData(event.currentTarget)) as Record<string, string>);
}

function ResponsibleFilter({ filters, members }: { filters: Filters; members: Members }) {
    return (
        <CrmField id="responsible" label={text.responsibleFilter}>
            <select id="responsible" name="responsible" defaultValue={filters.responsible} className={crmField}>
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
    );
}

export function FollowUpFilters({
    filters,
    viewAll,
    members,
}: {
    filters: Filters;
    viewAll: boolean;
    members: Members;
}) {
    return (
        <form
            onSubmit={applyFilters}
            aria-label={text.filters}
            className="grid items-end gap-3 rounded-card border border-border bg-surface p-4 shadow-elev-1 sm:grid-cols-[1fr_1fr_auto]"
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
            {viewAll ? <ResponsibleFilter filters={filters} members={members} /> : <div />}
            <button type="submit" className={crmButton}>
                {text.filter}
            </button>
        </form>
    );
}

type RowProps = {
    followUp: FollowUp;
    notify: (message: string, error?: boolean) => void;
    onRemoved: (message: string) => void;
};

function FollowUpRow({ followUp, notify, onRemoved }: RowProps) {
    return (
        <TableRow>
            <TableCell className="whitespace-nowrap tabular-nums">
                {formatIsoDateBR(followUp.due_on)}
                <span className="block text-foreground-muted">{text.sequence(followUp.sequence)}</span>
            </TableCell>
            <th scope="row" className="px-4 py-3 text-left align-top font-medium">
                <Link
                    className="ax-focus-ring rounded-sm text-foreground underline underline-offset-2"
                    href={`/erp/crm/contacts/${followUp.contact_id}`}
                >
                    {followUp.contact_name}
                </Link>
            </th>
            <TableCell>{followUp.opportunity_title}</TableCell>
            <TableCell>{followUp.responsible_name ?? text.administrators}</TableCell>
            <TableCell>
                <FollowUpStatus followUp={followUp} />
            </TableCell>
            <TableCell>
                <FollowUpActions
                    followUp={followUp}
                    label={`${text.sequence(followUp.sequence)}, ${followUp.contact_name}`}
                    onDone={notify}
                    onRemoved={onRemoved}
                />
            </TableCell>
        </TableRow>
    );
}

const headings = [text.dueOn, text.contact, text.opportunity, text.responsible, text.status, text.actions];

type TableProps = {
    rows: FollowUp[];
    notify: RowProps['notify'];
    /** Called with the row index when an action removes the row from this filtered list. */
    onRemoved: (index: number, message: string) => void;
};

/** Follow-up worklist. Solid table; the actions keep focus moving down the list as rows disappear. */
export function FollowUpTable({ rows, notify, onRemoved }: TableProps) {
    return (
        <Table caption={text.title} captionHidden>
            <TableHead>
                <tr>
                    {headings.map((heading) => (
                        <TableHeaderCell key={heading}>{heading}</TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {rows.map((followUp, index) => (
                    <FollowUpRow
                        key={followUp.id}
                        followUp={followUp}
                        notify={notify}
                        onRemoved={(message) => onRemoved(index, message)}
                    />
                ))}
            </TableBody>
        </Table>
    );
}
