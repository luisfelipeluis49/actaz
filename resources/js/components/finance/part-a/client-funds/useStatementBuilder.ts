import { useForm } from '@inertiajs/react';
import { type FormEvent, useMemo, useState } from 'react';

import { clientFundsText as text } from '../../../../i18n/client-funds';
import { requiresClientFundAccountConfirmation } from '../../../../lib/client-fund-account-warning.js';
import { useSingleFlight } from '../../../../lib/useSingleFlight';
import { useConfirm } from '../../../ui';
import { optionalCents, UNCLEAR_AMOUNT } from '../../part-b/money';
import { type ClientFundsProps, type FeeTitle, path, type RetentionAgreement } from './funds-types';
import { answerOf, type FeeChoice } from './StatementFee';

type StatementData = {
    receipt_ids: number[];
    authorization_id: string;
    case_fee_agreement_id: string;
    fee_brl: string;
    expense_ids: number[];
    fee_title_ids: number[];
    confirm_free_standing_fee_retention: boolean;
    /** What a fee without a title stands for, as `targetsOf` codes it. */
    fee_answer: string;
    tax_brl: string;
    tax_description: string;
    holding_account_id: string;
    firm_account_id: string;
    destination_account_id: string;
    transferred_on: string;
    proof_reference: string;
};

function useStatementForm() {
    return useForm<StatementData>({
        receipt_ids: [],
        authorization_id: '',
        case_fee_agreement_id: '',
        fee_brl: '0,00',
        expense_ids: [],
        fee_title_ids: [],
        confirm_free_standing_fee_retention: false,
        fee_answer: '',
        tax_brl: '0,00',
        tax_description: '',
        holding_account_id: '',
        firm_account_id: '',
        destination_account_id: '',
        transferred_on: new Date().toISOString().slice(0, 10),
        proof_reference: '',
    });
}
export type StatementForm = ReturnType<typeof useStatementForm>;

/** Picked receipts and the client/case they share (null when mixed). */
function usePicked(props: ClientFundsProps, selectedReceipts: number[]) {
    const picked = useMemo(
        () => props.receipts.filter((receipt) => selectedReceipts.includes(receipt.id)),
        [props.receipts, selectedReceipts],
    );
    const pickedClient =
        picked.length && picked.every((receipt) => receipt.contact_id === picked[0].contact_id)
            ? picked[0].contact_id
            : null;
    const pickedCaseId =
        picked.length &&
        picked[0].legal_case_id !== null &&
        picked.every((receipt) => receipt.legal_case_id === picked[0].legal_case_id)
            ? picked[0].legal_case_id
            : null;
    const pickedSameCase =
        picked.length > 0 && picked.every((receipt) => receipt.legal_case_id === picked[0].legal_case_id);
    return { picked, pickedClient, pickedCaseId, pickedSameCase };
}

const optionalAmount = (typed: string) => {
    const cents = optionalCents(typed);
    return cents === null ? null : BigInt(cents);
};

/** BigInt money totals of the statement being built (i64 cents, never floats); null while an amount is unclear. */
function useStatementMoney(
    props: ClientFundsProps,
    form: StatementForm,
    selectedExpenses: number[],
    picked: ReturnType<typeof usePicked>,
) {
    const eligibleExpenses = props.expenses.filter((expense) => expense.contact_id === picked.pickedClient);
    const gross = picked.picked.reduce((sum, receipt) => sum + BigInt(receipt.balance_cents), 0n);
    const expenses = eligibleExpenses
        .filter((expense) => selectedExpenses.includes(expense.id))
        .reduce((sum, expense) => sum + BigInt(expense.amount_cents), 0n);
    const fees = optionalAmount(form.data.fee_brl);
    const tax = optionalAmount(form.data.tax_brl);
    const net = fees === null || tax === null ? null : gross - fees - expenses - tax;
    const retentionBasisMissing = fees !== 0n && !form.data.authorization_id && !form.data.case_fee_agreement_id;
    return { eligibleExpenses, gross, expenses, fees, tax, net, retentionBasisMissing };
}

const inForceOn = (day: string) => (agreement: RetentionAgreement) =>
    agreement.valid_from <= day && (agreement.valid_until === null || day < agreement.valid_until);

/** Money of a case pays the titles of that case and the invoices with work of it, as the server also checks. */
const settlesCase = (title: FeeTitle, caseId: number | null) =>
    title.legal_case_id === caseId ||
    (title.legal_case_id === null && caseId !== null && title.case_ids.includes(caseId));

/** Retention bases (authorizations, case fee agreements, fee titles) valid for the picked receipts. */
function useRetentionOptions(props: ClientFundsProps, form: StatementForm, picked: ReturnType<typeof usePicked>) {
    const { pickedClient, pickedCaseId, pickedSameCase } = picked;
    const authorizationsForClient = props.authorizations.filter(
        (authorization) => authorization.contact_id === pickedClient && !authorization.revoked,
    );
    const retentionAgreementsForSelection = props.retention_agreements
        .filter((agreement) => agreement.contact_id === pickedClient && agreement.legal_case_id === pickedCaseId)
        .filter(inForceOn(form.data.transferred_on));
    const feeTitlesForSelection = props.fee_titles.filter(
        (title) => pickedSameCase && title.contact_id === pickedClient && settlesCase(title, pickedCaseId),
    );
    // An authorization without a case is for every case of the client: money of one can pay the fee of another.
    const authorization = authorizationsForClient.find(({ id }) => id === Number(form.data.authorization_id));
    const onlyCaseId = form.data.case_fee_agreement_id ? pickedCaseId : (authorization?.legal_case_id ?? null);
    const feeChoices = props.fee_choices.filter((choice) =>
        onlyCaseId === null
            ? pickedSameCase &&
              (choice.case_id === pickedCaseId || (pickedClient !== null && choice.contact_ids.includes(pickedClient)))
            : choice.case_id === onlyCaseId,
    );
    return { authorizationsForClient, retentionAgreementsForSelection, feeTitlesForSelection, feeChoices };
}

type Selection = {
    selectedReceipts: number[];
    setSelectedReceipts: (ids: number[]) => void;
    selectedExpenses: number[];
    setSelectedExpenses: (ids: number[]) => void;
};

const AMOUNTS = ['fee_brl', 'tax_brl'] as const;

export const amountId = (field: (typeof AMOUNTS)[number]) => `statement-${field}`;

/** Marks the fee and the tax that cannot be read, and returns them. */
function checkAmounts(form: StatementForm) {
    const unclear = AMOUNTS.filter((field) => optionalCents(form.data[field]) === null);
    form.clearErrors(...AMOUNTS);
    for (const field of unclear) form.setError(field, UNCLEAR_AMOUNT);
    return unclear;
}

/** The question is only about a fee that settles no title. */
export const asksFeeAnswer = (form: StatementForm, choices: FeeChoice[]) =>
    choices.length > 0 && optionalAmount(form.data.fee_brl) !== 0n && form.data.fee_title_ids.length === 0;

function postStatement(form: StatementForm, selection: Selection, onFinish: () => void) {
    form.transform(({ fee_answer: answer, ...data }) => ({
        ...data,
        ...answerOf(answer),
        fee_cents: optionalCents(data.fee_brl),
        tax_cents: optionalCents(data.tax_brl),
        authorization_id: data.authorization_id ? Number(data.authorization_id) : null,
        case_fee_agreement_id: data.case_fee_agreement_id ? Number(data.case_fee_agreement_id) : null,
        fee_title_ids: form.data.fee_title_ids,
        confirm_free_standing_fee_retention: data.confirm_free_standing_fee_retention,
        receipt_ids: selection.selectedReceipts,
        expense_ids: selection.selectedExpenses,
    }));
    form.post(`${path}/prestacoes`, { onFinish });
}

/** Asks first when the money sits in a bank or cash account, then sends the statement once. */
function useStatementSubmit(props: ClientFundsProps, form: StatementForm, selection: Selection) {
    const confirm = useConfirm();
    const { run, sending } = useSingleFlight();
    const askAccount = () =>
        confirm({
            title: 'Confirmar a conta dos valores?',
            description: text.statementAccountConfirmation,
            confirmLabel: text.generateStatement,
        });
    const submitStatement = (event: FormEvent) => {
        event.preventDefault();
        const [unclear] = checkAmounts(form);
        if (unclear) {
            document.getElementById(amountId(unclear))?.focus();
            return;
        }
        const account = props.accounts.find((item) => item.id === Number(form.data.holding_account_id));
        const needsConfirmation = account && requiresClientFundAccountConfirmation(account.kind);
        void run((done) => postStatement(form, selection, done), needsConfirmation ? askAccount : undefined);
    };
    return { submitStatement, sending, checkAmounts: () => void checkAmounts(form) };
}

function useStatementActions(props: ClientFundsProps, form: StatementForm, selection: Selection) {
    const { selectedReceipts, setSelectedReceipts, selectedExpenses, setSelectedExpenses } = selection;
    const submit = useStatementSubmit(props, form, selection);
    function toggleReceipt(id: number, checked: boolean) {
        const next = checked ? [...selectedReceipts, id] : selectedReceipts.filter((item) => item !== id);
        setSelectedReceipts(next);
        setSelectedExpenses([]);
        form.setData('receipt_ids', next);
        form.setData('authorization_id', '');
        form.setData('case_fee_agreement_id', '');
        form.setData('fee_title_ids', []);
        form.setData('confirm_free_standing_fee_retention', false);
        form.setData('fee_answer', '');
    }
    /** The agreement that was picked can be out of force on the new day. */
    function setTransferDay(day: string) {
        const picked = props.retention_agreements.find(({ id }) => id === Number(form.data.case_fee_agreement_id));
        form.setData('transferred_on', day);
        if (picked && !inForceOn(day)(picked)) form.setData('case_fee_agreement_id', '');
    }
    function toggleExpense(id: number, checked: boolean) {
        const next = checked ? [...selectedExpenses, id] : selectedExpenses.filter((item) => item !== id);
        setSelectedExpenses(next);
        form.setData('expense_ids', next);
    }
    return { ...submit, toggleReceipt, toggleExpense, setTransferDay };
}

/**
 * State of the statement (prestação de contas) builder. Shared by the receipt form (fee-title
 * retention options) and the builder section, exactly as in the original single-file page.
 */
export function useStatementBuilder(props: ClientFundsProps) {
    const [selectedReceipts, setSelectedReceipts] = useState<number[]>([]);
    const [selectedExpenses, setSelectedExpenses] = useState<number[]>([]);
    const [holdingAccount, setHoldingAccount] = useState('');
    const statementForm = useStatementForm();
    const picked = usePicked(props, selectedReceipts);
    const money = useStatementMoney(props, statementForm, selectedExpenses, picked);
    const options = useRetentionOptions(props, statementForm, picked);
    const selection = { selectedReceipts, setSelectedReceipts, selectedExpenses, setSelectedExpenses };
    const actions = useStatementActions(props, statementForm, selection);
    return {
        ...selection,
        ...picked,
        ...money,
        ...options,
        ...actions,
        statementForm,
        holdingAccount,
        setHoldingAccount,
    };
}
export type StatementBuilder = ReturnType<typeof useStatementBuilder>;
