import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { agreedFeesText } from '../../../i18n/agreed-fees';
import { invoicingText as text } from '../../../i18n/invoicing';
import { useSingleFlight } from '../../../lib/useSingleFlight';
import { Button, FormField, Input, Select } from '../../ui';
import { AgreedFeeInfo } from '../AgreedFeeInfo';
import { DraftItemText } from './DraftItemText';
import {
    brDate,
    type DraftItem,
    type ExpenseQueueItem,
    hours,
    type Invoice,
    money,
    type QueueItem,
    sumCents,
} from './invoicing-types';

/** Every save redirects to the unfiltered list, so the page starts over and its filters match. */
const SAVE = { preserveScroll: true, preserveState: 'errors' } as const;

type RefreshForm = ReturnType<typeof useRefreshForm>;
const useRefreshForm = () => useForm({ expense_ids: [] as number[] });

function itemLabel(item: DraftItem): string {
    if (item.kind === 'manual' || item.kind === 'honorario') return item.description;
    if (item.kind === 'despesa') return text.reimbursementLine;
    const day = item.worked_on ? `${brDate(item.worked_on)} · ` : '';
    return `${day}${item.description} · ${hours(item.quantity_minutes ?? 0)}`;
}

function removeLabel(item: DraftItem): string {
    if (item.kind === 'manual') return text.removeManualItem(item.description);
    if (item.kind === 'despesa') return text.removeExpense;
    if (item.kind === 'honorario') return agreedFeesText.removeItem(item.description);
    return text.removeTimeItem;
}

function ItemSummary({ item }: { item: DraftItem }) {
    return (
        <span>
            {itemLabel(item)} — <span className="tabular-nums">{money(item.amount_cents)}</span>
            {item.kind === 'manual' && (
                <span role="status" className="mt-1 block text-xs text-warning-emphasis">
                    {text.manualFreeTextWarning}
                </span>
            )}
        </span>
    );
}

function DraftItemRow({ item, invoiceId, refresh }: { item: DraftItem; invoiceId: number; refresh: RefreshForm }) {
    const refreshAmount = () =>
        refresh.patch(`/erp/financeiro/faturamento/${invoiceId}/itens/${item.id}/despesa`, SAVE);
    const { run, sending } = useSingleFlight();
    const url = `/erp/financeiro/faturamento/${invoiceId}/itens/${item.id}`;
    const remove = () => void run((done) => router.delete(url, { ...SAVE, onFinish: done }));
    return (
        <li className="flex flex-wrap items-center justify-between gap-2 rounded-control border border-border bg-surface p-2 text-sm">
            <ItemSummary item={item} />
            <div className="flex flex-wrap gap-2">
                {item.kind === 'despesa' && (
                    <Button variant="secondary" size="sm" disabled={refresh.processing} onClick={refreshAmount}>
                        {text.refreshExpenseAmount}
                    </Button>
                )}
                <Button
                    variant="secondary"
                    size="sm"
                    aria-label={removeLabel(item)}
                    disabled={sending}
                    onClick={remove}
                >
                    {text.remove}
                </Button>
            </div>
            <DraftItemText item={item} invoiceId={invoiceId} />
            {refresh.errors.expense_ids && item.kind === 'despesa' && (
                <p role="alert" className="w-full text-sm text-danger">
                    {refresh.errors.expense_ids}
                </p>
            )}
        </li>
    );
}

function AddTimeForm({ invoiceId, queue }: { invoiceId: number; queue: QueueItem[] }) {
    const addTime = useForm({ time_entry_id: '' });
    function submit(event: FormEvent) {
        event.preventDefault();
        addTime.post(`/erp/financeiro/faturamento/${invoiceId}/itens/tempo`, {
            ...SAVE,
            onSuccess: () => addTime.reset(),
        });
    }
    return (
        <form className="grid gap-2 sm:grid-cols-[1fr_auto]" onSubmit={submit}>
            <FormField label={text.addApprovedTime}>
                <Select
                    value={addTime.data.time_entry_id}
                    onChange={(event) => addTime.setData('time_entry_id', event.target.value)}
                    required
                >
                    <option value="">{text.selectActivity}</option>
                    {queue.map((row) => (
                        <option key={row.time_entry_id} value={row.time_entry_id}>
                            {row.case_label} · {hours(row.minutes)} · {money(row.amount_cents)}
                        </option>
                    ))}
                </Select>
            </FormField>
            <Button
                type="submit"
                variant="secondary"
                className="self-end"
                disabled={addTime.processing || !queue.length}
            >
                {text.addHour}
            </Button>
        </form>
    );
}

function AddExpenseForm({ invoiceId, expenseQueue }: { invoiceId: number; expenseQueue: ExpenseQueueItem[] }) {
    const addExpense = useForm({ expense_id: '' });
    function submit(event: FormEvent) {
        event.preventDefault();
        addExpense.post(`/erp/financeiro/faturamento/${invoiceId}/itens/despesas`, {
            ...SAVE,
            onSuccess: () => addExpense.reset(),
        });
    }
    return (
        <form className="grid gap-2 border-t border-border pt-3 sm:grid-cols-[1fr_auto]" onSubmit={submit}>
            <FormField label={text.addReimbursableExpense}>
                <Select
                    value={addExpense.data.expense_id}
                    onChange={(event) => addExpense.setData('expense_id', event.target.value)}
                    required
                >
                    <option value="">{text.selectExpense}</option>
                    {expenseQueue.map((row) => (
                        <option key={row.expense_id} value={row.expense_id}>
                            {row.case_label} · {brDate(row.incurred_on)} · {money(row.amount_cents)}
                        </option>
                    ))}
                </Select>
            </FormField>
            <Button type="submit" variant="secondary" className="self-end" disabled={addExpense.processing}>
                {text.addExpense}
            </Button>
        </form>
    );
}

function ManualItemForm({ invoiceId }: { invoiceId: number }) {
    const manual = useForm({ description: '', amount_brl: '' });
    function submit(event: FormEvent) {
        event.preventDefault();
        manual.post(`/erp/financeiro/faturamento/${invoiceId}/itens/manuais`, {
            ...SAVE,
            onSuccess: () => manual.reset(),
        });
    }
    return (
        <form className="grid gap-2 border-t border-border pt-3" onSubmit={submit}>
            <h4 className="font-semibold text-foreground">{text.manualItem}</h4>
            <FormField label={text.description} error={manual.errors.description}>
                <Input
                    maxLength={140}
                    required
                    value={manual.data.description}
                    onChange={(event) => manual.setData('description', event.target.value)}
                />
            </FormField>
            <FormField label={text.amountBrl} aside={<AgreedFeeInfo />} error={manual.errors.amount_brl}>
                <Input
                    inputMode="decimal"
                    placeholder={text.amountPlaceholder}
                    required
                    value={manual.data.amount_brl}
                    onChange={(event) => manual.setData('amount_brl', event.target.value)}
                />
            </FormField>
            <Button type="submit" variant="secondary" className="justify-self-start" disabled={manual.processing}>
                {text.addManualItem}
            </Button>
        </form>
    );
}

type DraftEditorProps = {
    invoice: Invoice;
    items: DraftItem[];
    queue: QueueItem[];
    expenseQueue: ExpenseQueueItem[];
    canAddManual: boolean;
};

export function DraftEditor({ invoice, items, queue, expenseQueue, canAddManual }: DraftEditorProps) {
    const refresh = useRefreshForm();
    const total = sumCents(items);
    return (
        <section
            className="grid gap-3 rounded-control border border-border bg-surface-subtle p-3"
            aria-label={text.draftEditor(invoice.id)}
        >
            <div className="flex flex-wrap justify-between gap-2">
                <h3 className="font-semibold text-foreground">{text.draftItems}</h3>
                <p className="text-sm tabular-nums">
                    {text.total}: {money(total.toString())}
                </p>
            </div>
            {items.length ? (
                <ul className="grid gap-2">
                    {items.map((item) => (
                        <DraftItemRow key={item.id} item={item} invoiceId={invoice.id} refresh={refresh} />
                    ))}
                </ul>
            ) : (
                <p className="text-sm text-foreground-muted">{text.noDraftItems}</p>
            )}
            <AddTimeForm invoiceId={invoice.id} queue={queue} />
            {expenseQueue.length > 0 && <AddExpenseForm invoiceId={invoice.id} expenseQueue={expenseQueue} />}
            {canAddManual && <ManualItemForm invoiceId={invoice.id} />}
        </section>
    );
}
