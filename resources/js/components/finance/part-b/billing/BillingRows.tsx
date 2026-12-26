import { Link } from '@inertiajs/react';

import { caseBillingText as text } from '../../../../i18n/caseBilling';
import { cn, TableCell, TableRow } from '../../../ui';
import { LockIcon } from '../../../ui/RecordResults';
import { CaseReference } from '../CaseReference';
import { money } from '../money';
import { FLEXIBLE, NameCell } from '../NameCell';
import { Amount } from './cells';
import { caseTitlesHref, expensesHref, hoursOf, INVOICING_URL, receivablesHref, feesText } from './figures';
import type { Amounts, Line, Listing } from './types';

/** The case keeps a readable width when the table scrolls on a narrow screen. */
export const NAME_WIDTH = 'min-w-44 sm:min-w-56 w-full';
const LINK = 'ax-focus-ring rounded-control underline decoration-border-strong underline-offset-4';

type Shared = { canManage: boolean; canLog: boolean };

function TermsCell({ line, canManage }: { line: Line; canManage: boolean }) {
    const href = `/erp/juridico/cases/${line.case_id}/honorarios`;
    if (line.terms.length === 0 && !canManage) {
        return <TableCell className="text-right text-foreground-muted">{text.nothing}</TableCell>;
    }
    if (line.terms.length === 0) {
        return (
            <TableCell className="text-right whitespace-nowrap">
                <Link
                    href={href}
                    aria-label={text.registerTerms(line.title)}
                    className={`${LINK} text-foreground-muted`}
                >
                    {text.noTerms}
                </Link>
            </TableCell>
        );
    }
    const { main, notes, spoken } = feesText(line.terms);
    return (
        <TableCell className="text-right whitespace-nowrap tabular-nums">
            <Link href={href} aria-label={text.figureOf(text.columns.terms, line.title, spoken)} className={LINK}>
                {main}
            </Link>
            {notes.map((note, index) => (
                <p key={index} className="mt-0.5 text-xs text-foreground-muted">
                    {note}
                </p>
            ))}
        </TableCell>
    );
}

/** Approved hours waiting for an invoice: the amount, with the time under it. */
function HoursCell({ name, figures }: { name: string; figures: Amounts }) {
    const cents = figures.time_cents ?? '0';
    if (!figures.minutes) return <Amount cents={cents} />;
    return (
        <TableCell className="text-right font-semibold whitespace-nowrap tabular-nums">
            <Link
                href={INVOICING_URL}
                aria-label={text.figureOf(text.columns.hours, name, money(cents))}
                className={LINK}
            >
                {money(cents)}
            </Link>
            <p className="mt-0.5 text-xs font-normal text-foreground-muted">{hoursOf(figures.minutes)} h</p>
        </TableCell>
    );
}

function Billed({ line }: { line: Line }) {
    const href = caseTitlesHref(line.case_id);
    const columns = [
        [text.columns.invoiced, line.figures.invoiced_cents],
        [text.columns.received, line.figures.received_cents],
        [text.columns.open, line.figures.open_cents],
    ];
    return columns.map(([label, cents]) => (
        <Amount key={label} cents={cents} href={href} label={text.figureOf(label, line.title, money(cents))} />
    ));
}

export function CaseRow({ line, canManage, canLog }: Shared & { line: Line }) {
    const { case_id: id, client_id: client, figures } = line;
    const expenses = figures.expense_cents ?? '0';
    return (
        <TableRow>
            <NameCell share={NAME_WIDTH}>
                <Link
                    href={`/erp/juridico/cases/${id}`}
                    className="ax-focus-ring line-clamp-2 rounded-control font-medium hover:underline"
                    title={line.title}
                >
                    {line.title}
                </Link>
                <p className="mt-0.5 text-xs text-foreground-muted">{line.client_name ?? text.noClient}</p>
                <p className="truncate text-xs text-foreground-muted" title={line.case_number ?? undefined}>
                    <CaseReference text={line.case_number} />
                </p>
            </NameCell>
            <TermsCell line={line} canManage={canManage} />
            {canManage && <HoursCell name={line.title} figures={figures} />}
            {canManage && (
                <Amount
                    strong
                    cents={expenses}
                    href={expensesHref(id, client, canLog)}
                    label={text.figureOf(text.columns.expenses, line.title, money(expenses))}
                />
            )}
            <Billed line={line} />
        </TableRow>
    );
}

type SummaryProps = {
    name: string;
    detail: string;
    figures: Amounts;
    canManage: boolean;
    locked?: boolean;
    href?: string;
};

/** A line that is not one case: the restricted ones together, or what belongs to no case. */
function SummaryRow({ name, detail, figures, canManage, locked, href }: SummaryProps) {
    const columns = [figures.invoiced_cents, figures.received_cents, figures.open_cents];
    const labels = [text.columns.invoiced, text.columns.received, text.columns.open];
    return (
        <TableRow className="bg-surface-subtle">
            <th scope="row" className={cn('px-4 py-3 text-left font-normal', NAME_WIDTH, FLEXIBLE)}>
                <p className="flex items-center gap-2 font-medium">
                    {locked && <LockIcon className="size-4 shrink-0 text-foreground-muted" />}
                    {name}
                </p>
                <p className="mt-0.5 text-xs text-foreground-muted">{detail}</p>
            </th>
            <TableCell className="text-right text-foreground-muted">{text.nothing}</TableCell>
            {canManage && <Amount cents={figures.time_cents ?? '0'} />}
            {canManage && <Amount cents={figures.expense_cents ?? '0'} />}
            {columns.map((cents, index) => (
                <Amount
                    key={labels[index]}
                    cents={cents}
                    href={href}
                    label={text.figureOf(labels[index], name, money(cents))}
                />
            ))}
        </TableRow>
    );
}

type OtherProps = { listing: Listing; canManage: boolean; client: number | null };

export function OtherRows({ listing, canManage, client }: OtherProps) {
    const { restricted, unassigned } = listing;
    const billed = unassigned !== null && unassigned.invoiced_cents !== '0';
    return (
        <>
            {restricted && (
                <SummaryRow
                    locked
                    name={text.restricted}
                    detail={[
                        text.restrictedCount(restricted.count),
                        text.restrictedHint,
                        canManage && restricted.figures.time_cents !== '0' && text.restrictedHours,
                    ]
                        .filter(Boolean)
                        .join(' · ')}
                    figures={restricted.figures}
                    canManage={canManage}
                />
            )}
            {billed && (
                <SummaryRow
                    name={text.unassigned}
                    detail={text.unassignedHint}
                    figures={unassigned}
                    canManage={canManage}
                    href={receivablesHref(client)}
                />
            )}
        </>
    );
}
