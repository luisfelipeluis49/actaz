import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { type FormEvent, useMemo, useState } from 'react';

import { financeText as text } from '../../../i18n/finance';
import {
    Button,
    Card,
    FormField,
    Input,
    Select,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import { ErrorFor } from './CategoriesSection';
import { type LedgerAccount, type LedgerCategory, type LedgerEntry, money, today } from './ledger-types';

type ReverseFormState = InertiaFormProps<{ reason: string; occurred_on: string }>;

function ReasonField({ id, form }: { id: number; form: ReverseFormState }) {
    return (
        <>
            <label htmlFor={`motivo-estorno-${id}`} className="sr-only">
                {text.ui.reversalReason}
            </label>
            <Input
                id={`motivo-estorno-${id}`}
                maxLength={160}
                required
                placeholder={text.ui.reversalReasonPlaceholder}
                value={form.data.reason}
                onChange={(event) => form.setData('reason', event.target.value)}
                aria-invalid={Boolean(form.errors.reason)}
                aria-describedby={form.errors.reason ? `motivo-estorno-erro-${id}` : undefined}
            />
            <ErrorFor id={`motivo-estorno-erro-${id}`} error={form.errors.reason} />
        </>
    );
}

function ReverseForm({ id, onCancel }: { id: number; onCancel: () => void }) {
    const form = useForm({ reason: '', occurred_on: today });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/erp/financeiro/lancamentos/${id}/estornos`);
    }
    return (
        <form onSubmit={submit} className="min-w-52 space-y-2">
            <ReasonField id={id} form={form} />
            <label htmlFor={`data-estorno-${id}`} className="sr-only">
                {text.ui.reversalDate}
            </label>
            <Input
                id={`data-estorno-${id}`}
                type="date"
                value={form.data.occurred_on}
                onChange={(event) => form.setData('occurred_on', event.target.value)}
            />
            <div className="flex gap-2">
                <Button type="submit" variant="secondary" size="sm" disabled={form.processing}>
                    {text.ui.confirm}
                </Button>
                <Button variant="ghost" size="sm" onClick={onCancel}>
                    {text.ui.cancel}
                </Button>
            </div>
        </form>
    );
}

function ReverseButton({ id }: { id: number }) {
    const [open, setOpen] = useState(false);
    return open ? (
        <ReverseForm id={id} onCancel={() => setOpen(false)} />
    ) : (
        <Button variant="secondary" size="sm" onClick={() => setOpen(true)}>
            {text.reverse}
        </Button>
    );
}

type RowProps = { entry: LedgerEntry; canManage: boolean; reversed: boolean };

function EntryAction({ entry, canManage, reversed }: RowProps) {
    if (canManage && entry.active_title_settlement_id !== null)
        return <span className="block max-w-56 text-xs text-foreground-muted">{text.ui.entrySettlementUndoHint}</span>;
    if (canManage && !entry.reverses_entry_id && !reversed) return <ReverseButton id={entry.id} />;
    return null;
}

function EntryRow(props: RowProps) {
    const { entry } = props;
    return (
        <TableRow>
            <TableCell className="tabular-nums">
                {new Date(`${entry.occurred_on}T12:00:00`).toLocaleDateString('pt-BR')}
            </TableCell>
            <TableCell>{entry.account_name}</TableCell>
            <TableCell>{entry.category_name}</TableCell>
            <TableCell>
                {entry.description}
                {entry.case_reference && (
                    <span className="block text-xs text-foreground-muted">{entry.case_reference}</span>
                )}
                {entry.reversal_reason && (
                    <span className="block text-xs text-foreground-muted">
                        {text.ui.reversal}: {entry.reversal_reason}
                    </span>
                )}
            </TableCell>
            <TableCell>{entry.direction === 'entrada' ? text.ui.incoming : text.ui.outgoing}</TableCell>
            <TableCell className="tabular-nums">{money(entry.amount_cents)}</TableCell>
            <TableCell>
                <EntryAction {...props} />
            </TableCell>
        </TableRow>
    );
}

type Filters = { account: string; category: string; month: string };

function useEntryFilters(entries: LedgerEntry[]) {
    const [filters, setFilters] = useState<Filters>({ account: '', category: '', month: '' });
    const filtered = useMemo(
        () =>
            entries.filter(
                (entry) =>
                    (!filters.account || entry.account_id === Number(filters.account)) &&
                    (!filters.category || entry.category_id === Number(filters.category)) &&
                    (!filters.month || entry.occurred_on.startsWith(filters.month)),
            ),
        [entries, filters],
    );
    const reversedIds = useMemo(
        () => new Set(entries.flatMap((entry) => (entry.reverses_entry_id === null ? [] : [entry.reverses_entry_id]))),
        [entries],
    );
    const set = (key: keyof Filters) => (value: string) => setFilters((current) => ({ ...current, [key]: value }));
    return { filters, filtered, reversedIds, set };
}

type FilterBarProps = {
    accounts: LedgerAccount[];
    categories: LedgerCategory[];
    filters: Filters;
    set: (key: keyof Filters) => (value: string) => void;
};

function EntryFilters({ accounts, categories, filters, set }: FilterBarProps) {
    return (
        <Card className="grid gap-3 p-4 sm:grid-cols-3">
            <FormField label={text.ui.filterAccount} id="filtro-conta">
                <Select value={filters.account} onChange={(e) => set('account')(e.target.value)}>
                    <option value="">{text.ui.all}</option>
                    {accounts.map((account) => (
                        <option value={account.id} key={account.id}>
                            {account.name}
                        </option>
                    ))}
                </Select>
            </FormField>
            <FormField label={text.ui.filterCategory} id="filtro-categoria">
                <Select value={filters.category} onChange={(e) => set('category')(e.target.value)}>
                    <option value="">{text.ui.all}</option>
                    {categories.map((category) => (
                        <option value={category.id} key={category.id}>
                            {category.name}
                        </option>
                    ))}
                </Select>
            </FormField>
            <FormField label={text.ui.filterMonth} id="filtro-mes">
                <Input type="month" value={filters.month} onChange={(e) => set('month')(e.target.value)} />
            </FormField>
        </Card>
    );
}

type EntriesProps = {
    accounts: LedgerAccount[];
    categories: LedgerCategory[];
    entries: LedgerEntry[];
    canManage: boolean;
};

const HEADERS = [
    text.ui.date,
    text.ui.account,
    text.ui.category,
    text.ui.description,
    text.ui.direction,
    text.ui.amount,
    text.ui.action,
];

/** Filters (client-side) and the ledger entries table, kept solid for long scrolling. */
export function EntriesTable({ accounts, categories, entries, canManage }: EntriesProps) {
    const { filters, filtered, reversedIds, set } = useEntryFilters(entries);
    return (
        <>
            <EntryFilters accounts={accounts} categories={categories} filters={filters} set={set} />
            <Table
                caption={text.ui.entriesCaption}
                captionHidden
                aria-label={text.ui.entriesTable}
                wrapperClassName="contain-paint"
                className="min-w-[1000px]"
            >
                <TableHead>
                    <tr>
                        {HEADERS.map((label) => (
                            <TableHeaderCell key={label}>{label}</TableHeaderCell>
                        ))}
                    </tr>
                </TableHead>
                <TableBody>
                    {filtered.map((entry) => (
                        <EntryRow
                            key={entry.id}
                            entry={entry}
                            canManage={canManage}
                            reversed={reversedIds.has(entry.id)}
                        />
                    ))}
                </TableBody>
            </Table>
            {filtered.length === 0 && <p className="p-4 text-sm text-foreground-muted">{text.empty}</p>}
        </>
    );
}
