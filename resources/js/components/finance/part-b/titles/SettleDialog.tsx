import { Link } from '@inertiajs/react';

import { Swap } from '../../../motion';
import { FormField, Input, Notice, Select } from '../../../ui';
import { shortDate } from '../dates';
import { FormDialog, WIDE } from '../forms/FormDialog';
import { type SettlementState, useSettlement } from '../settlement-preview';
import { money, parseBrlCents } from '../money';
import type { ChargePreview, FinanceTitle, TitleAccount } from '../titles-types';

type FieldsProps = { title: FinanceTitle; accounts: TitleAccount[]; state: SettlementState };

function DateAndAccount({ accounts, state }: Omit<FieldsProps, 'title'>) {
    const { settle, changePreviewInput } = state;
    return (
        <>
            <FormField label="Data do pagamento" error={settle.errors.paid_on}>
                <Input
                    type="date"
                    value={settle.data.paid_on}
                    onChange={(event) => changePreviewInput('paid_on', event.target.value)}
                    required
                />
            </FormField>
            <FormField label="Conta" error={settle.errors.account_id}>
                <Select
                    value={settle.data.account_id}
                    onChange={(event) => settle.setData('account_id', event.target.value)}
                    options={accounts.map(({ id, name }) => ({ value: String(id), label: name }))}
                    required
                />
            </FormField>
        </>
    );
}

function Amounts({ title, state }: Omit<FieldsProps, 'accounts'>) {
    const { settle } = state;
    return (
        <>
            <FormField
                label="Principal (R$)"
                hint={`Saldo: ${money(title.outstanding_cents)}`}
                error={settle.errors.principal_brl}
            >
                <Input
                    inputMode="decimal"
                    value={settle.data.principal_brl}
                    onChange={(event) => state.changePreviewInput('principal_brl', event.target.value)}
                    required
                />
            </FormField>
            <FormField
                label="Acréscimo (R$)"
                hint={title.kind === 'receber' ? 'Zere se decidir não cobrar.' : undefined}
                error={settle.errors.acrescimo_brl}
            >
                <Input
                    inputMode="decimal"
                    value={settle.data.acrescimo_brl}
                    disabled={state.previewPending}
                    onChange={(event) => state.changeExtra(event.target.value)}
                    required
                />
            </FormField>
        </>
    );
}

function Part({ label, cents }: { label: string; cents: string | undefined }) {
    return (
        <div className="min-w-0">
            <dt className="text-xs text-foreground-muted">{label}</dt>
            <dd className="mt-0.5 text-sm font-medium text-foreground tabular-nums">
                <Swap value={cents}>{cents === undefined ? '—' : money(cents)}</Swap>
            </dd>
        </div>
    );
}

/** The server names what is missing ("índice de 12/2026 não cadastrado"); here it starts a sentence. */
const sentence = (text: string) => `${text.charAt(0).toUpperCase()}${text.slice(1).replace(/\.$/, '')}.`;

/** How the suggested increase comes about, recalculated as the value and the date change. */
function Charges({ state }: { state: SettlementState }) {
    const { preview, previewPending, previewError, settle } = state;
    const known = previewError ? undefined : preview;
    const until = settle.data.paid_on ? ` até ${shortDate(settle.data.paid_on)}` : '';
    return (
        <div className={`${WIDE} rounded-card bg-surface-subtle px-4 py-3`} aria-live="polite">
            <p className="text-xs font-medium text-foreground-muted">
                {previewPending ? 'Calculando encargos…' : `Encargos${until}`}
            </p>
            <dl className="mt-2 grid grid-cols-4 gap-3">
                <Part label="Correção IPCA" cents={known?.correction_cents} />
                <Part label="Juros" cents={known?.interest_cents} />
                <Part label="Multa" cents={known?.multa_cents} />
                <Part label="Sugerido" cents={known?.extra_cents} />
            </dl>
            {previewError && (
                <p className="mt-2 text-xs text-warning-emphasis">
                    {sentence(previewError)} Informe um acréscimo ou zero.
                </p>
            )}
        </div>
    );
}

function totalOf({ settle }: SettlementState): string | null {
    const { principal_brl: principal, acrescimo_brl: extra, desconto_brl: discount } = settle.data;
    const [base, more, less] = [principal, extra || '0', discount || '0'].map(parseBrlCents);
    if (!base || more === null || less === null) return null;
    return money((BigInt(base) + BigInt(more) - BigInt(less)).toString());
}

function DiscountAndTotal({ receiving, state }: { receiving: boolean; state: SettlementState }) {
    const { settle } = state;
    const total = totalOf(state);
    return (
        <>
            <FormField label="Desconto (R$)" error={settle.errors.desconto_brl}>
                <Input
                    inputMode="decimal"
                    value={settle.data.desconto_brl}
                    onChange={(event) => settle.setData('desconto_brl', event.target.value)}
                />
            </FormField>
            <div className="flex flex-col justify-end text-right" aria-live="polite">
                <span className="text-xs text-foreground-muted">{receiving ? 'Entra na conta' : 'Sai da conta'}</span>
                <span className="text-2xl leading-10 font-semibold tracking-tight tabular-nums">
                    <Swap value={total}>{total ?? '—'}</Swap>
                </span>
            </div>
        </>
    );
}

type SettleProps = {
    title: FinanceTitle;
    accounts: TitleAccount[];
    chargePreview?: ChargePreview;
    previewDate: string;
    onClose: () => void;
};

/** Registers a payment of a title, whole or in part. */
export function SettleDialog({ title, accounts, chargePreview, previewDate, onClose }: SettleProps) {
    const state = useSettlement({ title, accounts, chargePreview, previewDate, onSaved: onClose });
    const active = accounts.filter((account) => account.active);
    const receiving = title.kind === 'receber';
    return (
        <FormDialog
            title={receiving ? 'Receber' : 'Pagar'}
            description={[title.description, title.contact_name].filter(Boolean).join(' · ')}
            form={state.settle}
            onSubmit={state.submit}
            onClose={onClose}
            submitLabel={receiving ? 'Registrar recebimento' : 'Registrar pagamento'}
            disabled={state.previewPending || active.length === 0}
        >
            {active.length === 0 && (
                <Notice tone="warning" className={WIDE} action={<Link href="/erp/financeiro">Abrir contas</Link>}>
                    Cadastre uma conta ativa para registrar a baixa.
                </Notice>
            )}
            {title.contributions_not_calculated && (
                <Notice tone="warning" className={WIDE}>
                    A retenção de PIS, COFINS e CSLL não está calculada na fatura. Se o cliente retiver esses tributos,
                    o valor recebido será menor.
                </Notice>
            )}
            {title.withholding_typed && (
                <Notice tone="info" className={WIDE}>
                    Este valor já está sem a retenção federal que uma pessoa digitou na fatura. O ActaZ não a calculou.
                </Notice>
            )}
            <DateAndAccount accounts={active} state={state} />
            <Amounts title={title} state={state} />
            {receiving && <Charges state={state} />}
            <DiscountAndTotal receiving={receiving} state={state} />
        </FormDialog>
    );
}
