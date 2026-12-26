import { router, useForm } from '@inertiajs/react';

import { blockedWorkText as text } from '../../../i18n/blocked-work';
import { useSingleFlight } from '../../../lib/useSingleFlight';
import FormFromButton, { FormEnd } from '../../law/cases/FormFromButton';
import { Button, FormField, Input, Notice, useConfirm, useToast } from '../../ui';
import { bind } from './forms/bind';
import { staying } from './forms/staying';
import { type BlockedItem, money } from './invoicing-types';

const urlOf = (expense: BlockedItem) => `/erp/financeiro/despesas/${expense.id}/diferenca`;

/** The amount that the person read goes along: another one means that the page is old. */
function BillForm({ expense, onClose }: { expense: BlockedItem; onClose: () => void }) {
    const form = useForm({ due_on: '', amount_cents: expense.amount_cents });
    return (
        <form
            className="grid gap-4 p-4"
            onSubmit={(event) => {
                event.preventDefault();
                form.post(urlOf(expense), staying(onClose));
            }}
        >
            {form.errors.amount_cents && (
                <Notice tone="danger" role="alert">
                    {form.errors.amount_cents}
                </Notice>
            )}
            <p className="text-sm text-foreground-muted">
                {text.billDifferenceHint(money(expense.amount_cents), expense.client_name)}
            </p>
            <FormField label={text.differenceDue} error={form.errors.due_on}>
                <Input type="date" {...bind(form, 'due_on')} required />
            </FormField>
            <FormEnd onCancel={onClose}>
                <Button size="sm" type="submit" loading={form.processing}>
                    {text.createDifference}
                </Button>
            </FormEnd>
        </form>
    );
}

function GiveUp({ expense }: { expense: BlockedItem }) {
    const { run, sending } = useSingleFlight();
    const confirm = useConfirm();
    const { notify } = useToast();
    const amount = money(expense.amount_cents);
    const failed = (errors: Record<string, string>) =>
        notify({ tone: 'danger', title: text.giveUpFailed, description: Object.values(errors).join(' ') });
    const ask = () =>
        confirm({
            title: text.giveUpTitle(amount),
            description: text.giveUpDescription,
            confirmLabel: text.giveUp,
        });
    const giveUp = (done: () => void) =>
        router.post(
            `${urlOf(expense)}/desistencia`,
            { amount_cents: expense.amount_cents },
            { preserveScroll: true, preserveState: 'errors', onError: failed, onFinish: done },
        );
    return (
        <Button
            size="sm"
            variant="ghost"
            disabled={sending}
            aria-label={text.giveUpOf(amount)}
            onClick={() => void run(giveUp, ask)}
        >
            {text.giveUp}
        </Button>
    );
}

/** A refund of the other party was undone after the client was charged for the rest: charge it now, or never. */
export function UndoneRefundActions({ expense }: { expense: BlockedItem }) {
    return (
        <div className="flex flex-wrap items-center gap-2">
            <GiveUp expense={expense} />
            <FormFromButton
                button={text.billDifference}
                label={text.billDifferenceOf(money(expense.amount_cents))}
                form={(close) => <BillForm expense={expense} onClose={close} />}
            />
        </div>
    );
}
