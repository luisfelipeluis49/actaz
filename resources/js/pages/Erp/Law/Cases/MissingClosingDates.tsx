import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import {
    Button,
    EmptyState,
    Input,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
    useConfirm,
} from '@/components/ui';

import { LeadLink } from '../../../../components/deadlines/surface';
import CaseStatusBadge from '../../../../components/erp/CaseStatusBadge';
import Pagination, { type PaginatorLink } from '../../../../components/erp/Pagination';
import FlashStatus from '../../../../components/law/cases/FlashStatus';
import { textLinkClass } from '../../../../components/law/cases/links';
import { closingDateText as text } from '../../../../i18n/case-access';
import ErpLayout from '../../../../layouts/ErpLayout';

interface UndatedCase {
    id: number;
    title: string;
    case_number: string | null;
    status: string;
    client_name: string | null;
    opened_on: string | null;
    ended_here_on: string | null;
}

interface Props {
    firm: { id: number; name: string };
    cases: { data: UndatedCase[]; links: PaginatorLink[] };
    today: string;
}

/** The same day five years earlier, as `yyyy-MM-dd`. */
const fiveYearsBefore = (day: string) => `${Number(day.slice(0, 4)) - 5}${day.slice(4)}`;

/** Saves the date. A day more than 5 years ago ends the retention at once, so that asks first. */
function useClosingDate(row: UndatedCase, today: string) {
    const confirm = useConfirm();
    const form = useForm({ closed_on: row.ended_here_on ?? '' });
    const submit = async (event: FormEvent) => {
        event.preventDefault();
        const { closed_on: day } = form.data;
        const question = {
            title: text.oldTitle,
            description: text.oldHint,
            confirmLabel: text.oldConfirm,
            tone: 'danger' as const,
        };
        if (day !== '' && day < fiveYearsBefore(today) && !(await confirm(question))) return;
        form.put(`/erp/juridico/cases/${row.id}/encerramento`, { preserveScroll: true });
    };
    return { form, submit };
}

function DateForm({ row, today }: { row: UndatedCase; today: string }) {
    const { form, submit } = useClosingDate(row, today);
    const error = form.errors.closed_on;
    const errorId = `closing-date-${row.id}-error`;
    const label = text.saveFor(row.title);
    return (
        <form onSubmit={submit} noValidate>
            <div className="flex items-center gap-2">
                <Input
                    type="date"
                    aria-label={text.dateFor(row.title)}
                    aria-invalid={Boolean(error) || undefined}
                    aria-describedby={error ? errorId : undefined}
                    max={today}
                    min={row.opened_on ?? undefined}
                    value={form.data.closed_on}
                    onChange={(event) => form.setData('closed_on', event.target.value)}
                    className="w-40"
                />
                <Button type="submit" size="sm" variant="secondary" aria-label={label} disabled={form.processing}>
                    {text.save}
                </Button>
            </div>
            {error && (
                <p id={errorId} role="alert" className="mt-1.5 text-sm font-medium text-danger">
                    {error}
                </p>
            )}
        </form>
    );
}

function UndatedTable({ rows, today }: { rows: UndatedCase[]; today: string }) {
    return (
        <Table caption={text.pageTitle} captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>{text.column.case}</TableHeaderCell>
                    <TableHeaderCell>{text.column.client}</TableHeaderCell>
                    <TableHeaderCell>{text.column.status}</TableHeaderCell>
                    <TableHeaderCell>{text.column.date}</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {rows.map((row) => (
                    <TableRow key={row.id}>
                        <TableCell>
                            <Link href={`/erp/juridico/cases/${row.id}`} className={textLinkClass}>
                                {row.title}
                            </Link>
                            {row.case_number && (
                                <p className="mt-0.5 font-mono text-xs text-foreground-muted">{row.case_number}</p>
                            )}
                        </TableCell>
                        <TableCell>{row.client_name ?? '—'}</TableCell>
                        <TableCell>
                            <CaseStatusBadge status={row.status} />
                        </TableCell>
                        <TableCell>
                            <DateForm row={row} today={today} />
                        </TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

/** Closed cases without a closing date, to be corrected one by one (#519). */
export default function MissingClosingDates({ firm, cases, today }: Props) {
    return (
        <ErpLayout
            firmName={firm.name}
            title={text.pageTitle}
            lead={<LeadLink href="/erp/juridico/processos">{text.back}</LeadLink>}
            description={<p className="max-w-[75ch]">{text.pageHint}</p>}
        >
            <Head title={`${text.pageTitle} — ActaZ`} />
            <div className="space-y-6">
                <FlashStatus />
                {cases.data.length === 0 ? (
                    <EmptyState title={text.none}>{text.noneHint}</EmptyState>
                ) : (
                    <UndatedTable rows={cases.data} today={today} />
                )}
                <Pagination links={cases.links} />
            </div>
        </ErpLayout>
    );
}
