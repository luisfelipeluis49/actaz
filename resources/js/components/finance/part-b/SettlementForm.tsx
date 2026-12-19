import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { financeTitleText as titlesText } from '../../../i18n/finance';
import { collectionText as collection } from '../../../i18n/finance-collection';
import { canSubmitSettlement } from '../../../lib/settlement-preview-state.js';
import { Button, FormField, Input, Select } from '../../ui';
import type { SettlementState } from './settlement-preview';
import { datePtBr, type FinanceTitle, money, type Settlement, type TitleAccount } from './titles-types';

export const boxClass = 'grid gap-2 rounded-control border border-border bg-surface p-3';

export function SettlementHistory({ item, canManage }: { item: Settlement; canManage: boolean }) {
    return (
        <div className="rounded-control border border-border bg-surface-subtle p-3 text-xs">
            <p className="tabular-nums">
                {titlesText.settlementOn} {datePtBr(item.paid_on)}: {money(item.principal_cents)} {titlesText.principal}
            </p>
            <p className="tabular-nums">
                {titlesText.increase} {money(item.acrescimo_cents)} · {titlesText.discount} {money(item.desconto_cents)}{' '}
                · {item.reversed ? titlesText.reversed : titlesText.active}
            </p>
            {canManage && !item.reversed && (
                <Button
                    variant="secondary"
                    size="sm"
                    className="mt-2"
                    onClick={() => router.post(`/erp/financeiro/baixas/${item.id}/estornos`)}
                >
                    {titlesText.undoSettlement}
                </Button>
            )}
        </div>
    );
}

function PreviewBody({ state }: { state: SettlementState }) {
    const { preview, previewPending, previewError } = state;
    if (previewPending) return <p className="mt-1">{collection.previewPending}</p>;
    if (previewError)
        return (
            <>
                <p className="mt-1 text-warning-emphasis">{previewError}</p>
                <p className="mt-1">{collection.missingChargeEstimate}</p>
            </>
        );
    return (
        <>
            <p className="mt-1 tabular-nums">
                {collection.correction}: {money(preview?.correction_cents ?? '0')} · {collection.interest}:{' '}
                {money(preview?.interest_cents ?? '0')} · {collection.multa}: {money(preview?.multa_cents ?? '0')}
            </p>
            <p className="mt-1">
                {collection.suggestedExtra}: {money(preview?.extra_cents ?? '0')}. Edite ou informe zero se decidir não
                cobrar.
            </p>
        </>
    );
}

function PreviewBox({ title, state }: { title: FinanceTitle; state: SettlementState }) {
    if (title.kind !== 'receber' || !(state.previewPending || state.previewError || state.preview)) return null;
    return (
        <div className="rounded-control border border-border bg-surface-subtle p-3 text-xs" aria-live="polite">
            <p className="font-semibold">{collection.calculated}</p>
            <PreviewBody state={state} />
        </div>
    );
}

function AccountAndPrincipal({
    title,
    accounts,
    state,
}: {
    title: FinanceTitle;
    accounts: TitleAccount[];
    state: SettlementState;
}) {
    const { settle } = state;
    return (
        <>
            <FormField label={titlesText.activeAccount} id={`account-${title.id}`}>
                <Select
                    value={settle.data.account_id}
                    onChange={(e) => settle.setData('account_id', e.target.value)}
                    options={accounts
                        .filter((account) => account.active)
                        .map((account) => ({ value: String(account.id), label: account.name }))}
                />
            </FormField>
            <FormField label={titlesText.principalBrl} id={`principal-${title.id}`} error={settle.errors.principal_brl}>
                <Input
                    inputMode="decimal"
                    value={settle.data.principal_brl}
                    onChange={(e) => state.changePreviewInput('principal_brl', e.target.value)}
                    required
                />
            </FormField>
        </>
    );
}

function ExtraDiscountDate({ title, state }: { title: FinanceTitle; state: SettlementState }) {
    const { settle } = state;
    return (
        <>
            <FormField label={titlesText.increaseBrl} id={`extra-${title.id}`}>
                <Input
                    inputMode="decimal"
                    value={settle.data.acrescimo_brl}
                    disabled={state.previewPending}
                    onChange={(e) => state.changeExtra(e.target.value)}
                />
            </FormField>
            <PreviewBox title={title} state={state} />
            <FormField label={titlesText.discountBrl} id={`discount-${title.id}`}>
                <Input
                    inputMode="decimal"
                    value={settle.data.desconto_brl}
                    onChange={(e) => settle.setData('desconto_brl', e.target.value)}
                />
            </FormField>
            <FormField label={titlesText.paidOn} id={`paid-on-${title.id}`}>
                <Input
                    type="date"
                    value={settle.data.paid_on}
                    onChange={(e) => state.changePreviewInput('paid_on', e.target.value)}
                    required
                />
            </FormField>
        </>
    );
}

export function SettlementForm({
    title,
    accounts,
    state,
}: {
    title: FinanceTitle;
    accounts: TitleAccount[];
    state: SettlementState;
}) {
    const disabled =
        !canSubmitSettlement(state.settle.processing, state.previewPending) ||
        !accounts.some((account) => account.active);
    return (
        <form onSubmit={state.submit} className={boxClass}>
            <AccountAndPrincipal title={title} accounts={accounts} state={state} />
            <ExtraDiscountDate title={title} state={state} />
            <Button type="submit" disabled={disabled}>
                {titlesText.registerSettlement}
            </Button>
        </form>
    );
}

export function CancelTitleForm({ titleId }: { titleId: number }) {
    const cancel = useForm({ reason: '' });
    function submitCancel(event: FormEvent) {
        event.preventDefault();
        cancel.post(`/erp/financeiro/titulos/${titleId}/cancelamentos`);
    }
    return (
        <form onSubmit={submitCancel} className={boxClass}>
            <FormField label={titlesText.cancelReason} id={`reason-${titleId}`} error={cancel.errors.reason}>
                <Input
                    maxLength={160}
                    value={cancel.data.reason}
                    onChange={(e) => cancel.setData('reason', e.target.value)}
                    required
                />
            </FormField>
            <Button type="submit" variant="danger" disabled={cancel.processing}>
                {titlesText.cancelTitle}
            </Button>
        </form>
    );
}
