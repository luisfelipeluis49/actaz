import { agreedFeesText as text } from '../../../i18n/agreed-fees';
import { invoicingText } from '../../../i18n/invoicing';
import { Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../../ui';
import { brDate, type FeeQueueItem, money } from './invoicing-types';

type FeeTableProps = {
    rows: FeeQueueItem[];
    selected: string[];
    toggle: (fee: string, checked: boolean) => void;
};

function FeeRow({ row, selected, toggle }: { row: FeeQueueItem } & Omit<FeeTableProps, 'rows'>) {
    return (
        <TableRow>
            <TableCell>
                <input
                    className="ax-focus-ring size-5 accent-primary"
                    type="checkbox"
                    aria-label={text.include(row.description, row.case_label)}
                    checked={selected.includes(row.fee)}
                    onChange={(event) => toggle(row.fee, event.target.checked)}
                />
            </TableCell>
            <TableCell className="min-w-56">
                {row.description}
                <span className="block text-foreground-muted">{row.case_label}</span>
                {row.notes.map((note) => (
                    <span key={note} className="block text-warning-emphasis">
                        {note}
                    </span>
                ))}
            </TableCell>
            <TableCell className="tabular-nums">{row.due_on ? brDate(row.due_on) : text.noDueDate}</TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">{money(row.amount_cents)}</TableCell>
        </TableRow>
    );
}

/** Months and instalments of one client that can be billed now. */
export function FeeTable({ rows, selected, toggle }: FeeTableProps) {
    return (
        <div className="grid gap-2">
            <h4 className="text-sm font-semibold text-foreground">{text.title}</h4>
            <Table caption={text.title} captionHidden>
                <TableHead>
                    <tr>
                        <TableHeaderCell>
                            <span className="sr-only">{invoicingText.select}</span>
                        </TableHeaderCell>
                        <TableHeaderCell>{text.fee}</TableHeaderCell>
                        <TableHeaderCell>{text.dueOn}</TableHeaderCell>
                        <TableHeaderCell>{invoicingText.amount}</TableHeaderCell>
                    </tr>
                </TableHead>
                <TableBody>
                    {rows.map((row) => (
                        <FeeRow key={row.fee} row={row} selected={selected} toggle={toggle} />
                    ))}
                </TableBody>
            </Table>
        </div>
    );
}
