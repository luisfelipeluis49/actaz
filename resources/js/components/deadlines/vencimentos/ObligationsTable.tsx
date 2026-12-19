import { router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { formatDueDateBR, vencimentosStrings as t } from '../../../i18n/vencimentos';
import { Button, Select, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../../ui';
import { RowActions } from './RowActions';
import type { Member, ObligationRow } from './types';

function ReassignForm({ row, members }: { row: ObligationRow; members: Member[] }) {
    const [responsible, setResponsible] = useState(row.responsible_user_id ? String(row.responsible_user_id) : '');
    const submit = (event: FormEvent) => {
        event.preventDefault();
        router.post(
            `/erp/juridico/vencimentos/${row.id}/responsavel`,
            { revision: String(row.revision), responsible_user_id: responsible },
            { preserveScroll: true },
        );
    };
    return (
        <form className="mt-2 flex flex-wrap items-end gap-2" onSubmit={submit}>
            <label className="flex flex-col gap-1 text-xs text-foreground">
                {t.actions.newResponsible}
                <Select
                    value={responsible}
                    onChange={(e) => setResponsible(e.target.value)}
                    options={members.map((member) => ({ value: String(member.id), label: member.name }))}
                />
            </label>
            <Button type="submit" size="sm" variant="secondary">
                {t.actions.reassign}
            </Button>
        </form>
    );
}

function ItemCell({ row }: { row: ObligationRow }) {
    return (
        <TableCell>
            <span className="block font-medium">{row.title}</span>
            <span className="block text-xs text-foreground-muted">{row.kind_label}</span>
            {row.case_label && <span className="block text-xs text-foreground-muted">{row.case_label}</span>}
            {row.notes && <span className="mt-1 block text-xs text-foreground-muted">{row.notes}</span>}
        </TableCell>
    );
}

function DueCell({ row }: { row: ObligationRow }) {
    return (
        <TableCell className="whitespace-nowrap tabular-nums">
            {formatDueDateBR(row.due_on)}
            {row.status === 'aberta' && (
                <span className="block text-xs text-foreground-muted">{t.daysText(row.days_until)}</span>
            )}
            {row.snoozed_until && (
                <span className="block text-xs text-warning">{t.snoozedUntil(formatDueDateBR(row.snoozed_until))}</span>
            )}
        </TableCell>
    );
}

function ObligationRowView({ row, members }: { row: ObligationRow; members: Member[] }) {
    return (
        <TableRow id={`obligation-${row.id}`}>
            <ItemCell row={row} />
            <DueCell row={row} />
            <TableCell>
                {row.responsible_name ?? <span className="text-warning">{t.noResponsibleBadge}</span>}
            </TableCell>
            <TableCell>{t.statusLabel[row.status] ?? row.status}</TableCell>
            <TableCell>
                {row.can_act && <RowActions row={row} />}
                {row.can_reassign && <ReassignForm row={row} members={members} />}
            </TableCell>
        </TableRow>
    );
}

/** One due-date group (overdue, this week, …) as a solid table. */
export function ObligationGroup({
    group,
    items,
    members,
}: {
    group: ObligationRow['group'];
    items: ObligationRow[];
    members: Member[];
}) {
    return (
        <section aria-labelledby={`group-${group}`} className="mb-6">
            <h2 id={`group-${group}`} className="mb-2 text-sm font-semibold text-foreground">
                {t.groups[group]} ({items.length})
            </h2>
            <Table caption={t.groups[group]} captionHidden>
                <TableHead>
                    <tr>
                        <TableHeaderCell>{t.columns.item}</TableHeaderCell>
                        <TableHeaderCell>{t.columns.due}</TableHeaderCell>
                        <TableHeaderCell>{t.columns.responsible}</TableHeaderCell>
                        <TableHeaderCell>{t.columns.status}</TableHeaderCell>
                        <TableHeaderCell>
                            <span className="sr-only">{t.columns.actions}</span>
                        </TableHeaderCell>
                    </tr>
                </TableHead>
                <TableBody>
                    {items.map((row) => (
                        <ObligationRowView key={row.id} row={row} members={members} />
                    ))}
                </TableBody>
            </Table>
        </section>
    );
}
