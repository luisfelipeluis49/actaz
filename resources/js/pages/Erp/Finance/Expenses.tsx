import { Head, Link, useForm, usePage } from '@inertiajs/react';
import { useMemo, useState, type FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatFinanceCents } from '../../../i18n/finance-money';

type Account = { id: number; name: string; active: boolean };
type Category = { id: number; name: string; nature: string; active: boolean };
type Receipt = { id: number; original_name: string; sha256: string; size_bytes: number; mime_type: string };
type Expense = {
    id: number;
    legal_case_id: number | null;
    case_reference: string;
    contact_id: number | null;
    contact_name: string | null;
    incurred_on: string;
    amount_cents: string;
    opponent_reimbursed_cents: string;
    category_id: number;
    category_name: string;
    description: string;
    supplier: string | null;
    reimbursable: boolean;
    funding_state: string;
    status: string;
    paid_on: string | null;
    receipt_count: number;
    reimbursement_title_id: number | null;
    receipts: Receipt[];
};
type Props = {
    firm: { name: string };
    expenses: Expense[];
    page: number;
    per_page: number;
    total: number;
    total_cents: string;
    accounts: Account[];
    categories: Category[];
    case_id: number | null;
    contact_id: number | null;
    can_manage: boolean;
    can_log: boolean;
    is_case_context: boolean;
};

type FormErrors = Record<string, string>;

function ErrorMessages({ errors }: { errors: FormErrors }) {
    const messages = Object.values(errors).filter(Boolean);
    if (messages.length === 0) return null;
    return (
        <ul role="alert" aria-live="assertive" className="grid gap-1 text-sm text-red-800">
            {messages.map((message, index) => (
                <li key={`${message}-${index}`}>{message}</li>
            ))}
        </ul>
    );
}

const inputClass = 'min-h-12 w-full rounded-md border border-slate-300 px-3 py-2 text-base';
const buttonClass =
    'inline-flex min-h-11 items-center justify-center rounded-md border border-slate-300 px-3 py-2 text-sm font-medium hover:bg-slate-100 disabled:opacity-50';
const money = formatFinanceCents;
const funding: Record<string, string> = {
    paga_pelo_cliente: 'Paga pelo cliente',
    adiantada_escritorio_pendente: 'Adiantada pelo escritório · pendente',
    adiantada_escritorio_ja_reembolsada: 'Adiantada pelo escritório · reembolsada',
};
const statusLabel: Record<string, string> = {
    registrada: 'Registrada',
    em_reembolso: 'Em reembolso',
    reembolsada: 'Reembolsada',
    cancelada: 'Cancelada',
};

function ExpenseRow({
    expense,
    accounts,
    categories,
    canManage,
    canLog,
}: {
    expense: Expense;
    accounts: Account[];
    categories: Category[];
    canManage: boolean;
    canLog: boolean;
}) {
    const receiptForm = useForm<{ receipt: File | null }>({ receipt: null });
    const cancelForm = useForm({ reason: '' });
    const opponentForm = useForm({
        account_id: String(accounts.find((account) => account.active)?.id ?? ''),
        amount_brl: '',
        received_on: '',
    });
    const editForm = useForm({
        legal_case_id: String(expense.legal_case_id ?? ''),
        incurred_on: expense.incurred_on,
        amount_brl: '',
        category_id: String(expense.category_id),
        description: expense.description,
        supplier: expense.supplier ?? '',
        reimbursable: expense.reimbursable,
        funding_state: expense.funding_state,
        paid_on: expense.paid_on ?? '',
    });
    const url = `/erp/financeiro/despesas/${expense.id}`;
    return (
        <tr className="align-top">
            <td className="min-w-56 p-3">
                <p className="font-medium">{expense.description}</p>
                {expense.supplier && <p className="text-sm text-slate-600">Fornecedor: {expense.supplier}</p>}
                <p className="mt-1 text-xs text-slate-500">
                    {expense.category_name} · {funding[expense.funding_state] ?? expense.funding_state}
                </p>
            </td>
            <td className="whitespace-nowrap p-3">{expense.incurred_on.split('-').reverse().join('/')}</td>
            <td className="whitespace-nowrap p-3 font-medium">{money(expense.amount_cents)}</td>
            <td className="min-w-44 p-3">
                {expense.legal_case_id ? (
                    <Link className="text-blue-800 underline" href={`/erp/juridico/cases/${expense.legal_case_id}`}>
                        {expense.case_reference}
                    </Link>
                ) : (
                    expense.case_reference
                )}
                {expense.contact_name && <p className="text-sm text-slate-600">{expense.contact_name}</p>}
            </td>
            <td className="whitespace-nowrap p-3">{statusLabel[expense.status] ?? expense.status}</td>
            <td className="min-w-64 p-3">
                {canLog &&
                    expense.receipts.map((receipt) => (
                        <p key={receipt.id} className="mb-2 text-sm">
                            <a className="underline" href={`/erp/financeiro/comprovantes/${receipt.id}`}>
                                {receipt.original_name}
                            </a>
                            <span className="ml-2 text-slate-500">{(receipt.size_bytes / 1024).toFixed(0)} KB</span>
                        </p>
                    ))}
                {!canLog && expense.receipt_count > 0 && (
                    <p className="text-sm text-slate-600">{expense.receipt_count} comprovante(s)</p>
                )}
                {canLog && expense.status === 'registrada' && (
                    <form
                        onSubmit={(event) => {
                            event.preventDefault();
                            receiptForm.post(`${url}/comprovantes`);
                        }}
                        encType="multipart/form-data"
                        className="grid gap-2"
                    >
                        <label className="text-xs font-medium" htmlFor={`receipt-${expense.id}`}>
                            Anexar comprovante (PDF, JPEG ou PNG; até 10 MB)
                        </label>
                        <input
                            id={`receipt-${expense.id}`}
                            className="block max-w-full text-sm"
                            type="file"
                            accept="application/pdf,image/jpeg,image/png"
                            required
                            onChange={(event) => receiptForm.setData('receipt', event.target.files?.[0] ?? null)}
                        />
                        <button className={buttonClass} disabled={receiptForm.processing}>
                            Anexar
                        </button>
                        <ErrorMessages errors={receiptForm.errors} />
                    </form>
                )}
            </td>
            <td className="min-w-64 p-3">
                {canLog && expense.status === 'registrada' && (
                    <details>
                        <summary className="cursor-pointer underline">Editar ou cancelar</summary>
                        <form
                            className="mt-3 grid gap-2"
                            onSubmit={(event) => {
                                event.preventDefault();
                                editForm.transform((data) => ({
                                    ...data,
                                    legal_case_id: Number(data.legal_case_id),
                                    category_id: Number(data.category_id),
                                    amount_brl:
                                        data.amount_brl ||
                                        (Number(expense.amount_cents) / 100).toFixed(2).replace('.', ','),
                                }));
                                editForm.put(url);
                            }}
                        >
                            <label htmlFor={`edit-date-${expense.id}`}>Data da despesa</label>
                            <input
                                id={`edit-date-${expense.id}`}
                                className={inputClass}
                                type="date"
                                value={editForm.data.incurred_on}
                                onChange={(event) => editForm.setData('incurred_on', event.target.value)}
                            />
                            <label htmlFor={`edit-amount-${expense.id}`}>Valor (R$)</label>
                            <input
                                id={`edit-amount-${expense.id}`}
                                className={inputClass}
                                inputMode="decimal"
                                placeholder={(Number(expense.amount_cents) / 100).toFixed(2).replace('.', ',')}
                                value={editForm.data.amount_brl}
                                onChange={(event) => editForm.setData('amount_brl', event.target.value)}
                            />
                            <label htmlFor={`edit-category-${expense.id}`}>Categoria</label>
                            <select
                                id={`edit-category-${expense.id}`}
                                className={inputClass}
                                value={editForm.data.category_id}
                                onChange={(event) => editForm.setData('category_id', event.target.value)}
                            >
                                {categories.map((category) => (
                                    <option key={category.id} value={category.id}>
                                        {category.name}
                                    </option>
                                ))}
                            </select>
                            <label htmlFor={`edit-description-${expense.id}`}>Descrição</label>
                            <input
                                id={`edit-description-${expense.id}`}
                                className={inputClass}
                                maxLength={140}
                                value={editForm.data.description}
                                onChange={(event) => editForm.setData('description', event.target.value)}
                            />
                            <label className="flex items-center gap-2">
                                <input
                                    type="checkbox"
                                    checked={editForm.data.reimbursable}
                                    onChange={(event) => editForm.setData('reimbursable', event.target.checked)}
                                />{' '}
                                Reembolsável
                            </label>
                            <button className={buttonClass} disabled={editForm.processing}>
                                Salvar alterações
                            </button>
                            <ErrorMessages errors={editForm.errors} />
                        </form>
                        <form
                            className="mt-4 grid gap-2"
                            onSubmit={(event) => {
                                event.preventDefault();
                                cancelForm.post(`${url}/cancelamentos`);
                            }}
                        >
                            <label htmlFor={`cancel-${expense.id}`}>Motivo do cancelamento</label>
                            <input
                                id={`cancel-${expense.id}`}
                                className={inputClass}
                                maxLength={160}
                                value={cancelForm.data.reason}
                                onChange={(event) => cancelForm.setData('reason', event.target.value)}
                                required
                            />
                            <button className={buttonClass} disabled={cancelForm.processing}>
                                Cancelar despesa
                            </button>
                            <ErrorMessages errors={cancelForm.errors} />
                        </form>
                    </details>
                )}
                {canManage && expense.status !== 'cancelada' && (
                    <form
                        className="mt-3 grid gap-2"
                        onSubmit={(event) => {
                            event.preventDefault();
                            opponentForm.transform((data) => ({ ...data, account_id: Number(data.account_id) }));
                            opponentForm.post(`${url}/reembolso-parte-contraria`);
                        }}
                    >
                        <p className="text-sm font-medium">Reembolso pela parte contrária</p>
                        <label htmlFor={`opp-account-${expense.id}`}>Conta de entrada</label>
                        <select
                            id={`opp-account-${expense.id}`}
                            className={inputClass}
                            value={opponentForm.data.account_id}
                            onChange={(event) => opponentForm.setData('account_id', event.target.value)}
                        >
                            {accounts
                                .filter((account) => account.active)
                                .map((account) => (
                                    <option key={account.id} value={account.id}>
                                        {account.name}
                                    </option>
                                ))}
                        </select>
                        <label htmlFor={`opp-amount-${expense.id}`}>Valor (R$)</label>
                        <input
                            id={`opp-amount-${expense.id}`}
                            className={inputClass}
                            inputMode="decimal"
                            value={opponentForm.data.amount_brl}
                            onChange={(event) => opponentForm.setData('amount_brl', event.target.value)}
                            required
                        />
                        <label htmlFor={`opp-date-${expense.id}`}>Data recebida</label>
                        <input
                            id={`opp-date-${expense.id}`}
                            className={inputClass}
                            type="date"
                            value={opponentForm.data.received_on}
                            onChange={(event) => opponentForm.setData('received_on', event.target.value)}
                            required
                        />
                        <button className={buttonClass} disabled={opponentForm.processing}>
                            Registrar recebimento
                        </button>
                        <ErrorMessages errors={opponentForm.errors} />
                    </form>
                )}
            </td>
        </tr>
    );
}

export default function Expenses({
    firm,
    expenses,
    page: currentPage,
    per_page: perPage,
    total: filteredTotal,
    total_cents: totalCents,
    accounts,
    categories,
    case_id,
    contact_id,
    can_manage,
    can_log,
    is_case_context,
}: Props) {
    const page = usePage<{ flash?: { status?: string } }>();
    const [selected, setSelected] = useState<number[]>([]);
    const createForm = useForm({
        legal_case_id: String(case_id ?? ''),
        incurred_on: '',
        amount_brl: '',
        category_id: String(categories[0]?.id ?? ''),
        description: '',
        supplier: '',
        reimbursable: false,
        funding_state: 'adiantada_escritorio_pendente',
        paid_on: '',
        payment_account_id: '',
    });
    const requestForm = useForm({ expense_ids: selected, due_on: '' });
    const filteredEligible = useMemo(
        () =>
            expenses.filter(
                (expense) =>
                    expense.contact_id !== null &&
                    expense.status === 'registrada' &&
                    expense.funding_state === 'adiantada_escritorio_pendente' &&
                    expense.reimbursable &&
                    expense.reimbursement_title_id === null,
            ),
        [expenses],
    );
    const selectedClientId =
        selected.length > 0 ? filteredEligible.find((expense) => expense.id === selected[0])?.contact_id : null;
    const submitCreate = (event: FormEvent) => {
        event.preventDefault();
        createForm.transform((data) => ({
            ...data,
            legal_case_id: Number(data.legal_case_id),
            category_id: Number(data.category_id),
            payment_account_id: data.payment_account_id ? Number(data.payment_account_id) : null,
        }));
        createForm.post('/erp/financeiro/despesas');
    };
    const submitRequest = (event: FormEvent) => {
        event.preventDefault();
        requestForm.setData('expense_ids', selected);
        requestForm.post('/erp/financeiro/despesas/reembolsos');
    };
    return (
        <ErpLayout firmName={firm.name} title="Despesas de processos">
            <Head title="Despesas de processos" />
            <main className="mx-auto grid max-w-7xl gap-6 px-4 py-6 sm:px-6 lg:px-8">
                <header className="flex flex-wrap items-end justify-between gap-3">
                    <div>
                        <p className="text-sm text-slate-600">Financeiro</p>
                        <h1 className="text-2xl font-semibold">Despesas</h1>
                        {is_case_context && (
                            <p className="mt-1 text-sm text-slate-600">Despesas vinculadas a este processo.</p>
                        )}
                    </div>
                    <nav aria-label="Navegação financeira" className="flex flex-wrap gap-2 text-sm">
                        <Link className="underline" href="/erp/financeiro">
                            Visão financeira
                        </Link>
                        <Link className="underline" href="/erp/financeiro/titulos?kind=receber">
                            Contas a receber
                        </Link>
                    </nav>
                </header>

                {page.props.flash?.status && (
                    <p
                        role="status"
                        aria-live="polite"
                        className="rounded-lg border border-emerald-300 bg-emerald-50 p-3 text-emerald-900"
                    >
                        {page.props.flash.status}
                    </p>
                )}

                {can_log && (
                    <section
                        aria-labelledby="new-expense-title"
                        className="rounded-xl border border-slate-200 bg-white p-5"
                    >
                        <h2 id="new-expense-title" className="text-lg font-semibold">
                            Registrar despesa
                        </h2>
                        <form onSubmit={submitCreate} className="mt-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
                            {!is_case_context && (
                                <div>
                                    <label htmlFor="expense-case">ID do processo</label>
                                    <input
                                        id="expense-case"
                                        name="legal_case_id"
                                        className={inputClass}
                                        inputMode="numeric"
                                        value={createForm.data.legal_case_id}
                                        onChange={(event) => createForm.setData('legal_case_id', event.target.value)}
                                        required
                                    />
                                </div>
                            )}
                            <div>
                                <label htmlFor="expense-date">Data da despesa</label>
                                <input
                                    id="expense-date"
                                    name="incurred_on"
                                    className={inputClass}
                                    type="date"
                                    value={createForm.data.incurred_on}
                                    onChange={(event) => createForm.setData('incurred_on', event.target.value)}
                                    required
                                />
                            </div>
                            <div>
                                <label htmlFor="expense-amount">Valor (R$)</label>
                                <input
                                    id="expense-amount"
                                    name="amount_brl"
                                    className={inputClass}
                                    inputMode="decimal"
                                    value={createForm.data.amount_brl}
                                    onChange={(event) => createForm.setData('amount_brl', event.target.value)}
                                    required
                                />
                            </div>
                            <div>
                                <label htmlFor="expense-category">Categoria</label>
                                <select
                                    id="expense-category"
                                    name="category_id"
                                    className={inputClass}
                                    value={createForm.data.category_id}
                                    onChange={(event) => createForm.setData('category_id', event.target.value)}
                                >
                                    {categories
                                        .filter((category) => category.active)
                                        .map((category) => (
                                            <option key={category.id} value={category.id}>
                                                {category.name}
                                            </option>
                                        ))}
                                </select>
                            </div>
                            <div>
                                <label htmlFor="expense-funding">Quem pagou</label>
                                <select
                                    id="expense-funding"
                                    name="funding_state"
                                    className={inputClass}
                                    value={createForm.data.funding_state}
                                    onChange={(event) => createForm.setData('funding_state', event.target.value)}
                                >
                                    <option value="paga_pelo_cliente">Cliente</option>
                                    <option value="adiantada_escritorio_pendente">
                                        Escritório · pendente de reembolso
                                    </option>
                                    <option value="adiantada_escritorio_ja_reembolsada">
                                        Escritório · já reembolsada
                                    </option>
                                </select>
                            </div>
                            <div>
                                <label htmlFor="expense-paid-date">Data do pagamento</label>
                                <input
                                    id="expense-paid-date"
                                    name="paid_on"
                                    className={inputClass}
                                    type="date"
                                    value={createForm.data.paid_on}
                                    onChange={(event) => createForm.setData('paid_on', event.target.value)}
                                />
                            </div>
                            {can_manage && createForm.data.funding_state !== 'paga_pelo_cliente' && (
                                <div>
                                    <label htmlFor="expense-payment-account">Registrar saída no caixa (opcional)</label>
                                    <select
                                        id="expense-payment-account"
                                        name="payment_account_id"
                                        className={inputClass}
                                        value={createForm.data.payment_account_id}
                                        onChange={(event) =>
                                            createForm.setData('payment_account_id', event.target.value)
                                        }
                                    >
                                        <option value="">Não lançar</option>
                                        {accounts
                                            .filter((account) => account.active)
                                            .map((account) => (
                                                <option key={account.id} value={account.id}>
                                                    {account.name}
                                                </option>
                                            ))}
                                    </select>
                                </div>
                            )}
                            <div>
                                <label htmlFor="expense-description">Descrição (até 140 caracteres)</label>
                                <input
                                    id="expense-description"
                                    name="description"
                                    className={inputClass}
                                    maxLength={140}
                                    value={createForm.data.description}
                                    onChange={(event) => createForm.setData('description', event.target.value)}
                                    required
                                />
                            </div>
                            <div>
                                <label htmlFor="expense-supplier">Fornecedor (opcional; até 80 caracteres)</label>
                                <input
                                    id="expense-supplier"
                                    name="supplier"
                                    className={inputClass}
                                    maxLength={80}
                                    value={createForm.data.supplier}
                                    onChange={(event) => createForm.setData('supplier', event.target.value)}
                                />
                            </div>
                            <label className="flex min-h-12 items-center gap-2">
                                <input
                                    name="reimbursable"
                                    type="checkbox"
                                    checked={createForm.data.reimbursable}
                                    onChange={(event) => createForm.setData('reimbursable', event.target.checked)}
                                />{' '}
                                Reembolsável pelo cliente
                            </label>
                            <div className="sm:col-span-2">
                                <button className={buttonClass} disabled={createForm.processing}>
                                    Salvar despesa
                                </button>
                            </div>
                            <div className="sm:col-span-2">
                                <ErrorMessages errors={createForm.errors} />
                            </div>
                        </form>
                    </section>
                )}

                {can_manage && filteredEligible.length > 0 && (
                    <section
                        aria-labelledby="request-title"
                        className="rounded-xl border border-slate-200 bg-white p-5"
                    >
                        <h2 id="request-title" className="text-lg font-semibold">
                            Solicitar reembolso ao cliente
                        </h2>
                        <p className="mt-1 text-sm text-slate-600">
                            Selecione despesas de um mesmo cliente. Todas precisam ter comprovante.
                        </p>
                        <div className="mt-3 grid gap-2">
                            {filteredEligible.map((expense) => {
                                const checked = selected.includes(expense.id);
                                const netCents = (
                                    BigInt(expense.amount_cents) - BigInt(expense.opponent_reimbursed_cents)
                                ).toString();
                                return (
                                    <label key={expense.id} className="flex min-h-11 items-center gap-3">
                                        <input
                                            type="checkbox"
                                            checked={checked}
                                            disabled={
                                                selectedClientId !== null && selectedClientId !== expense.contact_id
                                            }
                                            onChange={() => {
                                                const next = checked
                                                    ? selected.filter((id) => id !== expense.id)
                                                    : [...selected, expense.id];
                                                setSelected(next);
                                                requestForm.setData('expense_ids', next);
                                            }}
                                        />
                                        {expense.case_reference} · {expense.contact_name ?? 'Cliente não informado'} ·{' '}
                                        {expense.description} · {money(netCents)} ·{' '}
                                        {expense.receipt_count > 0
                                            ? 'com comprovante'
                                            : `sem comprovante (despesa ${expense.id})`}
                                    </label>
                                );
                            })}
                        </div>
                        <form className="mt-4 flex flex-wrap items-end gap-3" onSubmit={submitRequest}>
                            <div>
                                <label htmlFor="reimbursement-due">Vencimento do título</label>
                                <input
                                    id="reimbursement-due"
                                    className={inputClass}
                                    type="date"
                                    value={requestForm.data.due_on}
                                    onChange={(event) => requestForm.setData('due_on', event.target.value)}
                                    required
                                />
                            </div>
                            <button className={buttonClass} disabled={requestForm.processing || selected.length === 0}>
                                Criar título de reembolso
                            </button>
                            <ErrorMessages errors={requestForm.errors} />
                        </form>
                    </section>
                )}

                <section aria-labelledby="expense-list-title" className="grid gap-3">
                    <div className="flex flex-wrap items-end justify-between gap-3">
                        <div>
                            <h2 id="expense-list-title" className="text-lg font-semibold">
                                Despesas registradas
                            </h2>
                            <p className="text-sm text-slate-600">
                                {filteredTotal} registros · total {money(totalCents)} · página {currentPage}
                            </p>
                        </div>
                        {!is_case_context && (
                            <search aria-label="Filtros de despesas">
                                <form
                                    method="get"
                                    action="/erp/financeiro/despesas"
                                    className="flex flex-wrap items-end gap-2"
                                >
                                    <label className="grid gap-1 text-sm">
                                        Processo
                                        <input
                                            className={`${inputClass} min-w-32`}
                                            name="case_id"
                                            inputMode="numeric"
                                        />
                                    </label>
                                    <label className="grid gap-1 text-sm">
                                        Cliente
                                        <input
                                            className={`${inputClass} min-w-32`}
                                            name="contact_id"
                                            inputMode="numeric"
                                            defaultValue={contact_id ?? ''}
                                        />
                                    </label>
                                    <label className="grid gap-1 text-sm">
                                        Situação
                                        <select className={inputClass} name="status">
                                            <option value="">Todas</option>
                                            {Object.entries(statusLabel).map(([key, label]) => (
                                                <option key={key} value={key}>
                                                    {label}
                                                </option>
                                            ))}
                                        </select>
                                    </label>
                                    <label className="grid gap-1 text-sm">
                                        Custeio
                                        <select className={inputClass} name="funding_state">
                                            <option value="">Todos</option>
                                            {Object.entries(funding).map(([key, label]) => (
                                                <option key={key} value={key}>
                                                    {label}
                                                </option>
                                            ))}
                                        </select>
                                    </label>
                                    <button className={buttonClass}>Filtrar</button>
                                </form>
                            </search>
                        )}
                    </div>
                    <div
                        className="overflow-x-auto rounded-lg border border-slate-200"
                        tabIndex={0}
                        role="region"
                        aria-label="Tabela de despesas; role horizontalmente para ver todas as colunas"
                    >
                        <table className="min-w-[1120px] w-full text-left text-sm">
                            <caption className="sr-only">Despesas registradas por processo</caption>
                            <thead className="bg-slate-50">
                                <tr>
                                    <th scope="col" className="p-3">
                                        Despesa
                                    </th>
                                    <th scope="col" className="p-3">
                                        Data
                                    </th>
                                    <th scope="col" className="p-3">
                                        Valor
                                    </th>
                                    <th scope="col" className="p-3">
                                        Processo / cliente
                                    </th>
                                    <th scope="col" className="p-3">
                                        Situação
                                    </th>
                                    <th scope="col" className="p-3">
                                        Comprovantes
                                    </th>
                                    <th scope="col" className="p-3">
                                        Ações
                                    </th>
                                </tr>
                            </thead>
                            <tbody className="divide-y divide-slate-200">
                                {expenses.map((expense) => (
                                    <ExpenseRow
                                        key={expense.id}
                                        expense={expense}
                                        accounts={accounts}
                                        categories={categories}
                                        canManage={can_manage}
                                        canLog={can_log}
                                    />
                                ))}
                            </tbody>
                        </table>
                    </div>
                    {expenses.length === 0 && (
                        <p className="rounded-lg border border-dashed p-6 text-center text-slate-600">
                            Nenhuma despesa encontrada.
                        </p>
                    )}
                    {filteredTotal > perPage && (
                        <nav className="flex items-center justify-between gap-3" aria-label="Paginação de despesas">
                            <a
                                className={`${buttonClass} ${currentPage <= 1 ? 'pointer-events-none opacity-50' : ''}`}
                                aria-disabled={currentPage <= 1}
                                href={pageHref(currentPage - 1)}
                            >
                                Página anterior
                            </a>
                            <p className="text-sm text-slate-600">
                                {Math.min((currentPage - 1) * perPage + 1, filteredTotal)}–
                                {Math.min(currentPage * perPage, filteredTotal)} de {filteredTotal}
                            </p>
                            <a
                                className={`${buttonClass} ${currentPage * perPage >= filteredTotal ? 'pointer-events-none opacity-50' : ''}`}
                                aria-disabled={currentPage * perPage >= filteredTotal}
                                href={pageHref(currentPage + 1)}
                            >
                                Próxima página
                            </a>
                        </nav>
                    )}
                </section>
            </main>
        </ErpLayout>
    );
}

function pageHref(page: number) {
    const params = new URLSearchParams(window.location.search);
    params.set('page', String(page));
    return `${window.location.pathname}?${params.toString()}`;
}
