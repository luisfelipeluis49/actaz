import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import {
    cloneElement,
    isValidElement,
    useMemo,
    useState,
    type FormEvent,
    type ReactElement,
    type ReactNode,
} from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { financeText as text } from '../../../i18n/finance';
import { formatFinanceCents } from '../../../i18n/finance-money';
import { collectionText } from '../../../i18n/finance-collection';

type Account = {
    id: number;
    kind: string;
    name: string;
    bank_code: string | null;
    branch: string | null;
    account_number_last4: string | null;
    account_number_present: boolean;
    active: boolean;
    opening_balance_cents: string;
    opened_on: string;
    balance_cents: string;
};
type Category = { id: number; code: string; name: string; nature: string; active: boolean };
type Entry = {
    id: number;
    account_id: number;
    account_name: string;
    category_id: number;
    category_name: string;
    nature: string;
    amount_cents: string;
    direction: string;
    occurred_on: string;
    competence_month: string;
    description: string;
    case_reference: string | null;
    reverses_entry_id: number | null;
    reversal_reason: string | null;
    active_title_settlement_id: number | null;
    transfer_group_id: string | null;
};
type Props = {
    firm: { name: string };
    accounts: Account[];
    categories: Category[];
    entries: Entry[];
    fiscal: { legal_form: string; tax_regime: string; revenue_recognition: string };
    personal_expense_warning: boolean;
    client_fund_overdue_count: number;
};

const money = formatFinanceCents;
const today = new Date().toISOString().slice(0, 10);
const month = today.slice(0, 7);
function recognitionDefault(regime: string): string {
    return regime === 'lucro_real' ? 'competencia' : 'caixa';
}
function Field({ label, error, children }: { label: string; error?: string; children: ReactNode }) {
    const id = label
        .normalize('NFD')
        .replace(/[\u0300-\u036f]/g, '')
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '-');
    const controlId = findControlId(children) ?? id;
    const errorId = `${controlId}-error`;
    const describedBy = error ? errorId : undefined;
    return (
        <div className="grid gap-1">
            <label htmlFor={controlId} className="text-sm font-medium">
                {label}
            </label>
            {attachFieldAttributes(children, controlId, describedBy, Boolean(error))}
            {error && (
                <p id={errorId} role="alert" className="text-sm text-red-700">
                    {error}
                </p>
            )}
        </div>
    );
}
function findControlId(children: ReactNode): string | undefined {
    if (Array.isArray(children)) {
        for (const child of children) {
            const id = findControlId(child);
            if (id) return id;
        }
        return undefined;
    }
    if (isValidElement<FieldControlProps>(children)) {
        if (children.type === 'input' || children.type === 'select' || children.type === 'textarea')
            return children.props.id;
        return findControlId(children.props.children);
    }
    return undefined;
}
function attachFieldAttributes(children: ReactNode, id: string, describedBy?: string, invalid = false): ReactNode {
    if (Array.isArray(children)) {
        let attached = false;
        return children.map((child, index) => {
            const hasControl =
                Boolean(findControlId(child)) ||
                (isValidElement(child) &&
                    (child.type === 'input' || child.type === 'select' || child.type === 'textarea'));
            let result = child;
            if (!attached && hasControl) {
                attached = true;
                result = attachFieldAttributes(child, id, describedBy, invalid);
            }
            return isValidElement(result) ? cloneElement(result, { key: result.key ?? index }) : result;
        });
    }
    if (isValidElement<FieldControlProps>(children)) {
        if (children.type === 'input' || children.type === 'select' || children.type === 'textarea') {
            const existing = children.props['aria-describedby'];
            return cloneElement(children as ReactElement<FieldControlProps>, {
                id: children.props.id ?? id,
                'aria-describedby': [existing, describedBy].filter(Boolean).join(' ') || undefined,
                'aria-invalid': invalid || undefined,
            });
        }
        return cloneElement(children, {}, attachFieldAttributes(children.props.children, id, describedBy, invalid));
    }
    return children;
}
const control = 'min-h-10 rounded-md border border-slate-300 bg-white px-3 py-2 text-sm';
const button =
    'min-h-10 rounded-md bg-slate-900 px-4 py-2 text-sm font-semibold text-white hover:bg-slate-700 disabled:opacity-50';
const secondary = 'min-h-9 rounded border border-slate-300 px-3 py-1.5 text-sm font-medium hover:bg-slate-100';
type FieldControlProps = { id?: string; 'aria-describedby'?: string; 'aria-invalid'?: boolean; children?: ReactNode };
function TableWrap({ children, label }: { children: ReactNode; label: string }) {
    return (
        <div
            className="overflow-x-auto contain-paint rounded-lg border border-slate-200"
            role="region"
            aria-label={label}
            tabIndex={0}
        >
            {children}
        </div>
    );
}
function ErrorFor({ id, error }: { id: string; error?: string }) {
    return error ? (
        <p id={id} role="alert" className="text-sm text-red-700">
            {error}
        </p>
    ) : null;
}

export default function FinanceIndex({
    firm,
    accounts,
    categories,
    entries,
    fiscal,
    personal_expense_warning,
    client_fund_overdue_count,
}: Props) {
    const page = usePage<{ auth?: { permissions?: string[]; is_administrator?: boolean } }>();
    const canManage = page.props.auth?.permissions?.includes('finance.manage') ?? false;
    const isAdministrator = page.props.auth?.is_administrator ?? false;
    const [accountFilter, setAccountFilter] = useState('');
    const [categoryFilter, setCategoryFilter] = useState('');
    const [monthFilter, setMonthFilter] = useState('');
    const [bookFrom, setBookFrom] = useState(month);
    const [bookUntil, setBookUntil] = useState(month);
    const filteredEntries = useMemo(
        () =>
            entries.filter(
                (entry) =>
                    (!accountFilter || entry.account_id === Number(accountFilter)) &&
                    (!categoryFilter || entry.category_id === Number(categoryFilter)) &&
                    (!monthFilter || entry.occurred_on.startsWith(monthFilter)),
            ),
        [entries, accountFilter, categoryFilter, monthFilter],
    );
    const reversedEntryIds = useMemo(
        () => new Set(entries.flatMap((entry) => (entry.reverses_entry_id === null ? [] : [entry.reverses_entry_id]))),
        [entries],
    );
    const accountForm = useForm({
        kind: 'banco',
        name: '',
        bank_code: '',
        branch: '',
        account_number: '',
        opening_balance_brl: '0,00',
        opened_on: today,
    });
    const categoryForm = useForm({ code: '', name: '', nature: 'receita' });
    const entryForm = useForm({
        account_id: accounts.find((account) => account.active)?.id ?? 0,
        category_id: categories.find((category) => category.active)?.id ?? 0,
        amount_brl: '',
        direction: 'entrada',
        occurred_on: today,
        competence_month: `${month}-01`,
        description: '',
        contact_id: '',
        legal_case_id: '',
    });
    const transferForm = useForm({
        from_account_id: accounts.find((account) => account.active)?.id ?? 0,
        to_account_id:
            accounts.find((account) => account.active && account.id !== accounts.find((item) => item.active)?.id)?.id ??
            0,
        amount_brl: '',
        occurred_on: today,
        competence_month: `${month}-01`,
        description: '',
    });
    const fiscalForm = useForm(fiscal);
    const selectedCategory = categories.find((category) => category.id === Number(entryForm.data.category_id));
    const canSubmit = accounts.some((account) => account.active) && categories.some((category) => category.active);

    function submitEntry(event: FormEvent) {
        event.preventDefault();
        entryForm.transform((data) => ({
            ...data,
            contact_id: data.contact_id ? Number(data.contact_id) : null,
            legal_case_id: data.legal_case_id ? Number(data.legal_case_id) : null,
        }));
        entryForm.post('/erp/financeiro/lancamentos');
    }
    function submitTransfer(event: FormEvent) {
        event.preventDefault();
        transferForm.post('/erp/financeiro/transferencias');
    }
    function submitAccount(event: FormEvent) {
        event.preventDefault();
        accountForm.post('/erp/financeiro/contas');
    }
    function submitCategory(event: FormEvent) {
        event.preventDefault();
        categoryForm.post('/erp/financeiro/categorias');
    }
    function submitFiscal(event: FormEvent) {
        event.preventDefault();
        fiscalForm.transform((data) => ({
            ...data,
            revenue_recognition: data.legal_form === 'autonomo_pf' ? 'caixa' : data.revenue_recognition,
        }));
        fiscalForm.patch('/erp/financeiro/configuracoes');
    }

    return (
        <ErpLayout firmName={firm.name} title={text.title} compact>
            <Head title={`${text.title} · ActaZ`} />
            <div className="mx-auto max-w-7xl space-y-8">
                <div className="flex flex-wrap gap-3">
                    <Link className={button} href="/erp/financeiro/valores-de-terceiros">
                        Valores de terceiros
                        {client_fund_overdue_count > 0 && (
                            <span
                                className="ml-2 rounded-full bg-red-100 px-2 py-0.5 text-xs text-red-800"
                                aria-label={`${client_fund_overdue_count} recebimentos exigem atenção`}
                            >
                                {client_fund_overdue_count}
                            </span>
                        )}
                    </Link>
                    <Link className={button} href="/erp/financeiro/despesas">
                        Despesas de processos
                    </Link>
                    <Link className={button} href="/erp/financeiro/titulos">
                        Contas a pagar e a receber
                    </Link>
                    <Link className={button} href="/erp/financeiro/fluxo-de-caixa">
                        {collectionText.cashFlow}
                    </Link>
                    <Link className={button} href="/erp/financeiro/inadimplencia">
                        {collectionText.aging}
                    </Link>
                    <Link className={button} href="/erp/financeiro/indices">
                        {collectionText.indices}
                    </Link>
                    <Link
                        className="inline-flex min-h-11 items-center rounded-md border border-slate-300 px-4 text-sm font-semibold hover:bg-slate-100"
                        href="/erp/financeiro/conciliacao"
                    >
                        {text.reconciliation}
                    </Link>
                </div>
                {canManage && (
                    <section aria-labelledby="fiscal-title" className="rounded-xl border border-slate-200 bg-white p-5">
                        <h2 id="fiscal-title" className="text-lg font-semibold">
                            {text.fiscal}
                        </h2>
                        <form onSubmit={submitFiscal} className="mt-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                            <Field label={text.ui.legalForm} error={fiscalForm.errors.legal_form}>
                                <select
                                    id="forma-juridica"
                                    className={control}
                                    value={fiscalForm.data.legal_form}
                                    onChange={(e) => {
                                        const legalForm = e.target.value;
                                        fiscalForm.setData({
                                            ...fiscalForm.data,
                                            legal_form: legalForm,
                                            tax_regime:
                                                legalForm === 'autonomo_pf' &&
                                                fiscalForm.data.tax_regime !== 'carne_leao'
                                                    ? 'carne_leao'
                                                    : legalForm !== 'autonomo_pf' &&
                                                        fiscalForm.data.tax_regime === 'carne_leao'
                                                      ? 'simples_nacional'
                                                      : fiscalForm.data.tax_regime,
                                            revenue_recognition:
                                                legalForm === 'autonomo_pf'
                                                    ? 'caixa'
                                                    : recognitionDefault(fiscalForm.data.tax_regime),
                                        });
                                    }}
                                >
                                    <option value="autonomo_pf">{text.ui.autonomous}</option>
                                    <option value="sociedade">{text.ui.society}</option>
                                    <option value="sociedade_unipessoal">{text.ui.soloSociety}</option>
                                </select>
                            </Field>
                            <Field label={text.ui.taxRegime} error={fiscalForm.errors.tax_regime}>
                                <select
                                    id="regime-tributario"
                                    className={control}
                                    value={fiscalForm.data.tax_regime}
                                    onChange={(e) => {
                                        fiscalForm.setData({
                                            ...fiscalForm.data,
                                            tax_regime: e.target.value,
                                            revenue_recognition:
                                                fiscalForm.data.legal_form === 'autonomo_pf'
                                                    ? 'caixa'
                                                    : recognitionDefault(e.target.value),
                                        });
                                    }}
                                >
                                    <option value="simples_nacional">{text.ui.simples}</option>
                                    <option value="lucro_presumido">{text.ui.presumed}</option>
                                    <option value="lucro_real">{text.ui.real}</option>
                                    <option value="carne_leao" disabled={fiscalForm.data.legal_form !== 'autonomo_pf'}>
                                        {text.ui.carneLeao}
                                    </option>
                                </select>
                            </Field>
                            <Field label={text.ui.recognition} error={fiscalForm.errors.revenue_recognition}>
                                <select
                                    id="reconhecimento-receita"
                                    className={control}
                                    value={fiscalForm.data.revenue_recognition}
                                    disabled={fiscalForm.data.legal_form === 'autonomo_pf'}
                                    onChange={(e) => fiscalForm.setData('revenue_recognition', e.target.value)}
                                >
                                    <option value="caixa">{text.ui.cash}</option>
                                    <option value="competencia">{text.ui.accrual}</option>
                                </select>
                            </Field>
                            <div className="flex items-end">
                                <button className={button} disabled={fiscalForm.processing}>
                                    {text.ui.saveFiscal}
                                </button>
                            </div>
                        </form>
                    </section>
                )}

                <section aria-labelledby="accounts-title" className="space-y-4">
                    <h2 id="accounts-title" className="text-lg font-semibold">
                        {text.accounts}
                    </h2>
                    <TableWrap label={text.ui.accountsTable}>
                        <table className="min-w-[760px] w-full text-left text-sm">
                            <caption className="sr-only">{text.ui.accountsCaption}</caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        {text.ui.account}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.type}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.branchAndLast}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.balance}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.status}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.action}
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {accounts.map((account) => (
                                    <tr key={account.id} className="border-t">
                                        <th scope="row" className="p-3 font-medium">
                                            {account.name}
                                        </th>
                                        <td className="p-3">{text.accountKinds[account.kind]}</td>
                                        <td className="p-3">
                                            {account.branch ?? '—'} ·{' '}
                                            {account.account_number_present
                                                ? account.account_number_last4
                                                    ? `•••• ${account.account_number_last4}`
                                                    : '••••'
                                                : '—'}
                                        </td>
                                        <td className="p-3 tabular-nums">{money(account.balance_cents)}</td>
                                        <td className="p-3">{account.active ? text.ui.active : text.ui.inactive}</td>
                                        <td className="p-3">
                                            {canManage && account.active && (
                                                <button
                                                    type="button"
                                                    className={secondary}
                                                    onClick={() =>
                                                        router.patch(`/erp/financeiro/contas/${account.id}`, {})
                                                    }
                                                >
                                                    {text.deactivate}
                                                </button>
                                            )}
                                            {isAdministrator && !account.active && (
                                                <button
                                                    type="button"
                                                    className={secondary}
                                                    onClick={() =>
                                                        router.post(`/erp/financeiro/contas/${account.id}/reativar`)
                                                    }
                                                >
                                                    {text.activate}
                                                </button>
                                            )}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </TableWrap>
                    {canManage && (
                        <form
                            onSubmit={submitAccount}
                            className="grid gap-4 rounded-xl border border-slate-200 bg-white p-5 sm:grid-cols-2 lg:grid-cols-4"
                        >
                            <h3 className="sm:col-span-2 lg:col-span-4 font-semibold">{text.ui.createAccount}</h3>
                            <Field label={text.ui.accountName} error={accountForm.errors.name}>
                                <input
                                    id="nome-da-conta"
                                    className={control}
                                    value={accountForm.data.name}
                                    onChange={(e) => accountForm.setData('name', e.target.value)}
                                />
                            </Field>
                            <Field label={text.ui.type}>
                                <select
                                    id="tipo"
                                    className={control}
                                    value={accountForm.data.kind}
                                    onChange={(e) => accountForm.setData('kind', e.target.value)}
                                >
                                    <option value="banco">{text.ui.accountKindBank}</option>
                                    <option value="caixa">{text.ui.cashAccount}</option>
                                    <option value="transitoria_terceiros">{text.ui.thirdPartyTransit}</option>
                                </select>
                            </Field>
                            <Field label={text.ui.bankCode}>
                                <input
                                    id="codigo-do-banco"
                                    className={control}
                                    value={accountForm.data.bank_code}
                                    onChange={(e) => accountForm.setData('bank_code', e.target.value)}
                                />
                            </Field>
                            <Field label={text.ui.branch}>
                                <input
                                    id="agencia"
                                    className={control}
                                    value={accountForm.data.branch}
                                    onChange={(e) => accountForm.setData('branch', e.target.value)}
                                />
                            </Field>
                            <Field label={text.ui.accountNumber}>
                                <input
                                    id="numero-da-conta"
                                    className={control}
                                    value={accountForm.data.account_number}
                                    onChange={(e) => accountForm.setData('account_number', e.target.value)}
                                    aria-describedby="account-number-help"
                                />
                                <span id="account-number-help" className="text-xs text-slate-600">
                                    {text.accountNumberNotice}
                                </span>
                            </Field>
                            <Field label={text.ui.openingBalance}>
                                <input
                                    id="saldo-inicial"
                                    inputMode="decimal"
                                    className={control}
                                    value={accountForm.data.opening_balance_brl}
                                    onChange={(e) => accountForm.setData('opening_balance_brl', e.target.value)}
                                    placeholder="0,00"
                                />
                            </Field>
                            <Field label={text.ui.openedOn}>
                                <input
                                    id="data-de-abertura"
                                    type="date"
                                    className={control}
                                    value={accountForm.data.opened_on}
                                    onChange={(e) => accountForm.setData('opened_on', e.target.value)}
                                />
                            </Field>
                            <div className="flex items-end">
                                <button className={button} disabled={accountForm.processing}>
                                    {text.ui.createAccount}
                                </button>
                            </div>
                        </form>
                    )}
                </section>

                <section aria-labelledby="categories-title" className="space-y-4">
                    <h2 id="categories-title" className="text-lg font-semibold">
                        {text.categories}
                    </h2>
                    <TableWrap label={text.ui.categoriesTable}>
                        <table className="min-w-[820px] w-full text-left text-sm">
                            <caption className="sr-only">{text.ui.categoriesCaption}</caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        {text.ui.category}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.code}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.nature}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.status}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.action}
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {categories.map((category) => (
                                    <tr key={category.id} className="border-t">
                                        <th scope="row" className="p-3 font-medium">
                                            {category.name}
                                        </th>
                                        <td className="p-3">{category.code}</td>
                                        <td className="p-3">{text.natureLabels[category.nature]}</td>
                                        <td className="p-3">{category.active ? text.ui.active : text.ui.inactive}</td>
                                        <td className="p-3">{canManage && <CategoryEditor category={category} />}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </TableWrap>
                    {canManage && (
                        <form
                            onSubmit={submitCategory}
                            className="grid gap-4 rounded-xl border border-slate-200 bg-white p-5 sm:grid-cols-2 lg:grid-cols-4"
                        >
                            <h3 className="sm:col-span-2 lg:col-span-4 font-semibold">{text.ui.newCategory}</h3>
                            <Field label={text.ui.stableCode} error={categoryForm.errors.code}>
                                <input
                                    id="codigo-estavel"
                                    className={control}
                                    value={categoryForm.data.code}
                                    onChange={(e) => categoryForm.setData('code', e.target.value)}
                                    aria-describedby="code-help"
                                />
                                <span id="code-help" className="text-xs text-slate-600">
                                    {text.ui.codeHelp}
                                </span>
                            </Field>
                            <Field label={text.ui.name} error={categoryForm.errors.name}>
                                <input
                                    id="nome-categoria"
                                    className={control}
                                    value={categoryForm.data.name}
                                    onChange={(e) => categoryForm.setData('name', e.target.value)}
                                />
                            </Field>
                            <Field label={text.ui.nature} error={categoryForm.errors.nature}>
                                <select
                                    id="natureza"
                                    className={control}
                                    value={categoryForm.data.nature}
                                    onChange={(e) => categoryForm.setData('nature', e.target.value)}
                                >
                                    {Object.entries(text.natureLabels).map(([key, label]) => (
                                        <option key={key} value={key}>
                                            {label}
                                        </option>
                                    ))}
                                </select>
                            </Field>
                            <div className="flex items-end">
                                <button className={button} disabled={categoryForm.processing}>
                                    {text.ui.newCategory}
                                </button>
                            </div>
                        </form>
                    )}
                </section>

                <section aria-labelledby="entries-title" className="space-y-4">
                    <h2 id="entries-title" className="text-lg font-semibold">
                        {text.entries}
                    </h2>
                    <div className="grid gap-3 rounded-lg bg-white p-4 sm:grid-cols-3">
                        <Field label={text.ui.filterAccount}>
                            <select
                                id="filtro-conta"
                                className={control}
                                value={accountFilter}
                                onChange={(e) => setAccountFilter(e.target.value)}
                            >
                                <option value="">{text.ui.all}</option>
                                {accounts.map((account) => (
                                    <option value={account.id} key={account.id}>
                                        {account.name}
                                    </option>
                                ))}
                            </select>
                        </Field>
                        <Field label={text.ui.filterCategory}>
                            <select
                                id="filtro-categoria"
                                className={control}
                                value={categoryFilter}
                                onChange={(e) => setCategoryFilter(e.target.value)}
                            >
                                <option value="">{text.ui.all}</option>
                                {categories.map((category) => (
                                    <option value={category.id} key={category.id}>
                                        {category.name}
                                    </option>
                                ))}
                            </select>
                        </Field>
                        <Field label={text.ui.filterMonth}>
                            <input
                                id="filtro-mes"
                                type="month"
                                className={control}
                                value={monthFilter}
                                onChange={(e) => setMonthFilter(e.target.value)}
                            />
                        </Field>
                    </div>
                    <TableWrap label={text.ui.entriesTable}>
                        <table className="min-w-[1000px] w-full text-left text-sm">
                            <caption className="sr-only">{text.ui.entriesCaption}</caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        {text.ui.date}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.account}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.category}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.description}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.direction}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.amount}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ui.action}
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {filteredEntries.map((entry) => (
                                    <tr key={entry.id} className="border-t">
                                        <td className="p-3">
                                            {new Date(`${entry.occurred_on}T12:00:00`).toLocaleDateString('pt-BR')}
                                        </td>
                                        <td className="p-3">{entry.account_name}</td>
                                        <td className="p-3">{entry.category_name}</td>
                                        <td className="p-3">
                                            {entry.description}
                                            {entry.case_reference && (
                                                <span className="block text-xs text-slate-600">
                                                    {entry.case_reference}
                                                </span>
                                            )}
                                            {entry.reversal_reason && (
                                                <span className="block text-xs text-slate-600">
                                                    {text.ui.reversal}: {entry.reversal_reason}
                                                </span>
                                            )}
                                        </td>
                                        <td className="p-3">
                                            {entry.direction === 'entrada' ? text.ui.incoming : text.ui.outgoing}
                                        </td>
                                        <td className="p-3 tabular-nums">{money(entry.amount_cents)}</td>
                                        <td className="p-3">
                                            {canManage && entry.active_title_settlement_id !== null ? (
                                                <span className="block max-w-56 text-xs text-slate-600">
                                                    {text.ui.entrySettlementUndoHint}
                                                </span>
                                            ) : (
                                                canManage &&
                                                !entry.reverses_entry_id &&
                                                !reversedEntryIds.has(entry.id) && <ReverseButton id={entry.id} />
                                            )}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                        {filteredEntries.length === 0 && <p className="p-4 text-sm text-slate-600">{text.empty}</p>}
                    </TableWrap>
                    {canManage && (
                        <form
                            onSubmit={submitEntry}
                            className="grid gap-4 rounded-xl border border-slate-200 bg-white p-5 sm:grid-cols-2 lg:grid-cols-4"
                        >
                            <h3 className="sm:col-span-2 lg:col-span-4 font-semibold">{text.ui.newEntry}</h3>
                            <Field label={text.ui.account} error={entryForm.errors.account_id}>
                                <select
                                    id="conta-lancamento"
                                    className={control}
                                    value={entryForm.data.account_id}
                                    onChange={(e) => entryForm.setData('account_id', Number(e.target.value))}
                                >
                                    {accounts
                                        .filter((account) => account.active)
                                        .map((account) => (
                                            <option key={account.id} value={account.id}>
                                                {account.name}
                                            </option>
                                        ))}
                                </select>
                            </Field>
                            <Field label={text.ui.category} error={entryForm.errors.category_id}>
                                <select
                                    id="categoria-lancamento"
                                    className={control}
                                    value={entryForm.data.category_id}
                                    onChange={(e) => entryForm.setData('category_id', Number(e.target.value))}
                                >
                                    {categories
                                        .filter((category) => category.active)
                                        .map((category) => (
                                            <option key={category.id} value={category.id}>
                                                {category.name}
                                            </option>
                                        ))}
                                </select>
                            </Field>
                            <Field label={text.ui.direction}>
                                <select
                                    id="direcao"
                                    className={control}
                                    value={entryForm.data.direction}
                                    onChange={(e) => entryForm.setData('direction', e.target.value)}
                                >
                                    <option value="entrada">{text.ui.incoming}</option>
                                    <option value="saida">{text.ui.outgoing}</option>
                                </select>
                            </Field>
                            <Field label={text.ui.amount} error={entryForm.errors.amount_brl}>
                                <input
                                    id="valor"
                                    inputMode="decimal"
                                    className={control}
                                    value={entryForm.data.amount_brl}
                                    onChange={(e) => entryForm.setData('amount_brl', e.target.value)}
                                    placeholder="1.234,56"
                                />
                            </Field>
                            <Field label={text.ui.movementDate}>
                                <input
                                    id="data-movimento"
                                    type="date"
                                    className={control}
                                    value={entryForm.data.occurred_on}
                                    onChange={(e) => entryForm.setData('occurred_on', e.target.value)}
                                />
                            </Field>
                            <Field label={text.ui.competenceMonth}>
                                <input
                                    id="mes-competencia"
                                    type="month"
                                    className={control}
                                    value={entryForm.data.competence_month.slice(0, 7)}
                                    onChange={(e) => entryForm.setData('competence_month', `${e.target.value}-01`)}
                                />
                            </Field>
                            <Field label={text.ui.description} error={entryForm.errors.description}>
                                <input
                                    id="descricao"
                                    maxLength={140}
                                    className={control}
                                    value={entryForm.data.description}
                                    onChange={(e) => entryForm.setData('description', e.target.value)}
                                    aria-describedby="description-help"
                                />
                                <span id="description-help" className="text-xs text-slate-600">
                                    {text.descriptionNotice}
                                </span>
                            </Field>
                            <Field label={text.ui.optionalContact}>
                                <input
                                    id="contato-id"
                                    type="number"
                                    className={control}
                                    value={entryForm.data.contact_id}
                                    onChange={(e) => entryForm.setData('contact_id', e.target.value)}
                                />
                            </Field>
                            <Field label={text.ui.optionalCase}>
                                <input
                                    id="processo-id"
                                    type="number"
                                    className={control}
                                    value={entryForm.data.legal_case_id}
                                    onChange={(e) => entryForm.setData('legal_case_id', e.target.value)}
                                />
                            </Field>
                            {selectedCategory?.nature === 'despesa_pessoal' && personal_expense_warning && (
                                <p
                                    role="note"
                                    className="sm:col-span-2 lg:col-span-4 rounded-md bg-amber-50 p-3 text-sm text-amber-950"
                                >
                                    {text.personalExpenseWarning}
                                </p>
                            )}
                            {selectedCategory?.nature === 'despesa_pessoal' && fiscal.legal_form !== 'autonomo_pf' && (
                                <p
                                    role="alert"
                                    className="sm:col-span-2 lg:col-span-4 rounded-md bg-red-50 p-3 text-sm text-red-900"
                                >
                                    {text.firmPersonalBlock}
                                </p>
                            )}
                            <div className="flex items-end">
                                <button className={button} disabled={!canSubmit || entryForm.processing}>
                                    {text.ui.registerEntry}
                                </button>
                            </div>
                        </form>
                    )}
                </section>

                {canManage && (
                    <section
                        aria-labelledby="transfer-title"
                        className="rounded-xl border border-slate-200 bg-white p-5"
                    >
                        <h2 id="transfer-title" className="text-lg font-semibold">
                            {text.ui.transferTitle}
                        </h2>
                        <form onSubmit={submitTransfer} className="mt-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                            <Field label={text.ui.accountOrigin}>
                                <select
                                    id="conta-origem"
                                    className={control}
                                    value={transferForm.data.from_account_id}
                                    onChange={(e) => transferForm.setData('from_account_id', Number(e.target.value))}
                                >
                                    {accounts
                                        .filter((account) => account.active)
                                        .map((account) => (
                                            <option key={account.id} value={account.id}>
                                                {account.name}
                                            </option>
                                        ))}
                                </select>
                            </Field>
                            <Field label={text.ui.accountDestination}>
                                <select
                                    id="conta-destino"
                                    className={control}
                                    value={transferForm.data.to_account_id}
                                    onChange={(e) => transferForm.setData('to_account_id', Number(e.target.value))}
                                >
                                    {accounts
                                        .filter(
                                            (account) =>
                                                account.active && account.id !== transferForm.data.from_account_id,
                                        )
                                        .map((account) => (
                                            <option key={account.id} value={account.id}>
                                                {account.name}
                                            </option>
                                        ))}
                                </select>
                            </Field>
                            <Field label={text.ui.amount} error={transferForm.errors.amount_brl}>
                                <input
                                    id="valor-transferencia"
                                    inputMode="decimal"
                                    className={control}
                                    value={transferForm.data.amount_brl}
                                    onChange={(e) => transferForm.setData('amount_brl', e.target.value)}
                                    placeholder="1.234,56"
                                />
                            </Field>
                            <Field label={text.ui.transferDate}>
                                <input
                                    id="data-transferencia"
                                    type="date"
                                    className={control}
                                    value={transferForm.data.occurred_on}
                                    onChange={(e) => transferForm.setData('occurred_on', e.target.value)}
                                />
                            </Field>
                            <Field label={text.ui.competenceMonth}>
                                <input
                                    id="competencia-transferencia"
                                    type="month"
                                    className={control}
                                    value={transferForm.data.competence_month.slice(0, 7)}
                                    onChange={(e) => transferForm.setData('competence_month', `${e.target.value}-01`)}
                                />
                            </Field>
                            <Field label={text.ui.description}>
                                <input
                                    id="descricao-transferencia"
                                    className={control}
                                    value={transferForm.data.description}
                                    onChange={(e) => transferForm.setData('description', e.target.value)}
                                />
                            </Field>
                            <div className="flex items-end">
                                <button
                                    className={button}
                                    disabled={
                                        accounts.filter((account) => account.active).length < 2 ||
                                        transferForm.processing
                                    }
                                >
                                    {text.ui.transfer}
                                </button>
                            </div>
                        </form>
                    </section>
                )}

                {isAdministrator && (
                    <section aria-labelledby="book-title" className="rounded-xl border border-slate-200 bg-white p-5">
                        <h2 id="book-title" className="text-lg font-semibold">
                            {text.book}
                        </h2>
                        <p className="mt-1 text-sm text-slate-600">{text.ui.bookDescription}</p>
                        <div className="mt-4 flex flex-wrap items-end gap-4">
                            <Field label={text.ui.from}>
                                <input
                                    id="livro-de"
                                    type="month"
                                    className={control}
                                    value={bookFrom}
                                    onChange={(e) => setBookFrom(e.target.value)}
                                />
                            </Field>
                            <Field label={text.ui.until}>
                                <input
                                    id="livro-ate"
                                    type="month"
                                    className={control}
                                    value={bookUntil}
                                    onChange={(e) => setBookUntil(e.target.value)}
                                />
                            </Field>
                            <Link
                                className={button}
                                href={`/erp/financeiro/livro-caixa?from=${encodeURIComponent(bookFrom)}&until=${encodeURIComponent(bookUntil)}`}
                            >
                                {text.ui.openBook}
                            </Link>
                        </div>
                    </section>
                )}
            </div>
        </ErpLayout>
    );
}

function ReverseButton({ id }: { id: number }) {
    const form = useForm({ reason: '', occurred_on: today });
    const [open, setOpen] = useState(false);
    return open ? (
        <form
            onSubmit={(event) => {
                event.preventDefault();
                form.post(`/erp/financeiro/lancamentos/${id}/estornos`);
            }}
            className="min-w-52 space-y-2"
        >
            <label htmlFor={`motivo-estorno-${id}`} className="sr-only">
                {text.ui.reversalReason}
            </label>
            <input
                id={`motivo-estorno-${id}`}
                className={control}
                maxLength={160}
                required
                placeholder={text.ui.reversalReasonPlaceholder}
                value={form.data.reason}
                onChange={(event) => form.setData('reason', event.target.value)}
                aria-invalid={Boolean(form.errors.reason)}
                aria-describedby={form.errors.reason ? `motivo-estorno-erro-${id}` : undefined}
            />
            <ErrorFor id={`motivo-estorno-erro-${id}`} error={form.errors.reason} />
            <label htmlFor={`data-estorno-${id}`} className="sr-only">
                {text.ui.reversalDate}
            </label>
            <input
                id={`data-estorno-${id}`}
                type="date"
                className={control}
                value={form.data.occurred_on}
                onChange={(event) => form.setData('occurred_on', event.target.value)}
            />
            <div className="flex gap-2">
                <button className={secondary} disabled={form.processing}>
                    {text.ui.confirm}
                </button>
                <button type="button" className={secondary} onClick={() => setOpen(false)}>
                    {text.ui.cancel}
                </button>
            </div>
        </form>
    ) : (
        <button type="button" className={secondary} onClick={() => setOpen(true)}>
            {text.reverse}
        </button>
    );
}

function CategoryEditor({ category }: { category: Category }) {
    const form = useForm({ name: category.name, active: category.active, nature: category.nature });
    return (
        <form
            onSubmit={(event) => {
                event.preventDefault();
                form.patch(`/erp/financeiro/categorias/${category.id}`);
            }}
            className="flex min-w-[360px] items-center gap-2"
        >
            <label htmlFor={`nome-categoria-${category.id}`} className="sr-only">
                {text.ui.renameCategory} {category.name}
            </label>
            <input
                id={`nome-categoria-${category.id}`}
                className={`${control} min-w-32`}
                maxLength={100}
                value={form.data.name}
                onChange={(event) => form.setData('name', event.target.value)}
                aria-invalid={Boolean(form.errors.name)}
                aria-describedby={form.errors.name ? `nome-categoria-error-${category.id}` : undefined}
            />
            <label htmlFor={`natureza-categoria-${category.id}`} className="sr-only">
                {text.ui.nature}
            </label>
            <select
                id={`natureza-categoria-${category.id}`}
                className={control}
                value={form.data.nature}
                onChange={(event) => form.setData('nature', event.target.value)}
                aria-invalid={Boolean(form.errors.nature)}
                aria-describedby={form.errors.nature ? `natureza-categoria-error-${category.id}` : undefined}
            >
                {Object.entries(text.natureLabels).map(([key, label]) => (
                    <option key={key} value={key}>
                        {label}
                    </option>
                ))}
            </select>
            <label className="flex items-center gap-1 text-xs">
                <input
                    type="checkbox"
                    checked={form.data.active}
                    onChange={(event) => form.setData('active', event.target.checked)}
                />
                {text.ui.markActive}
            </label>
            <button className={secondary} disabled={form.processing}>
                {text.ui.saveCategory}
            </button>
            <ErrorFor id={`nome-categoria-error-${category.id}`} error={form.errors.name} />
            <ErrorFor id={`natureza-categoria-error-${category.id}`} error={form.errors.nature} />
        </form>
    );
}
