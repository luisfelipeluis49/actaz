import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { clientFundsText as text } from '../../../../i18n/client-funds';
import { formatFinanceCents } from '../../../../i18n/finance-money.js';
import { requiresClientFundAccountConfirmation } from '../../../../lib/client-fund-account-warning.js';
import { useSingleFlight } from '../../../../lib/useSingleFlight';
import { Button, Card, FormField, Input, useConfirm } from '../../../ui';
import { isZero, parseBrlCents, UNCLEAR_AMOUNT } from '../../part-b/money';
import { checkboxClass, SectionTitle } from '../shared';
import { AccountSelect, CaseSelect, ClientSelect, Refusals, SelectField } from './FundsFields';
import { type ClientFundsProps, path } from './funds-types';
import type { StatementBuilder } from './useStatementBuilder';

type ReceiptData = {
    contact_id: string;
    legal_case_id: string;
    account_id: string;
    origin: string;
    gross_brl: string;
    cleared_on: string;
    description: string;
};
type ReceiptFormState = InertiaFormProps<ReceiptData>;
type Props = { props: ClientFundsProps; builder: StatementBuilder };

function FreeStandingConfirm({ builder }: { builder: StatementBuilder }) {
    const { statementForm } = builder;
    return (
        <label className="flex items-start gap-2 text-sm sm:col-span-2">
            <input
                className={checkboxClass}
                type="checkbox"
                checked={statementForm.data.confirm_free_standing_fee_retention}
                onChange={(event) => statementForm.setData('confirm_free_standing_fee_retention', event.target.checked)}
            />
            <span>{text.confirmFreeStanding}</span>
        </label>
    );
}

/**
 * Fee-title retention options of the statement builder. They render inside the receipt form,
 * as in the original page, and read/write the statement form.
 */
function FeeRetentionOptions({ builder }: { builder: StatementBuilder }) {
    const { fees, feeTitlesForSelection, statementForm } = builder;
    if (fees === 0n) return null;
    if (feeTitlesForSelection.length === 0) return <FreeStandingConfirm builder={builder} />;
    const toggle = (id: number, checked: boolean) => {
        const next = checked
            ? [...statementForm.data.fee_title_ids, id]
            : statementForm.data.fee_title_ids.filter((item) => item !== id);
        statementForm.setData('fee_title_ids', next);
        if (next.length) statementForm.setData('confirm_free_standing_fee_retention', false);
    };
    return (
        <fieldset className="grid gap-2 sm:col-span-2">
            <legend className="text-sm font-medium text-foreground">{text.retentionTitles}</legend>
            {feeTitlesForSelection.map((title) => (
                <label key={title.id} className="flex items-center gap-2 text-sm">
                    <input
                        className={checkboxClass}
                        type="checkbox"
                        checked={statementForm.data.fee_title_ids.includes(title.id)}
                        onChange={(event) => toggle(title.id, event.target.checked)}
                    />
                    {text.feeTitleLabel(title.id)} · {formatFinanceCents(title.outstanding_cents)}
                </label>
            ))}
        </fieldset>
    );
}

function OriginSelect({ form }: { form: ReceiptFormState }) {
    return (
        <SelectField label={text.origin} value={form.data.origin} onChange={(value) => form.setData('origin', value)}>
            <option value="levantamento">{text.originLabels.levantamento}</option>
            <option value="acordo">{text.originLabels.acordo}</option>
            <option value="deposito">{text.originLabels.deposito}</option>
            <option value="reembolso_parte_contraria">{text.originLabels.reembolso_parte_contraria}</option>
            <option value="outro">{text.originLabels.outro}</option>
        </SelectField>
    );
}

const AMOUNT_ID = 'receipt-gross_brl';

function AmountDateFields({ form }: { form: ReceiptFormState }) {
    const serverErrors: Record<string, string | undefined> = form.errors;
    return (
        <>
            <FormField
                id={AMOUNT_ID}
                label={text.receivedAmount}
                error={form.errors.gross_brl ?? serverErrors.gross_cents}
            >
                <Input
                    inputMode="decimal"
                    placeholder="0,00"
                    required
                    value={form.data.gross_brl}
                    onChange={(event) => form.setData('gross_brl', event.target.value)}
                />
            </FormField>
            <FormField label={text.clearedOn} error={form.errors.cleared_on}>
                <Input
                    type="date"
                    required
                    value={form.data.cleared_on}
                    onChange={(event) => form.setData('cleared_on', event.target.value)}
                />
            </FormField>
        </>
    );
}

function postReceipt(form: ReceiptFormState, grossCents: string, onFinish: () => void) {
    form.transform((data) => ({
        ...data,
        legal_case_id: data.legal_case_id ? Number(data.legal_case_id) : null,
        gross_cents: grossCents,
    }));
    form.post(`${path}/recebimentos`, { onFinish });
}

function useReceiptForm(props: ClientFundsProps) {
    const receiptForm = useForm<ReceiptData>({
        contact_id: '',
        legal_case_id: '',
        account_id: '',
        origin: 'levantamento',
        gross_brl: '',
        cleared_on: new Date().toISOString().slice(0, 10),
        description: '',
    });
    const confirm = useConfirm();
    const { run, sending } = useSingleFlight();
    const askAccount = () =>
        confirm({
            title: 'Confirmar a conta de custódia?',
            description: text.receiptConfirmation,
            confirmLabel: text.registerReceipt,
        });
    function submitReceipt(event: FormEvent) {
        event.preventDefault();
        const gross = parseBrlCents(receiptForm.data.gross_brl);
        if (gross === null || isZero(gross)) {
            receiptForm.setError('gross_brl', gross === null ? UNCLEAR_AMOUNT : text.amountAboveZero);
            document.getElementById(AMOUNT_ID)?.focus();
            return;
        }
        receiptForm.clearErrors('gross_brl');
        const account = props.accounts.find((item) => item.id === Number(receiptForm.data.account_id));
        const needsConfirmation = account && requiresClientFundAccountConfirmation(account.kind);
        void run((done) => postReceipt(receiptForm, gross, done), needsConfirmation ? askAccount : undefined);
    }
    return { receiptForm, submitReceipt, sending };
}

function CustodyAccountField({ props, form }: { props: ClientFundsProps; form: ReceiptFormState }) {
    const [receiptAccount, setReceiptAccount] = useState('');
    const onChange = (value: string) => {
        form.setData('account_id', value);
        setReceiptAccount(value);
    };
    return (
        <AccountSelect
            label={text.custodyAccount}
            accounts={props.accounts}
            value={form.data.account_id}
            onChange={onChange}
            custody
            warnAccountId={receiptAccount}
            className="sm:col-span-2"
        />
    );
}

function ReceiptFields({ props, builder, form }: Props & { form: ReceiptFormState }) {
    return (
        <>
            <ClientSelect
                clients={props.clients}
                value={form.data.contact_id}
                onChange={(value) => form.setData('contact_id', value)}
            />
            <FeeRetentionOptions builder={builder} />
            <CaseSelect
                cases={props.cases}
                contactId={form.data.contact_id}
                value={form.data.legal_case_id}
                emptyLabel={text.noCase}
                onChange={(value) => form.setData('legal_case_id', value)}
            />
            <OriginSelect form={form} />
            <AmountDateFields form={form} />
            <CustodyAccountField props={props} form={form} />
            <FormField label={text.description} error={form.errors.description} className="sm:col-span-2">
                <Input
                    maxLength={240}
                    required
                    value={form.data.description}
                    onChange={(event) => form.setData('description', event.target.value)}
                />
            </FormField>
        </>
    );
}

/** Refusals of these show at their field. */
const SHOWN = ['gross_brl', 'gross_cents', 'cleared_on', 'description'];

/** Registers money received on behalf of a client (managers only). */
export function ReceiptFormSection({ props, builder }: Props) {
    const { receiptForm, submitReceipt, sending } = useReceiptForm(props);
    return (
        <Card as="section" aria-labelledby="receipt-heading" className="space-y-3 p-5">
            <SectionTitle id="receipt-heading" size="lg">
                {text.receipt}
            </SectionTitle>
            <form onSubmit={submitReceipt} className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                <ReceiptFields props={props} builder={builder} form={receiptForm} />
                <Refusals errors={receiptForm.errors} shown={SHOWN} />
                <Button type="submit" disabled={receiptForm.processing || sending}>
                    {text.registerReceipt}
                </Button>
            </form>
        </Card>
    );
}
