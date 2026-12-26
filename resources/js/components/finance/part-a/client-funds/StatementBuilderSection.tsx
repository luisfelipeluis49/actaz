import { clientFundsText as text } from '../../../../i18n/client-funds';
import { formatFinanceCents } from '../../../../i18n/finance-money.js';
import { EventTargetField } from '../../../law/cases/fees/EventTarget';
import { kinds } from '../../../law/cases/fees/types';
import { Button, Card, cn, FormField, Input, Select } from '../../../ui';
import { checkboxClass, MutedText, optionClass, SectionTitle } from '../shared';
import { FeeRetentionOptions } from './FeeRetentionOptions';
import { AccountSelect, Refusals, SelectField } from './FundsFields';
import { authorizationKindLabel, type ClientFundsProps } from './funds-types';
import { targetsOf } from './StatementFee';
import { amountId, asksFeeAnswer, type StatementBuilder } from './useStatementBuilder';

type Props = { props: ClientFundsProps; builder: StatementBuilder };
const money = formatFinanceCents;
/** An amount of the preview; a dash while the typed text is unclear, so that no total looks final. */
const known = (cents: bigint | null) => (cents === null ? '—' : money(cents.toString()));

function ReceiptSelection({ props, builder }: Props) {
    return (
        <fieldset className="space-y-2">
            <legend className="font-medium text-foreground">{text.receiptSelection}</legend>
            <div className="grid gap-2 sm:grid-cols-2">
                {props.receipts
                    .filter((receipt) => BigInt(receipt.balance_cents) > 0n)
                    .map((receipt) => (
                        <label key={receipt.id} className={optionClass}>
                            <input
                                className={checkboxClass}
                                type="checkbox"
                                checked={builder.selectedReceipts.includes(receipt.id)}
                                onChange={(event) => builder.toggleReceipt(receipt.id, event.target.checked)}
                            />
                            {receipt.client_name} ·{' '}
                            {text.originLabels[receipt.origin as keyof typeof text.originLabels] ?? receipt.origin} ·{' '}
                            {money(receipt.balance_cents)}
                        </label>
                    ))}
            </div>
        </fieldset>
    );
}

function ExpenseSelection({ builder }: { builder: StatementBuilder }) {
    const { eligibleExpenses } = builder;
    return (
        <fieldset className="space-y-2">
            <legend className="font-medium text-foreground">{text.clientExpenseSelection}</legend>
            {eligibleExpenses.length ? (
                <div className="grid gap-2 sm:grid-cols-2">
                    {eligibleExpenses.map((expense) => (
                        <label key={expense.id} className={optionClass}>
                            <input
                                className={checkboxClass}
                                type="checkbox"
                                checked={builder.selectedExpenses.includes(expense.id)}
                                onChange={(event) => builder.toggleExpense(expense.id, event.target.checked)}
                            />
                            {text.expenseLabel} #{expense.id} · {money(expense.amount_cents)}
                        </label>
                    ))}
                </div>
            ) : (
                <MutedText>{text.noEligibleExpenses}</MutedText>
            )}
        </fieldset>
    );
}

function AuthorizationUsedField({ builder }: { builder: StatementBuilder }) {
    const { statementForm: form } = builder;
    const onChange = (value: string) => {
        form.setData('authorization_id', value);
        if (value) form.setData('case_fee_agreement_id', '');
    };
    return (
        <SelectField
            label={text.authorizationUsed}
            required={builder.retentionBasisMissing}
            value={form.data.authorization_id}
            onChange={onChange}
        >
            <option value="">{text.selectIfRetained}</option>
            {builder.authorizationsForClient.map((authorization) => (
                <option key={authorization.id} value={authorization.id}>
                    {authorizationKindLabel(authorization.kind)} · {authorization.document_reference}
                </option>
            ))}
        </SelectField>
    );
}

function CaseFeeAgreementField({ builder }: { builder: StatementBuilder }) {
    const { statementForm: form, retentionAgreementsForSelection: agreements } = builder;
    const hint = `${agreements.length > 1 ? `${text.severalFeeAgreements} ` : ''}${text.caseFeeAgreementExplanation}`;
    const onChange = (value: string) => {
        form.setData('case_fee_agreement_id', value);
        if (value) form.setData('authorization_id', '');
    };
    return (
        <FormField id="case-fee-retention" label={text.caseFeeAgreementUsed} hint={hint}>
            <Select
                required={builder.retentionBasisMissing}
                value={form.data.case_fee_agreement_id}
                onChange={(event) => onChange(event.target.value)}
            >
                <option value="">{text.selectIfRetained}</option>
                {agreements.map((agreement) => (
                    <option key={agreement.id} value={agreement.id}>
                        {agreement.reference} · {kinds[agreement.fee_kind] ?? agreement.fee_kind} · v{agreement.version}{' '}
                        · {agreement.case_reference}
                    </option>
                ))}
            </Select>
        </FormField>
    );
}

type RetainedAmountProps = { builder: StatementBuilder; field: 'fee_brl' | 'tax_brl'; label: string };

/** The fee or the tax. The server answers on the cents, which the person never sees, so both answers show here. */
function RetainedAmount({ builder, field, label }: RetainedAmountProps) {
    const { statementForm: form } = builder;
    const serverErrors: Record<string, string | undefined> = form.errors;
    const error = form.errors[field] ?? serverErrors[field.replace('_brl', '_cents')];
    return (
        <FormField id={amountId(field)} label={label} error={error}>
            <Input
                inputMode="decimal"
                value={form.data[field]}
                onChange={(event) => form.setData(field, event.target.value)}
                onBlur={builder.checkAmounts}
            />
        </FormField>
    );
}

/** Which month or instalment the kept fee pays for, so that it is not billed again. */
function FeeAnswerField({ builder }: { builder: StatementBuilder }) {
    const { statementForm: form, feeChoices } = builder;
    if (!asksFeeAnswer(form, feeChoices)) return null;
    const serverErrors: Record<string, string | undefined> = form.errors;
    return (
        <EventTargetField
            sources={targetsOf(feeChoices)}
            value={form.data.fee_answer}
            onChange={(answer) => form.setData('fee_answer', answer)}
            error={serverErrors.fee_target}
        />
    );
}

function MoneyFields({ builder }: { builder: StatementBuilder }) {
    const { statementForm: form } = builder;
    return (
        <>
            <RetainedAmount builder={builder} field="fee_brl" label={text.feeRetained} />
            <FeeAnswerField builder={builder} />
            <AuthorizationUsedField builder={builder} />
            {builder.retentionAgreementsForSelection.length > 0 && <CaseFeeAgreementField builder={builder} />}
            <RetainedAmount builder={builder} field="tax_brl" label={text.taxRetained} />
            <FormField label={text.taxDescription}>
                <Input
                    maxLength={160}
                    value={form.data.tax_description}
                    onChange={(event) => form.setData('tax_description', event.target.value)}
                />
            </FormField>
        </>
    );
}

function TransferDateProofFields({ builder }: { builder: StatementBuilder }) {
    const { statementForm: form } = builder;
    return (
        <>
            <FormField label={text.transferDate} error={form.errors.transferred_on}>
                <Input
                    type="date"
                    required
                    value={form.data.transferred_on}
                    onChange={(event) => builder.setTransferDay(event.target.value)}
                />
            </FormField>
            <FormField label={text.proofReference} error={form.errors.proof_reference}>
                <Input
                    maxLength={120}
                    required
                    value={form.data.proof_reference}
                    onChange={(event) => form.setData('proof_reference', event.target.value)}
                />
            </FormField>
        </>
    );
}

function TransferFields({ props, builder }: Props) {
    const { statementForm: form } = builder;
    const onHolding = (value: string) => {
        form.setData('holding_account_id', value);
        builder.setHoldingAccount(value);
    };
    return (
        <>
            <AccountSelect
                label={text.custodyAccount}
                accounts={props.accounts}
                value={form.data.holding_account_id}
                onChange={onHolding}
                custody
                warnAccountId={builder.holdingAccount}
            />
            <AccountSelect
                label={text.companyAccount}
                accounts={props.accounts}
                value={form.data.firm_account_id}
                onChange={(value) => form.setData('firm_account_id', value)}
            />
            <AccountSelect
                label={text.destinationAccount}
                accounts={props.accounts}
                value={form.data.destination_account_id}
                onChange={(value) => form.setData('destination_account_id', value)}
            />
            <TransferDateProofFields builder={builder} />
        </>
    );
}

/** Live totals of the statement being built; the net amount can never be negative. */
function StatementSummary({ builder }: { builder: StatementBuilder }) {
    const { gross, fees, expenses, tax, net } = builder;
    const negative = net !== null && net < 0n;
    const tone = negative ? 'text-danger' : 'text-success';
    return (
        <div
            className="rounded-card border border-border bg-surface-subtle p-4 text-sm tabular-nums sm:col-span-2 lg:col-span-4"
            aria-live="polite"
        >
            <p>
                {text.gross}: <strong>{money(gross.toString())}</strong> · {text.fees}: <strong>{known(fees)}</strong> ·{' '}
                {text.expenses}: <strong>{money(expenses.toString())}</strong> · {text.taxes}:{' '}
                <strong>{known(tax)}</strong>
            </p>
            <p className={cn('mt-1 font-serif text-xl', net === null ? 'text-foreground' : tone)}>
                {text.netToPassOn}: {known(net)}
            </p>
            {net === null && <p className="mt-1 font-medium text-foreground">{text.checkAmounts}</p>}
            {negative && (
                <p role="alert" className="mt-1 font-medium text-danger">
                    {text.netCannotBeNegative}
                </p>
            )}
        </div>
    );
}

/** Refusals of these show at their field. */
const SHOWN = ['fee_brl', 'fee_cents', 'tax_brl', 'tax_cents', 'fee_target', 'transferred_on', 'proof_reference'];

/** "Prestação de contas" builder: pick receipts and expenses, set retentions, issue the statement. */
export function StatementBuilderSection({ props, builder }: Props) {
    const { statementForm, picked, net } = builder;
    return (
        <Card as="section" aria-labelledby="statement-heading" className="space-y-4 p-5">
            <SectionTitle id="statement-heading" size="lg">
                {text.statementBuilder}
            </SectionTitle>
            <MutedText>{text.statementExplanation}</MutedText>
            <ReceiptSelection props={props} builder={builder} />
            {builder.pickedClient && <ExpenseSelection builder={builder} />}
            <form onSubmit={builder.submitStatement} className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                <MoneyFields builder={builder} />
                <TransferFields props={props} builder={builder} />
                <FeeRetentionOptions builder={builder} />
                <StatementSummary builder={builder} />
                <Refusals errors={statementForm.errors} shown={SHOWN} />
                <Button
                    type="submit"
                    className="sm:col-span-2 sm:justify-self-start"
                    disabled={
                        statementForm.processing || builder.sending || !picked.length || (net !== null && net < 0n)
                    }
                >
                    {text.generateStatement}
                </Button>
            </form>
        </Card>
    );
}
