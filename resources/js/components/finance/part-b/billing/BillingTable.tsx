import { caseBillingText as text } from '../../../../i18n/caseBilling';
import { cn, Table, TableBody, TableCell, TableHead, TableHeaderCell } from '../../../ui';
import { money } from '../money';
import { FLEXIBLE } from '../NameCell';
import { CaseRow, NAME_WIDTH, OtherRows } from './BillingRows';
import { hoursOf } from './figures';
import type { BillingPage, Listing } from './types';

const HIDDEN_FROM_VIEWERS = [text.columns.hours, text.columns.expenses];

function Head({ canManage }: { canManage: boolean }) {
    const columns = Object.values(text.columns).filter((name) => canManage || !HIDDEN_FROM_VIEWERS.includes(name));
    return (
        <TableHead>
            <tr>
                {columns.map((name, index) => (
                    <TableHeaderCell key={name} className={index === 0 ? '' : 'text-right'}>
                        {name}
                    </TableHeaderCell>
                ))}
            </tr>
        </TableHead>
    );
}

function Sum({ cents, note }: { cents: string; note?: string }) {
    return (
        <TableCell className="text-right font-semibold whitespace-nowrap tabular-nums">
            {money(cents)}
            {note && <p className="mt-0.5 text-xs font-normal text-foreground-muted">{note}</p>}
        </TableCell>
    );
}

/** Sums of everything listed, on every page of it. */
function Totals({ listing, canManage }: { listing: Listing; canManage: boolean }) {
    const { totals, fixed_fees_cents: fixed } = listing;
    return (
        <tfoot className="border-t-2 border-border-strong/50 bg-surface-subtle">
            <tr>
                <th scope="row" className={cn('px-4 py-3 text-left font-semibold', NAME_WIDTH, FLEXIBLE)}>
                    {text.total}
                </th>
                <TableCell className="text-right text-xs whitespace-nowrap text-foreground-muted tabular-nums">
                    {text.fixedFees(money(fixed))}
                </TableCell>
                {canManage && <Sum cents={totals.time_cents ?? '0'} note={`${hoursOf(totals.minutes ?? 0)} h`} />}
                {canManage && <Sum cents={totals.expense_cents ?? '0'} />}
                <Sum cents={totals.invoiced_cents} />
                <Sum cents={totals.received_cents} />
                <Sum cents={totals.open_cents} />
            </tr>
        </tfoot>
    );
}

export function BillingTable({ listing, filters, can_manage: canManage, can_log_expenses: canLog }: BillingPage) {
    return (
        <Table caption={text.caption} captionHidden>
            <Head canManage={canManage} />
            <TableBody>
                {listing.rows.map((line) => (
                    <CaseRow key={line.case_id} line={line} canManage={canManage} canLog={canLog} />
                ))}
                <OtherRows listing={listing} canManage={canManage} client={filters.client_id} />
            </TableBody>
            <Totals listing={listing} canManage={canManage} />
        </Table>
    );
}
