import { Head, Link, router, useForm } from '@inertiajs/react';
import { useMemo, useState, type FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatFinanceCents } from '../../../i18n/finance-money.js';
import { clientFundsText as text } from '../../../i18n/client-funds';
import { requiresClientFundAccountConfirmation } from '../../../lib/client-fund-account-warning.js';

type Receipt = {
    id: number;
    contact_id: number;
    client_name: string;
    legal_case_id: number | null;
    case_reference: string | null;
    origin: string;
    gross_cents: string;
    balance_cents: string;
    cleared_on: string;
    description: string;
    warning_on: string;
    critical_on: string;
    deadline_status: string;
};
type Balance = { contact_id: number; client_name: string; balance_cents: string; receipt_count: number };
type Statement = {
    id: number;
    year: number;
    number: number;
    contact_id: number;
    client_name: string;
    gross_cents: string;
    fees_cents: string;
    expenses_cents: string;
    tax_cents: string;
    net_cents: string;
    transferred_on: string;
    proof_reference: string;
    tax_description: string | null;
    reversed: boolean;
};
type Authorization = {
    id: number;
    contact_id: number;
    client_name: string;
    legal_case_id: number | null;
    kind: string;
    document_reference: string;
    clause: string | null;
    signed_on: string | null;
    revoked: boolean;
};
type RetentionAgreement = {
    id: number;
    legal_case_id: number;
    contact_id: number;
    version: number;
    case_reference: string;
    reference: string;
};
type Client = { id: number; name: string };
type Case = { id: number; contact_id: number | null; reference: string };
type Account = { id: number; name: string; kind: string; active: boolean };
type Expense = { id: number; contact_id: number; client_name: string; amount_cents: string };
type FeeTitle = { id: number; contact_id: number; legal_case_id: number | null; outstanding_cents: string };
type Props = {
    firm: { name: string };
    receipts: Receipt[];
    balances: Balance[];
    statements: Statement[];
    authorizations: Authorization[];
    retention_agreements: RetentionAgreement[];
    fee_titles: FeeTitle[];
    clients: Client[];
    cases: Case[];
    accounts: Account[];
    expenses: Expense[];
    bank_details: [number, string][];
    can_manage: boolean;
};

const path = '/erp/financeiro/valores-de-terceiros';
const field = 'grid gap-1 text-sm font-medium';
const control = 'min-h-11 rounded-md border border-slate-300 bg-white px-3 py-2 text-sm font-normal';
const button =
    'inline-flex min-h-11 items-center justify-center rounded-md bg-slate-900 px-4 py-2 text-sm font-semibold text-white hover:bg-slate-700 disabled:opacity-50';
const secondary =
    'inline-flex min-h-10 items-center justify-center rounded-md border border-slate-300 px-3 py-2 text-sm font-semibold hover:bg-slate-100';
const table = 'min-w-[760px] w-full text-left text-sm';
const money = formatFinanceCents;

function centsFromBrl(value: string): string {
    const normalized = value.trim().replace(/\./g, '').replace(',', '.');
    if (!/^\d+(\.\d{0,2})?$/.test(normalized)) return '0';
    const [whole, fraction = ''] = normalized.split('.');
    return (BigInt(whole) * 100n + BigInt(fraction.padEnd(2, '0'))).toString();
}

function TableWrap({ label, children }: { label: string; children: React.ReactNode }) {
    return (
        <div
            role="region"
            aria-label={label}
            tabIndex={0}
            className="overflow-x-auto rounded-lg border border-slate-200"
        >
            {children}
        </div>
    );
}

export default function ClientFundsPage(props: Props) {
    const [receiptAccount, setReceiptAccount] = useState('');
    const [holdingAccount, setHoldingAccount] = useState('');
    const [selectedReceipts, setSelectedReceipts] = useState<number[]>([]);
    const [selectedExpenses, setSelectedExpenses] = useState<number[]>([]);
    const [bankClient, setBankClient] = useState('');
    const [bankInput, setBankInput] = useState('');
    const bankMap = new Map(props.bank_details);
    const receiptForm = useForm({
        contact_id: '',
        legal_case_id: '',
        account_id: '',
        origin: 'levantamento',
        gross_brl: '',
        cleared_on: new Date().toISOString().slice(0, 10),
        description: '',
    });
    const authorizationForm = useForm({
        contact_id: '',
        legal_case_id: '',
        kind: 'clausula_contratual',
        document_reference: '',
        clause: '',
        signed_on: '',
    });
    const statementForm = useForm({
        receipt_ids: [] as number[],
        authorization_id: '',
        case_fee_agreement_id: '',
        fee_brl: '0,00',
        expense_ids: [] as number[],
        fee_title_ids: [] as number[],
        confirm_free_standing_fee_retention: false,
        tax_brl: '0,00',
        tax_description: '',
        holding_account_id: '',
        firm_account_id: '',
        destination_account_id: '',
        transferred_on: new Date().toISOString().slice(0, 10),
        proof_reference: '',
    });
    const bankForm = useForm({ details: '' });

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
    const eligibleExpenses = props.expenses.filter((expense) => expense.contact_id === pickedClient);
    const gross = picked.reduce((sum, receipt) => sum + BigInt(receipt.balance_cents), 0n);
    const expenses = eligibleExpenses
        .filter((expense) => selectedExpenses.includes(expense.id))
        .reduce((sum, expense) => sum + BigInt(expense.amount_cents), 0n);
    const fees = BigInt(centsFromBrl(statementForm.data.fee_brl));
    const tax = BigInt(centsFromBrl(statementForm.data.tax_brl));
    const net = gross - fees - expenses - tax;
    const retentionBasisMissing =
        fees > 0n && !statementForm.data.authorization_id && !statementForm.data.case_fee_agreement_id;
    const authorizationsForClient = props.authorizations.filter(
        (authorization) => authorization.contact_id === pickedClient && !authorization.revoked,
    );
    const retentionAgreementsForSelection = props.retention_agreements.filter(
        (agreement) => agreement.contact_id === pickedClient && agreement.legal_case_id === pickedCaseId,
    );
    const pickedSameCase =
        picked.length > 0 && picked.every((receipt) => receipt.legal_case_id === picked[0].legal_case_id);
    const feeTitlesForSelection = props.fee_titles.filter(
        (title) =>
            pickedSameCase && title.contact_id === pickedClient && title.legal_case_id === picked[0]?.legal_case_id,
    );

    function submitReceipt(event: FormEvent) {
        event.preventDefault();
        const account = props.accounts.find((item) => item.id === Number(receiptForm.data.account_id));
        if (account && requiresClientFundAccountConfirmation(account.kind) && !window.confirm(text.receiptConfirmation))
            return;
        receiptForm.transform((data) => ({
            ...data,
            legal_case_id: data.legal_case_id ? Number(data.legal_case_id) : null,
            gross_cents: centsFromBrl(data.gross_brl),
        }));
        receiptForm.post(`${path}/recebimentos`);
    }
    function submitAuthorization(event: FormEvent) {
        event.preventDefault();
        authorizationForm.transform((data) => ({
            ...data,
            legal_case_id: data.legal_case_id ? Number(data.legal_case_id) : null,
            clause: data.kind === 'clausula_contratual' ? data.clause : null,
            signed_on: data.kind === 'autorizacao_especial' ? data.signed_on : null,
        }));
        authorizationForm.post(`${path}/autorizacoes`);
    }
    function submitStatement(event: FormEvent) {
        event.preventDefault();
        const account = props.accounts.find((item) => item.id === Number(statementForm.data.holding_account_id));
        if (
            account &&
            requiresClientFundAccountConfirmation(account.kind) &&
            !window.confirm(text.statementAccountConfirmation)
        )
            return;
        statementForm.transform((data) => ({
            ...data,
            fee_cents: centsFromBrl(data.fee_brl),
            tax_cents: centsFromBrl(data.tax_brl),
            authorization_id: data.authorization_id ? Number(data.authorization_id) : null,
            case_fee_agreement_id: data.case_fee_agreement_id ? Number(data.case_fee_agreement_id) : null,
            fee_title_ids: statementForm.data.fee_title_ids,
            confirm_free_standing_fee_retention: data.confirm_free_standing_fee_retention,
            receipt_ids: selectedReceipts,
            expense_ids: selectedExpenses,
        }));
        statementForm.post(`${path}/prestacoes`);
    }
    function toggleReceipt(id: number, checked: boolean) {
        const next = checked ? [...selectedReceipts, id] : selectedReceipts.filter((item) => item !== id);
        setSelectedReceipts(next);
        setSelectedExpenses([]);
        statementForm.setData('receipt_ids', next);
        statementForm.setData('authorization_id', '');
        statementForm.setData('case_fee_agreement_id', '');
        statementForm.setData('fee_title_ids', []);
        statementForm.setData('confirm_free_standing_fee_retention', false);
    }
    function toggleExpense(id: number, checked: boolean) {
        const next = checked ? [...selectedExpenses, id] : selectedExpenses.filter((item) => item !== id);
        setSelectedExpenses(next);
        statementForm.setData('expense_ids', next);
    }
    function submitBank(event: FormEvent) {
        event.preventDefault();
        if (!bankClient) return;
        bankForm.setData('details', bankInput);
        router.post(`${path}/clientes/${bankClient}/dados-bancarios`, { details: bankInput });
    }

    return (
        <ErpLayout firmName={props.firm.name} title={text.title} compact>
            <Head title={`${text.title} · ${props.firm.name}`} />
            <main className="mx-auto max-w-7xl space-y-8">
                <header className="space-y-2">
                    <p className="text-sm text-slate-600">{text.finance}</p>
                    <h1 className="text-2xl font-semibold">{text.title}</h1>
                    <p className="max-w-3xl text-sm text-slate-700">{text.liabilityHint}</p>
                    <nav aria-label={text.financeNavigation} className="flex flex-wrap gap-2 pt-2">
                        <Link className={secondary} href="/erp/financeiro">
                            {text.finance}
                        </Link>
                        <Link className={secondary} href="/erp/financeiro/despesas">
                            {text.expensesNavigation}
                        </Link>
                        <a className={secondary} href={`${path}/prestacoes.csv`}>
                            {text.downloadCsv}
                        </a>
                    </nav>
                </header>

                <section aria-labelledby="balances-heading" className="space-y-3">
                    <h2 id="balances-heading" className="text-lg font-semibold">
                        {text.balances}
                    </h2>
                    {props.balances.length ? (
                        <TableWrap label={text.tableLabels.balances}>
                            <table className={table}>
                                <thead>
                                    <tr>
                                        <th className="p-3">{text.client}</th>
                                        <th className="p-3">{text.tableLabels.receipts}</th>
                                        <th className="p-3">{text.tableLabels.clientBalance}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {props.balances.map((balance) => (
                                        <tr key={balance.contact_id} className="border-t">
                                            <th scope="row" className="p-3 font-medium">
                                                {balance.client_name}
                                            </th>
                                            <td className="p-3">{balance.receipt_count}</td>
                                            <td className="p-3 font-semibold">{money(balance.balance_cents)}</td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </TableWrap>
                    ) : (
                        <p className="rounded-lg border border-slate-200 bg-white p-4 text-sm">{text.noBalance}</p>
                    )}
                </section>

                {props.can_manage && (
                    <section
                        aria-labelledby="receipt-heading"
                        className="space-y-3 rounded-xl border border-slate-200 bg-white p-5"
                    >
                        <h2 id="receipt-heading" className="text-lg font-semibold">
                            {text.receipt}
                        </h2>
                        <form onSubmit={submitReceipt} className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                            <label className={field}>
                                {text.client}
                                <select
                                    className={control}
                                    required
                                    value={receiptForm.data.contact_id}
                                    onChange={(event) => receiptForm.setData('contact_id', event.target.value)}
                                >
                                    <option value="">{text.select}</option>
                                    {props.clients.map((client) => (
                                        <option key={client.id} value={client.id}>
                                            {client.name}
                                        </option>
                                    ))}
                                </select>
                            </label>
                            {fees > 0n && feeTitlesForSelection.length > 0 && (
                                <fieldset className="grid gap-2 sm:col-span-2">
                                    <legend className="text-sm font-medium">{text.retentionTitles}</legend>
                                    {feeTitlesForSelection.map((title) => (
                                        <label key={title.id} className="flex items-center gap-2 text-sm">
                                            <input
                                                type="checkbox"
                                                checked={statementForm.data.fee_title_ids.includes(title.id)}
                                                onChange={(event) => {
                                                    const next = event.target.checked
                                                        ? [...statementForm.data.fee_title_ids, title.id]
                                                        : statementForm.data.fee_title_ids.filter(
                                                              (id) => id !== title.id,
                                                          );
                                                    statementForm.setData('fee_title_ids', next);
                                                    if (next.length)
                                                        statementForm.setData(
                                                            'confirm_free_standing_fee_retention',
                                                            false,
                                                        );
                                                }}
                                            />
                                            {text.feeTitleLabel(title.id)} · {money(title.outstanding_cents)}
                                        </label>
                                    ))}
                                </fieldset>
                            )}
                            {fees > 0n && feeTitlesForSelection.length === 0 && (
                                <label className="flex items-start gap-2 text-sm sm:col-span-2">
                                    <input
                                        type="checkbox"
                                        checked={statementForm.data.confirm_free_standing_fee_retention}
                                        onChange={(event) =>
                                            statementForm.setData(
                                                'confirm_free_standing_fee_retention',
                                                event.target.checked,
                                            )
                                        }
                                    />
                                    <span>{text.confirmFreeStanding}</span>
                                </label>
                            )}
                            <label className={field}>
                                {text.caseOptional}
                                <select
                                    className={control}
                                    value={receiptForm.data.legal_case_id}
                                    onChange={(event) => receiptForm.setData('legal_case_id', event.target.value)}
                                >
                                    <option value="">{text.noCase}</option>
                                    {props.cases
                                        .filter((item) => item.contact_id === Number(receiptForm.data.contact_id))
                                        .map((item) => (
                                            <option key={item.id} value={item.id}>
                                                {item.reference}
                                            </option>
                                        ))}
                                </select>
                            </label>
                            <label className={field}>
                                {text.origin}
                                <select
                                    className={control}
                                    value={receiptForm.data.origin}
                                    onChange={(event) => receiptForm.setData('origin', event.target.value)}
                                >
                                    <option value="levantamento">{text.originLabels.levantamento}</option>
                                    <option value="acordo">{text.originLabels.acordo}</option>
                                    <option value="deposito">{text.originLabels.deposito}</option>
                                    <option value="reembolso_parte_contraria">
                                        {text.originLabels.reembolso_parte_contraria}
                                    </option>
                                    <option value="outro">{text.originLabels.outro}</option>
                                </select>
                            </label>
                            <label className={field}>
                                {text.receivedAmount}
                                <input
                                    className={control}
                                    inputMode="decimal"
                                    placeholder="0,00"
                                    required
                                    value={receiptForm.data.gross_brl}
                                    onChange={(event) => receiptForm.setData('gross_brl', event.target.value)}
                                />
                            </label>
                            <label className={field}>
                                {text.clearedOn}
                                <input
                                    className={control}
                                    type="date"
                                    required
                                    value={receiptForm.data.cleared_on}
                                    onChange={(event) => receiptForm.setData('cleared_on', event.target.value)}
                                />
                            </label>
                            <label className={`${field} sm:col-span-2`}>
                                {text.custodyAccount}
                                <select
                                    className={control}
                                    required
                                    value={receiptForm.data.account_id}
                                    onChange={(event) => {
                                        receiptForm.setData('account_id', event.target.value);
                                        setReceiptAccount(event.target.value);
                                    }}
                                >
                                    <option value="">{text.select}</option>
                                    {props.accounts
                                        .filter((account) => account.active)
                                        .map((account) => (
                                            <option key={account.id} value={account.id}>
                                                {account.name} ·{' '}
                                                {
                                                    text.accountKindLabels[
                                                        account.kind as keyof typeof text.accountKindLabels
                                                    ]
                                                }
                                            </option>
                                        ))}
                                </select>
                                {requiresClientFundAccountConfirmation(
                                    props.accounts.find((account) => account.id === Number(receiptAccount))?.kind ?? '',
                                ) && <span className="font-normal text-amber-800">{text.transitAccountWarning}</span>}
                            </label>
                            <label className={`${field} sm:col-span-2`}>
                                {text.description}
                                <input
                                    className={control}
                                    maxLength={240}
                                    required
                                    value={receiptForm.data.description}
                                    onChange={(event) => receiptForm.setData('description', event.target.value)}
                                />
                            </label>
                            <button className={button} disabled={receiptForm.processing}>
                                {text.registerReceipt}
                            </button>
                        </form>
                    </section>
                )}

                <section aria-labelledby="receipts-heading" className="space-y-3">
                    <h2 id="receipts-heading" className="text-lg font-semibold">
                        {text.receiptList}
                    </h2>
                    <TableWrap label={text.tableLabels.receiptList}>
                        <table className={table}>
                            <caption className="sr-only">{text.tableLabels.receiptCaption}</caption>
                            <thead>
                                <tr>
                                    <th className="p-3">{text.client}</th>
                                    <th className="p-3">{text.tableLabels.case}</th>
                                    <th className="p-3">{text.origin}</th>
                                    <th className="p-3">{text.tableLabels.creditDate}</th>
                                    <th className="p-3">{text.tableLabels.received}</th>
                                    <th className="p-3">{text.tableLabels.balance}</th>
                                    <th className="p-3">{text.tableLabels.passOnDeadline}</th>
                                    <th className="p-3">{text.tableLabels.status}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {props.receipts.map((receipt) => (
                                    <tr key={receipt.id} className="border-t">
                                        <th scope="row" className="p-3 font-medium">
                                            {receipt.client_name}
                                        </th>
                                        <td className="p-3">{receipt.case_reference ?? '—'}</td>
                                        <td className="p-3">
                                            {text.originLabels[receipt.origin as keyof typeof text.originLabels] ??
                                                receipt.origin.replaceAll('_', ' ')}
                                        </td>
                                        <td className="p-3">{receipt.cleared_on}</td>
                                        <td className="p-3">{money(receipt.gross_cents)}</td>
                                        <td className="p-3">{money(receipt.balance_cents)}</td>
                                        <td className="p-3">
                                            <span className="block">
                                                {text.tableLabels.warning}: {receipt.warning_on}
                                            </span>
                                            <span>
                                                {text.tableLabels.critical}: {receipt.critical_on}
                                            </span>
                                        </td>
                                        <td className="p-3">
                                            <span
                                                className={`inline-flex rounded-full px-2.5 py-1 text-xs font-semibold ${receipt.deadline_status === 'critico' ? 'bg-red-100 text-red-800' : receipt.deadline_status === 'atencao' ? 'bg-amber-100 text-amber-900' : 'bg-emerald-100 text-emerald-800'}`}
                                            >
                                                {receipt.deadline_status === 'critico'
                                                    ? text.tableLabels.critical
                                                    : receipt.deadline_status === 'atencao'
                                                      ? text.tableLabels.warning
                                                      : receipt.deadline_status === 'repassado'
                                                        ? text.tableLabels.passedOn
                                                        : text.tableLabels.onTime}
                                            </span>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </TableWrap>
                </section>

                {props.can_manage && (
                    <section
                        aria-labelledby="authorization-heading"
                        className="space-y-4 rounded-xl border border-slate-200 bg-white p-5"
                    >
                        <h2 id="authorization-heading" className="text-lg font-semibold">
                            {text.authorizations}
                        </h2>
                        <p className="text-sm text-slate-700">{text.authorizationExplanation}</p>
                        <form onSubmit={submitAuthorization} className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                            <label className={field}>
                                {text.client}
                                <select
                                    className={control}
                                    required
                                    value={authorizationForm.data.contact_id}
                                    onChange={(event) => authorizationForm.setData('contact_id', event.target.value)}
                                >
                                    <option value="">{text.select}</option>
                                    {props.clients.map((client) => (
                                        <option key={client.id} value={client.id}>
                                            {client.name}
                                        </option>
                                    ))}
                                </select>
                            </label>
                            <label className={field}>
                                {text.caseOptional}
                                <select
                                    className={control}
                                    value={authorizationForm.data.legal_case_id}
                                    onChange={(event) => authorizationForm.setData('legal_case_id', event.target.value)}
                                >
                                    <option value="">{text.allClientCases}</option>
                                    {props.cases
                                        .filter((item) => item.contact_id === Number(authorizationForm.data.contact_id))
                                        .map((item) => (
                                            <option key={item.id} value={item.id}>
                                                {item.reference}
                                            </option>
                                        ))}
                                </select>
                            </label>
                            <label className={field}>
                                {text.authorizationType}
                                <select
                                    className={control}
                                    value={authorizationForm.data.kind}
                                    onChange={(event) => authorizationForm.setData('kind', event.target.value)}
                                >
                                    <option value="clausula_contratual">
                                        {text.authorizationTypeLabels.clausula_contratual}
                                    </option>
                                    <option value="autorizacao_especial">{text.signedSpecialAuthorization}</option>
                                </select>
                            </label>
                            <label className={field}>
                                {text.documentReference}
                                <input
                                    className={control}
                                    maxLength={160}
                                    required
                                    value={authorizationForm.data.document_reference}
                                    onChange={(event) =>
                                        authorizationForm.setData('document_reference', event.target.value)
                                    }
                                />
                            </label>
                            {authorizationForm.data.kind === 'clausula_contratual' ? (
                                <label className={`${field} sm:col-span-2`}>
                                    {text.clauseText}
                                    <textarea
                                        className={control}
                                        maxLength={500}
                                        rows={3}
                                        required
                                        value={authorizationForm.data.clause}
                                        onChange={(event) => authorizationForm.setData('clause', event.target.value)}
                                    />
                                </label>
                            ) : (
                                <label className={field}>
                                    {text.signedDate}
                                    <input
                                        className={control}
                                        type="date"
                                        required
                                        value={authorizationForm.data.signed_on}
                                        onChange={(event) => authorizationForm.setData('signed_on', event.target.value)}
                                    />
                                </label>
                            )}
                            <button className={button} disabled={authorizationForm.processing}>
                                {text.registerAuthorization}
                            </button>
                        </form>
                        <TableWrap label={text.tableLabels.authorizationList}>
                            <table className={table}>
                                <thead>
                                    <tr>
                                        <th className="p-3">{text.client}</th>
                                        <th className="p-3">{text.authorizationType}</th>
                                        <th className="p-3">{text.documentReference}</th>
                                        <th className="p-3">
                                            {text.clauseText} / {text.signedDate}
                                        </th>
                                        <th className="p-3">{text.tableLabels.status}</th>
                                        <th className="p-3">{text.action}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {props.authorizations.map((authorization) => (
                                        <tr key={authorization.id} className="border-t">
                                            <th scope="row" className="p-3">
                                                {authorization.client_name}
                                            </th>
                                            <td className="p-3">
                                                {
                                                    text.authorizationTypeLabels[
                                                        authorization.kind as keyof typeof text.authorizationTypeLabels
                                                    ]
                                                }
                                            </td>
                                            <td className="p-3">{authorization.document_reference}</td>
                                            <td className="p-3">{authorization.clause ?? authorization.signed_on}</td>
                                            <td className="p-3">{authorization.revoked ? text.revoked : text.valid}</td>
                                            <td className="p-3">
                                                {!authorization.revoked && (
                                                    <button
                                                        className={secondary}
                                                        type="button"
                                                        onClick={() =>
                                                            router.post(
                                                                `${path}/autorizacoes/${authorization.id}/revogar`,
                                                            )
                                                        }
                                                    >
                                                        {text.revoke}
                                                    </button>
                                                )}
                                            </td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </TableWrap>
                    </section>
                )}

                {props.can_manage && (
                    <section
                        aria-labelledby="statement-heading"
                        className="space-y-4 rounded-xl border border-slate-200 bg-white p-5"
                    >
                        <h2 id="statement-heading" className="text-lg font-semibold">
                            {text.statementBuilder}
                        </h2>
                        <p className="text-sm text-slate-700">{text.statementExplanation}</p>
                        <fieldset className="space-y-2">
                            <legend className="font-medium">{text.receiptSelection}</legend>
                            <div className="grid gap-2 sm:grid-cols-2">
                                {props.receipts
                                    .filter((receipt) => BigInt(receipt.balance_cents) > 0n)
                                    .map((receipt) => (
                                        <label
                                            key={receipt.id}
                                            className="flex min-h-11 items-center gap-3 rounded border border-slate-200 p-3 text-sm"
                                        >
                                            <input
                                                type="checkbox"
                                                checked={selectedReceipts.includes(receipt.id)}
                                                onChange={(event) => toggleReceipt(receipt.id, event.target.checked)}
                                            />
                                            {receipt.client_name} ·{' '}
                                            {text.originLabels[receipt.origin as keyof typeof text.originLabels] ??
                                                receipt.origin}{' '}
                                            · {money(receipt.balance_cents)}
                                        </label>
                                    ))}
                            </div>
                        </fieldset>
                        {pickedClient && (
                            <fieldset className="space-y-2">
                                <legend className="font-medium">{text.clientExpenseSelection}</legend>
                                {eligibleExpenses.length ? (
                                    <div className="grid gap-2 sm:grid-cols-2">
                                        {eligibleExpenses.map((expense) => (
                                            <label
                                                key={expense.id}
                                                className="flex min-h-11 items-center gap-3 rounded border border-slate-200 p-3 text-sm"
                                            >
                                                <input
                                                    type="checkbox"
                                                    checked={selectedExpenses.includes(expense.id)}
                                                    onChange={(event) =>
                                                        toggleExpense(expense.id, event.target.checked)
                                                    }
                                                />
                                                {text.expenseLabel} #{expense.id} · {money(expense.amount_cents)}
                                            </label>
                                        ))}
                                    </div>
                                ) : (
                                    <p className="text-sm text-slate-600">{text.noEligibleExpenses}</p>
                                )}
                            </fieldset>
                        )}
                        <form onSubmit={submitStatement} className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                            <label className={field}>
                                {text.feeRetained}
                                <input
                                    className={control}
                                    inputMode="decimal"
                                    value={statementForm.data.fee_brl}
                                    onChange={(event) => statementForm.setData('fee_brl', event.target.value)}
                                />
                            </label>
                            <label className={field}>
                                {text.authorizationUsed}
                                <select
                                    className={control}
                                    required={retentionBasisMissing}
                                    value={statementForm.data.authorization_id}
                                    onChange={(event) => {
                                        statementForm.setData('authorization_id', event.target.value);
                                        if (event.target.value) statementForm.setData('case_fee_agreement_id', '');
                                    }}
                                >
                                    <option value="">{text.selectIfRetained}</option>
                                    {authorizationsForClient.map((authorization) => (
                                        <option key={authorization.id} value={authorization.id}>
                                            {
                                                text.authorizationTypeLabels[
                                                    authorization.kind as keyof typeof text.authorizationTypeLabels
                                                ]
                                            }{' '}
                                            · {authorization.document_reference}
                                        </option>
                                    ))}
                                </select>
                            </label>
                            {retentionAgreementsForSelection.length > 0 && (
                                <label className={field}>
                                    {text.caseFeeAgreementUsed}
                                    <select
                                        className={control}
                                        required={retentionBasisMissing}
                                        aria-describedby="case-fee-retention-help"
                                        value={statementForm.data.case_fee_agreement_id}
                                        onChange={(event) => {
                                            statementForm.setData('case_fee_agreement_id', event.target.value);
                                            if (event.target.value) statementForm.setData('authorization_id', '');
                                        }}
                                    >
                                        <option value="">{text.selectIfRetained}</option>
                                        {retentionAgreementsForSelection.map((agreement) => (
                                            <option key={agreement.id} value={agreement.id}>
                                                {agreement.reference} · v{agreement.version} ·{' '}
                                                {agreement.case_reference}
                                            </option>
                                        ))}
                                    </select>
                                    <span id="case-fee-retention-help" className="font-normal text-slate-600">
                                        {text.caseFeeAgreementExplanation}
                                    </span>
                                </label>
                            )}
                            <label className={field}>
                                {text.taxRetained}
                                <input
                                    className={control}
                                    inputMode="decimal"
                                    value={statementForm.data.tax_brl}
                                    onChange={(event) => statementForm.setData('tax_brl', event.target.value)}
                                />
                            </label>
                            <label className={field}>
                                {text.taxDescription}
                                <input
                                    className={control}
                                    maxLength={160}
                                    value={statementForm.data.tax_description}
                                    onChange={(event) => statementForm.setData('tax_description', event.target.value)}
                                />
                            </label>
                            <label className={field}>
                                {text.custodyAccount}
                                <select
                                    className={control}
                                    required
                                    value={statementForm.data.holding_account_id}
                                    onChange={(event) => {
                                        statementForm.setData('holding_account_id', event.target.value);
                                        setHoldingAccount(event.target.value);
                                    }}
                                >
                                    <option value="">{text.select}</option>
                                    {props.accounts
                                        .filter((account) => account.active)
                                        .map((account) => (
                                            <option key={account.id} value={account.id}>
                                                {account.name} ·{' '}
                                                {
                                                    text.accountKindLabels[
                                                        account.kind as keyof typeof text.accountKindLabels
                                                    ]
                                                }
                                            </option>
                                        ))}
                                </select>
                                {requiresClientFundAccountConfirmation(
                                    props.accounts.find((account) => account.id === Number(holdingAccount))?.kind ?? '',
                                ) && <span className="font-normal text-amber-800">{text.transitAccountWarning}</span>}
                            </label>
                            <label className={field}>
                                {text.companyAccount}
                                <select
                                    className={control}
                                    required
                                    value={statementForm.data.firm_account_id}
                                    onChange={(event) => statementForm.setData('firm_account_id', event.target.value)}
                                >
                                    <option value="">{text.select}</option>
                                    {props.accounts
                                        .filter((account) => account.active)
                                        .map((account) => (
                                            <option key={account.id} value={account.id}>
                                                {account.name}
                                            </option>
                                        ))}
                                </select>
                            </label>
                            <label className={field}>
                                {text.destinationAccount}
                                <select
                                    className={control}
                                    required
                                    value={statementForm.data.destination_account_id}
                                    onChange={(event) =>
                                        statementForm.setData('destination_account_id', event.target.value)
                                    }
                                >
                                    <option value="">{text.select}</option>
                                    {props.accounts
                                        .filter((account) => account.active)
                                        .map((account) => (
                                            <option key={account.id} value={account.id}>
                                                {account.name}
                                            </option>
                                        ))}
                                </select>
                            </label>
                            <label className={field}>
                                {text.transferDate}
                                <input
                                    className={control}
                                    type="date"
                                    required
                                    value={statementForm.data.transferred_on}
                                    onChange={(event) => statementForm.setData('transferred_on', event.target.value)}
                                />
                            </label>
                            <label className={field}>
                                {text.proofReference}
                                <input
                                    className={control}
                                    maxLength={120}
                                    required
                                    value={statementForm.data.proof_reference}
                                    onChange={(event) => statementForm.setData('proof_reference', event.target.value)}
                                />
                            </label>
                            <div
                                className="rounded-lg bg-slate-50 p-4 text-sm sm:col-span-2 lg:col-span-4"
                                aria-live="polite"
                            >
                                <p>
                                    {text.gross}: <strong>{money(gross.toString())}</strong> · {text.fees}:{' '}
                                    <strong>{money(fees.toString())}</strong> · {text.expenses}:{' '}
                                    <strong>{money(expenses.toString())}</strong> · {text.taxes}:{' '}
                                    <strong>{money(tax.toString())}</strong>
                                </p>
                                <p
                                    className={`mt-1 text-base font-semibold ${net < 0n ? 'text-red-700' : 'text-emerald-800'}`}
                                >
                                    {text.netToPassOn}: {money(net.toString())}
                                </p>
                                {net < 0n && (
                                    <p role="alert" className="mt-1 text-red-700">
                                        {text.netCannotBeNegative}
                                    </p>
                                )}
                            </div>
                            <button
                                className={button}
                                disabled={statementForm.processing || !picked.length || net < 0n}
                            >
                                {text.generateStatement}
                            </button>
                        </form>
                    </section>
                )}

                <section aria-labelledby="statements-heading" className="space-y-3">
                    <h2 id="statements-heading" className="text-lg font-semibold">
                        {text.issuedStatements}
                    </h2>
                    <TableWrap label={text.tableLabels.statements}>
                        <table className={table}>
                            <thead>
                                <tr>
                                    <th className="p-3">{text.tableLabels.statementNumber}</th>
                                    <th className="p-3">{text.client}</th>
                                    <th className="p-3">{text.transferDate}</th>
                                    <th className="p-3">{text.gross}</th>
                                    <th className="p-3">{text.netPassedOn}</th>
                                    <th className="p-3">{text.tableLabels.document}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {props.statements.map((statement) => (
                                    <tr key={statement.id} className="border-t">
                                        <th scope="row" className="p-3">
                                            <Link className="underline" href={`${path}/prestacoes/${statement.id}`}>
                                                {statement.year}/{String(statement.number).padStart(4, '0')}
                                            </Link>
                                        </th>
                                        <td className="p-3">{statement.client_name}</td>
                                        <td className="p-3">{statement.transferred_on}</td>
                                        <td className="p-3">{money(statement.gross_cents)}</td>
                                        <td className="p-3">{money(statement.net_cents)}</td>
                                        <td className="p-3">{statement.proof_reference}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </TableWrap>
                </section>

                {props.can_manage && (
                    <section
                        aria-labelledby="bank-heading"
                        className="space-y-3 rounded-xl border border-slate-200 bg-white p-5"
                    >
                        <h2 id="bank-heading" className="text-lg font-semibold">
                            {text.bankDetails}
                        </h2>
                        <p className="text-sm text-slate-700">{text.bankDetailsExplanation}</p>
                        <form onSubmit={submitBank} className="grid gap-3 sm:grid-cols-[1fr_2fr_auto]">
                            <label className={field}>
                                {text.client}
                                <select
                                    className={control}
                                    required
                                    value={bankClient}
                                    onChange={(event) => {
                                        setBankClient(event.target.value);
                                        setBankInput(bankMap.get(Number(event.target.value)) ?? '');
                                    }}
                                >
                                    <option value="">{text.select}</option>
                                    {props.clients.map((client) => (
                                        <option key={client.id} value={client.id}>
                                            {client.name}
                                        </option>
                                    ))}
                                </select>
                            </label>
                            <label className={field}>
                                {text.bankAccountOrPix}
                                <input
                                    className={control}
                                    maxLength={500}
                                    value={bankInput}
                                    onChange={(event) => setBankInput(event.target.value)}
                                />
                            </label>
                            <button className={button} disabled={bankForm.processing || !bankClient}>
                                {text.save}
                            </button>
                        </form>
                        {bankClient && bankMap.has(Number(bankClient)) && (
                            <button
                                type="button"
                                className={secondary}
                                onClick={() => router.delete(`${path}/clientes/${bankClient}/dados-bancarios`)}
                            >
                                {text.deleteBankDetails}
                            </button>
                        )}
                    </section>
                )}
            </main>
        </ErpLayout>
    );
}
