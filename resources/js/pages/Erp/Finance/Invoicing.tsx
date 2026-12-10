import { Head, Link, router, useForm } from '@inertiajs/react';
import { useMemo, useState } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatFinanceCents } from '../../../i18n/finance-money';
import { invoicingText as text } from '../../../i18n/invoicing';

type QueueItem = {
    time_entry_id: number;
    client_id: number;
    client_name: string;
    case_label: string;
    minutes: number;
    band_code: string;
    amount_cents: string;
};
type ExpenseQueueItem = {
    expense_id: number;
    client_id: number;
    client_name: string;
    case_label: string;
    incurred_on: string;
    amount_cents: string;
};
type Invoice = {
    id: number;
    client_contact_id: number;
    client_name: string;
    status: string;
    invoice_number: string | null;
    issued_on: string | null;
    due_on: string | null;
    competence_month: string;
    gross_cents: string;
    expense_cents: string;
    irrf_cents: string;
    csrf_cents: string;
    iss_cents: string;
    net_cents: string;
    nsfe_number: string | null;
    nsfe_issued_on: string | null;
    has_nsfe_xml: boolean;
    has_free_text: boolean;
};
type DraftItem = {
    id: number;
    invoice_id: number;
    kind: string;
    description: string;
    quantity_minutes: number | null;
    amount_cents: string;
};
type WithholdingPreview = {
    gross_cents: string;
    irrf_cents: string;
    csrf_cents: string;
    iss_cents: string;
    net_cents: string;
};
type Category = { id: number; code: string; name: string; nature: string; active: boolean };
type Props = {
    firm: { name: string };
    queue: QueueItem[];
    expense_queue: ExpenseQueueItem[];
    restricted: { client_id: number; client_name: string; case_label: string; count: number; amount_cents: string }[];
    restricted_expenses: { client_id: number; client_name: string; count: number; amount_cents: string }[];
    invoices: Invoice[];
    drafts: Record<number, DraftItem[]>;
    withholding_previews?: Record<number, WithholdingPreview>;
    categories: Category[];
    can_manage: boolean;
    can_add_manual: boolean;
    month: string;
    today: string;
    legal_form: string;
    tax_regime: string;
    iss_retention_bps: number;
    iss_fixo: boolean;
    filters: { status: string | null; client_id: number | null; month: string | null };
};

const field = 'min-h-12 w-full rounded-md border border-slate-300 px-3 py-2 text-base';
const button =
    'inline-flex min-h-11 items-center justify-center rounded-md border border-slate-300 px-3 py-2 text-sm font-semibold hover:bg-slate-100 disabled:cursor-not-allowed disabled:opacity-60';
const money = (value: string) => formatFinanceCents(value);

function WithholdingPreviewBox({ preview }: { preview: WithholdingPreview }) {
    const labels = text.withholdingPreview;
    return (
        <section aria-label={labels.title} className="rounded-md border border-slate-200 bg-slate-50 p-3 text-sm">
            <h4 className="font-semibold">{labels.title}</h4>
            <dl className="mt-2 grid grid-cols-2 gap-x-3 gap-y-1">
                <dt>{labels.gross}</dt>
                <dd className="text-right">{money(preview.gross_cents)}</dd>
                <dt>{labels.irrf}</dt>
                <dd className="text-right">{money(preview.irrf_cents)}</dd>
                <dt>{labels.csrf}</dt>
                <dd className="text-right">{money(preview.csrf_cents)}</dd>
                <dt>{labels.iss}</dt>
                <dd className="text-right">{money(preview.iss_cents)}</dd>
                <dt className="font-semibold">{labels.net}</dt>
                <dd className="text-right font-semibold">{money(preview.net_cents)}</dd>
            </dl>
            <p className="mt-2 text-xs text-slate-600">{labels.note}</p>
        </section>
    );
}
const shortMonth = (value: string) => value.slice(0, 7);
const hours = (minutes: number) => `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}`;
const statusLabel = (status: string) =>
    status === 'rascunho' ? text.draftStatus : status === 'emitida' ? text.issuedStatus : text.canceledStatus;

export default function InvoicingPage(props: Props) {
    const [selected, setSelected] = useState<number[]>(props.queue.map((item) => item.time_entry_id));
    const [selectedExpenses, setSelectedExpenses] = useState<number[]>(
        props.expense_queue.map((item) => item.expense_id),
    );
    const [creating, setCreating] = useState(false);
    const queueByClient = useMemo(
        () =>
            props.queue.reduce<Record<number, QueueItem[]>>((groups, row) => {
                (groups[row.client_id] ??= []).push(row);
                return groups;
            }, {}),
        [props.queue],
    );
    const expensesByClient = useMemo(
        () =>
            props.expense_queue.reduce<Record<number, ExpenseQueueItem[]>>((groups, row) => {
                (groups[row.client_id] ??= []).push(row);
                return groups;
            }, {}),
        [props.expense_queue],
    );
    const clientIds = [...new Set([...Object.keys(queueByClient), ...Object.keys(expensesByClient)])];
    const create = useForm({
        client_id: 0,
        time_entry_ids: [] as number[],
        expense_ids: [] as number[],
        competence_month: props.month,
        public_body_payer: false,
        client_is_company: null as boolean | null,
        free_text: '',
    });
    const defaultCategory = props.categories.find(
        (category) => category.code === 'honorarios_contratuais' && category.active,
    )?.id;
    const submitDraft = (clientId: number, rows: QueueItem[], expenseRows: ExpenseQueueItem[]) => {
        const timeEntryIds = rows.filter((row) => selected.includes(row.time_entry_id)).map((row) => row.time_entry_id);
        const expenseIds = expenseRows
            .filter((row) => selectedExpenses.includes(row.expense_id))
            .map((row) => row.expense_id);
        router.post(
            '/erp/financeiro/faturamento',
            { ...create.data, client_id: clientId, time_entry_ids: timeEntryIds, expense_ids: expenseIds },
            {
                preserveScroll: true,
                onStart: () => setCreating(true),
                onFinish: () => setCreating(false),
            },
        );
    };

    return (
        <ErpLayout firmName={props.firm.name} title={text.title} compact>
            <Head title={text.title} />
            <main className="mx-auto grid max-w-7xl gap-8 px-4 py-6 sm:px-6">
                <header className="grid gap-3 sm:flex sm:items-end sm:justify-between">
                    <div>
                        <p className="text-sm text-slate-600">{text.finance}</p>
                        <h1 className="text-2xl font-semibold">{text.title}</h1>
                        <p className="mt-1 text-sm text-slate-600">{text.subtitle}</p>
                    </div>
                    <Link className={button} href="/erp/financeiro">
                        {text.backToFinance}
                    </Link>
                </header>

                {props.can_manage && (
                    <IssSettingsForm retentionBps={props.iss_retention_bps} issFixo={props.iss_fixo} />
                )}

                {props.can_manage && (
                    <section
                        className="grid gap-4 rounded-xl border border-slate-200 bg-white p-4 sm:p-6"
                        aria-labelledby="queue-title"
                    >
                        <div>
                            <h2 id="queue-title" className="text-lg font-semibold">
                                {text.queueTitle}
                            </h2>
                            <p className="text-sm text-slate-600">{text.queueDescription}</p>
                        </div>
                        {props.legal_form === 'autonomo_pf' ? (
                            <p role="status" className="rounded-md bg-amber-50 p-3 text-sm text-amber-900">
                                {text.autonomousNotice}
                            </p>
                        ) : props.tax_regime === 'simples_nacional' ? (
                            <p role="status" className="rounded-md bg-amber-50 p-3 text-sm text-amber-900">
                                {text.simplesNotice}
                            </p>
                        ) : null}
                        {props.iss_fixo && <p className="text-sm text-slate-700">{text.issFixedShort}</p>}
                        <label className="grid max-w-xs gap-1 text-sm font-medium">
                            {text.competence}
                            <input
                                className={field}
                                type="month"
                                value={shortMonth(create.data.competence_month)}
                                onChange={(event) => create.setData('competence_month', `${event.target.value}-01`)}
                            />
                        </label>
                        <label className="flex items-start gap-3 text-sm">
                            <input
                                className="mt-1 size-5"
                                type="checkbox"
                                checked={create.data.public_body_payer}
                                onChange={(event) => create.setData('public_body_payer', event.target.checked)}
                            />
                            <span>
                                {text.publicPayer}{' '}
                                <span className="block text-slate-600">{text.publicPayerNotice}</span>
                            </span>
                        </label>
                        {props.can_add_manual && (
                            <label className="grid max-w-sm gap-1 text-sm">
                                {text.clientClassification}
                                <select
                                    className={field}
                                    value={
                                        create.data.client_is_company === null
                                            ? ''
                                            : String(create.data.client_is_company)
                                    }
                                    onChange={(event) =>
                                        create.setData(
                                            'client_is_company',
                                            event.target.value === '' ? null : event.target.value === 'true',
                                        )
                                    }
                                >
                                    <option value="">{text.keepClassification}</option>
                                    <option value="false">{text.individual}</option>
                                    <option value="true">{text.company}</option>
                                </select>
                                <span className="text-slate-600">{text.classificationFutureNotice}</span>
                            </label>
                        )}
                        <label className="grid max-w-xl gap-1 text-sm font-medium">
                            {text.freeTextLabel}
                            <input
                                className={field}
                                maxLength={255}
                                value={create.data.free_text}
                                onChange={(event) => create.setData('free_text', event.target.value)}
                            />
                            <span className="font-normal text-amber-800">{text.freeTextNotice}</span>
                        </label>

                        {clientIds.map((clientId) => {
                            const rows = queueByClient[Number(clientId)] ?? [];
                            const expenseRows = expensesByClient[Number(clientId)] ?? [];
                            const cases = rows.reduce<Record<string, QueueItem[]>>((groups, row) => {
                                (groups[row.case_label] ??= []).push(row);
                                return groups;
                            }, {});
                            const selectedTotal =
                                rows
                                    .filter((row) => selected.includes(row.time_entry_id))
                                    .reduce((sum, row) => sum + BigInt(row.amount_cents), 0n) +
                                expenseRows
                                    .filter((row) => selectedExpenses.includes(row.expense_id))
                                    .reduce((sum, row) => sum + BigInt(row.amount_cents), 0n);
                            return (
                                <div key={clientId} className="grid gap-3 border-t border-slate-200 pt-4">
                                    <div className="flex flex-wrap items-baseline justify-between gap-2">
                                        <h3 className="font-semibold">
                                            {rows[0]?.client_name ?? expenseRows[0]?.client_name}
                                        </h3>
                                        <p className="text-sm">
                                            {text.clientSelectedTotal(money(selectedTotal.toString()))}
                                        </p>
                                    </div>
                                    {Object.entries(cases).map(([caseLabel, caseRows]) => {
                                        const caseTotal = caseRows
                                            .filter((row) => selected.includes(row.time_entry_id))
                                            .reduce((sum, row) => sum + BigInt(row.amount_cents), 0n);
                                        return (
                                            <div key={caseLabel} className="grid gap-2">
                                                <h4 className="text-sm font-semibold">
                                                    {text.caseSelectedTotal(
                                                        caseRows[0]?.case_label ?? '',
                                                        money(caseTotal.toString()),
                                                    )}
                                                </h4>
                                                <div
                                                    className="overflow-x-auto rounded-md border border-slate-200"
                                                    role="region"
                                                    aria-label={text.caseActivities(caseRows[0]?.case_label ?? '')}
                                                    tabIndex={0}
                                                >
                                                    <table className="min-w-full text-left text-sm">
                                                        <thead className="bg-slate-50">
                                                            <tr>
                                                                <th className="p-3">
                                                                    <span className="sr-only">{text.select}</span>
                                                                </th>
                                                                <th className="p-3">{text.hours}</th>
                                                                <th className="p-3">{text.band}</th>
                                                                <th className="p-3">{text.amount}</th>
                                                            </tr>
                                                        </thead>
                                                        <tbody>
                                                            {caseRows.map((row) => (
                                                                <tr
                                                                    key={row.time_entry_id}
                                                                    className="border-t border-slate-200"
                                                                >
                                                                    <td className="p-3">
                                                                        <input
                                                                            className="size-5"
                                                                            type="checkbox"
                                                                            aria-label={text.includeActivity(
                                                                                row.time_entry_id,
                                                                            )}
                                                                            checked={selected.includes(
                                                                                row.time_entry_id,
                                                                            )}
                                                                            onChange={(event) =>
                                                                                setSelected((current) =>
                                                                                    event.target.checked
                                                                                        ? [
                                                                                              ...current,
                                                                                              row.time_entry_id,
                                                                                          ]
                                                                                        : current.filter(
                                                                                              (id) =>
                                                                                                  id !==
                                                                                                  row.time_entry_id,
                                                                                          ),
                                                                                )
                                                                            }
                                                                        />
                                                                    </td>
                                                                    <td className="p-3">{hours(row.minutes)}</td>
                                                                    <td className="p-3">{row.band_code}</td>
                                                                    <td className="whitespace-nowrap p-3">
                                                                        {money(row.amount_cents)}
                                                                    </td>
                                                                </tr>
                                                            ))}
                                                        </tbody>
                                                    </table>
                                                </div>
                                            </div>
                                        );
                                    })}
                                    {expenseRows.length > 0 && (
                                        <div className="grid gap-2">
                                            <h4 className="text-sm font-semibold">{text.reimbursableExpenses}</h4>
                                            <div
                                                className="overflow-x-auto rounded-md border border-slate-200"
                                                role="region"
                                                aria-label={text.reimbursableExpenses}
                                                tabIndex={0}
                                            >
                                                <table className="min-w-full text-left text-sm">
                                                    <thead className="bg-slate-50">
                                                        <tr>
                                                            <th className="p-3">
                                                                <span className="sr-only">{text.select}</span>
                                                            </th>
                                                            <th className="p-3">{text.case}</th>
                                                            <th className="p-3">{text.incurredOn}</th>
                                                            <th className="p-3">{text.amount}</th>
                                                        </tr>
                                                    </thead>
                                                    <tbody>
                                                        {expenseRows.map((row) => (
                                                            <tr
                                                                key={row.expense_id}
                                                                className="border-t border-slate-200"
                                                            >
                                                                <td className="p-3">
                                                                    <input
                                                                        className="size-5"
                                                                        type="checkbox"
                                                                        aria-label={text.includeExpense(row.expense_id)}
                                                                        checked={selectedExpenses.includes(
                                                                            row.expense_id,
                                                                        )}
                                                                        onChange={(event) =>
                                                                            setSelectedExpenses((current) =>
                                                                                event.target.checked
                                                                                    ? [...current, row.expense_id]
                                                                                    : current.filter(
                                                                                          (value) =>
                                                                                              value !== row.expense_id,
                                                                                      ),
                                                                            )
                                                                        }
                                                                    />
                                                                </td>
                                                                <td className="p-3">{row.case_label}</td>
                                                                <td className="p-3">
                                                                    {row.incurred_on.split('-').reverse().join('/')}
                                                                </td>
                                                                <td className="whitespace-nowrap p-3">
                                                                    {money(row.amount_cents)}
                                                                </td>
                                                            </tr>
                                                        ))}
                                                    </tbody>
                                                </table>
                                            </div>
                                        </div>
                                    )}
                                    <button
                                        className={`${button} justify-self-start`}
                                        type="button"
                                        disabled={
                                            creating ||
                                            (!rows.some((row) => selected.includes(row.time_entry_id)) &&
                                                !expenseRows.some((row) => selectedExpenses.includes(row.expense_id)))
                                        }
                                        onClick={() => submitDraft(Number(clientId), rows, expenseRows)}
                                    >
                                        {text.createDraft}
                                    </button>
                                </div>
                            );
                        })}
                        {props.restricted.map((row, index) => (
                            <div key={`${row.client_id}-${index}`} className="rounded-md bg-slate-50 p-3 text-sm">
                                <strong>{row.client_name}</strong>
                                <span className="block">
                                    {text.restrictedCount(row.count)} · {money(row.amount_cents)}{' '}
                                    {text.restrictedApprovedHours}
                                </span>
                            </div>
                        ))}
                        {props.restricted_expenses.map((row, index) => (
                            <div
                                key={`expense-${row.client_id}-${index}`}
                                className="rounded-md bg-slate-50 p-3 text-sm"
                            >
                                <strong>{row.client_name}</strong>
                                <span className="block">
                                    {text.restrictedExpenseCount(row.count)} · {money(row.amount_cents)}
                                </span>
                            </div>
                        ))}
                        {!props.queue.length &&
                            !props.expense_queue.length &&
                            !props.restricted.length &&
                            !props.restricted_expenses.length && (
                                <p className="text-sm text-slate-600">{text.noQueue}</p>
                            )}
                    </section>
                )}

                <section
                    className="grid gap-4 rounded-xl border border-slate-200 bg-white p-4 sm:p-6"
                    aria-labelledby="invoice-list-title"
                >
                    <div>
                        <h2 id="invoice-list-title" className="text-lg font-semibold">
                            {text.invoices}
                        </h2>
                        <p className="text-sm text-slate-600">{text.nsfeNonBlocking}</p>
                    </div>
                    <form method="get" action="/erp/financeiro/faturamento" className="grid gap-3 sm:grid-cols-4">
                        <label className="grid gap-1">
                            {text.statusFilter}
                            <select className={field} name="status" defaultValue={props.filters.status ?? ''}>
                                <option value="">{text.allStatuses}</option>
                                <option value="rascunho">{text.draftStatus}</option>
                                <option value="emitida">{text.issuedStatus}</option>
                                <option value="cancelada">{text.canceledStatus}</option>
                            </select>
                        </label>
                        <label className="grid gap-1">
                            {text.clientFilter}
                            <input
                                className={field}
                                type="number"
                                min="1"
                                name="client_id"
                                defaultValue={props.filters.client_id ?? ''}
                            />
                        </label>
                        <label className="grid gap-1">
                            {text.competenceFilter}
                            <input
                                className={field}
                                type="month"
                                name="month"
                                defaultValue={props.filters.month ?? ''}
                            />
                        </label>
                        <button className={`${button} self-end`}>{text.filter}</button>
                        <a
                            className={`${button} self-end`}
                            href={`/erp/financeiro/faturamento.csv?status=${encodeURIComponent(props.filters.status ?? '')}&client_id=${encodeURIComponent(String(props.filters.client_id ?? ''))}&month=${encodeURIComponent(props.filters.month ?? '')}`}
                        >
                            {text.exportCsv}
                        </a>
                    </form>
                    <div
                        className="overflow-x-auto rounded-md border border-slate-200"
                        role="region"
                        aria-label={text.invoiceListRegion}
                        tabIndex={0}
                    >
                        <table className="min-w-full text-left text-sm">
                            <thead className="bg-slate-50">
                                <tr>
                                    <th className="p-3">{text.number}</th>
                                    <th className="p-3">{text.client}</th>
                                    <th className="p-3">{text.competence}</th>
                                    <th className="p-3">{text.status}</th>
                                    <th className="p-3">{text.feeGross}</th>
                                    <th className="p-3">{text.reimbursementSubtotal}</th>
                                    <th className="p-3">{text.net}</th>
                                    <th className="p-3">{text.actions}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {props.invoices.map((invoice) => (
                                    <tr key={invoice.id} className="border-t border-slate-200">
                                        <td className="whitespace-nowrap p-3">
                                            {invoice.invoice_number ?? text.draftNumber(invoice.id)}
                                        </td>
                                        <td className="whitespace-nowrap p-3">{invoice.client_name}</td>
                                        <td className="p-3">{shortMonth(invoice.competence_month)}</td>
                                        <td className="p-3">{statusLabel(invoice.status)}</td>
                                        <td className="whitespace-nowrap p-3">{money(invoice.gross_cents)}</td>
                                        <td className="whitespace-nowrap p-3">{money(invoice.expense_cents)}</td>
                                        <td className="whitespace-nowrap p-3">{money(invoice.net_cents)}</td>
                                        <td className="min-w-72 p-3">
                                            <div className="grid gap-3">
                                                {invoice.status === 'rascunho' && props.can_manage ? (
                                                    <>
                                                        <DraftEditor
                                                            invoice={invoice}
                                                            items={props.drafts[invoice.id] ?? []}
                                                            queue={props.queue.filter(
                                                                (row) => row.client_id === invoice.client_contact_id,
                                                            )}
                                                            expenseQueue={props.expense_queue.filter(
                                                                (row) => row.client_id === invoice.client_contact_id,
                                                            )}
                                                            canAddManual={props.can_add_manual}
                                                        />
                                                        {props.withholding_previews?.[invoice.id] ? (
                                                            <WithholdingPreviewBox
                                                                preview={props.withholding_previews[invoice.id]}
                                                            />
                                                        ) : null}
                                                        <EmitForm
                                                            invoiceId={invoice.id}
                                                            categories={props.categories}
                                                            defaultCategory={defaultCategory}
                                                            legalForm={props.legal_form}
                                                            today={props.today}
                                                        />
                                                        <button
                                                            className={button}
                                                            type="button"
                                                            onClick={() =>
                                                                router.delete(
                                                                    `/erp/financeiro/faturamento/${invoice.id}`,
                                                                    { preserveScroll: true },
                                                                )
                                                            }
                                                        >
                                                            {text.removeDraft}
                                                        </button>
                                                    </>
                                                ) : (
                                                    <Link
                                                        className={button}
                                                        href={`/erp/financeiro/faturamento/${invoice.id}/cliente`}
                                                    >
                                                        {props.legal_form === 'autonomo_pf'
                                                            ? text.viewReceipt
                                                            : text.viewClientInvoice}
                                                    </Link>
                                                )}
                                                {invoice.has_free_text && (
                                                    <p role="status" className="text-amber-800">
                                                        {text.freeTextWarning}
                                                    </p>
                                                )}
                                                {invoice.status === 'emitida' && (
                                                    <>
                                                        {props.legal_form !== 'autonomo_pf' && !invoice.nsfe_number && (
                                                            <p role="status" className="text-amber-800">
                                                                {text.nsfeWarning}
                                                            </p>
                                                        )}
                                                        {props.can_manage && (
                                                            <IssuedActions
                                                                invoice={invoice}
                                                                autonomous={props.legal_form === 'autonomo_pf'}
                                                            />
                                                        )}
                                                    </>
                                                )}
                                            </div>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </section>
            </main>
        </ErpLayout>
    );
}

function IssSettingsForm({ retentionBps, issFixo }: { retentionBps: number; issFixo: boolean }) {
    const form = useForm({ iss_retention_percent: (retentionBps / 100).toFixed(2), iss_fixo: issFixo });
    return (
        <section
            className="grid gap-3 rounded-xl border border-slate-200 bg-white p-4 sm:p-6"
            aria-labelledby="iss-settings-title"
        >
            <div>
                <h2 id="iss-settings-title" className="text-lg font-semibold">
                    {text.issSettings}
                </h2>
                <p className="text-sm text-slate-600">{text.issSettingsDescription}</p>
            </div>
            <form
                className="grid max-w-xl gap-4 sm:grid-cols-[minmax(0,1fr)_auto]"
                onSubmit={(event) => {
                    event.preventDefault();
                    form.patch('/erp/financeiro/faturamento/configuracoes', { preserveScroll: true });
                }}
            >
                <label className="grid gap-1 text-sm font-medium">
                    {text.issRetentionRate}
                    <input
                        className={field}
                        type="number"
                        inputMode="decimal"
                        min="0"
                        max="100"
                        step="0.01"
                        value={form.data.iss_retention_percent}
                        onChange={(event) => form.setData('iss_retention_percent', event.target.value)}
                    />
                </label>
                <label className="flex items-center gap-3 text-sm sm:self-end sm:pb-3">
                    <input
                        className="size-5"
                        type="checkbox"
                        checked={form.data.iss_fixo}
                        onChange={(event) => form.setData('iss_fixo', event.target.checked)}
                    />
                    {text.issFixed}
                </label>
                <p className="text-sm text-slate-600 sm:col-span-2">{text.issFixedNote}</p>
                <button className={`${button} justify-self-start`} disabled={form.processing}>
                    {text.saveIssSettings}
                </button>
            </form>
        </section>
    );
}

function EmitForm({
    invoiceId,
    categories,
    defaultCategory,
    legalForm,
    today,
}: {
    invoiceId: number;
    categories: Category[];
    defaultCategory: number | undefined;
    legalForm: string;
    today: string;
}) {
    const form = useForm({ category_id: defaultCategory ? String(defaultCategory) : '', issued_on: today, due_on: '' });
    return (
        <form
            className="grid gap-2"
            onSubmit={(event) => {
                event.preventDefault();
                form.post(`/erp/financeiro/faturamento/${invoiceId}/emissao`, { preserveScroll: true });
            }}
        >
            <label className="grid gap-1">
                {text.revenueCategory}
                <select
                    required
                    className={field}
                    value={form.data.category_id}
                    onChange={(event) => form.setData('category_id', event.target.value)}
                >
                    <option value="">{text.select}</option>
                    {categories
                        .filter(
                            (category) =>
                                category.active &&
                                category.nature === 'receita' &&
                                category.code !== 'reembolso_despesas',
                        )
                        .map((category) => (
                            <option key={category.id} value={category.id}>
                                {category.name}
                                {category.code === 'honorarios_contratuais' ? text.categoryDefault : ''}
                            </option>
                        ))}
                </select>
            </label>
            <label className="grid gap-1">
                {text.issueDate}
                <input
                    required
                    className={field}
                    type="date"
                    value={form.data.issued_on}
                    onChange={(event) => form.setData('issued_on', event.target.value)}
                />
            </label>
            <label className="grid gap-1">
                {text.dueDate}
                <input
                    required
                    className={field}
                    type="date"
                    value={form.data.due_on}
                    onChange={(event) => form.setData('due_on', event.target.value)}
                />
            </label>
            <button className={button} disabled={form.processing}>
                {legalForm === 'autonomo_pf' ? text.emitReceipt : text.emitInvoice}
            </button>
        </form>
    );
}

function IssuedActions({ invoice, autonomous }: { invoice: Invoice; autonomous: boolean }) {
    const nsfe = useForm({
        nsfe_number: invoice.nsfe_number ?? '',
        nsfe_issued_on: invoice.nsfe_issued_on ?? '',
        nsfe_xml: null as File | null,
    });
    const cancel = useForm({ reason: '' });
    const nsfeRecorded = Boolean(invoice.nsfe_number || invoice.nsfe_issued_on || invoice.has_nsfe_xml);
    return (
        <>
            {autonomous ? (
                <p className="text-sm text-slate-600">{text.receiptDocument}</p>
            ) : (
                <>
                    {nsfeRecorded ? (
                        <p role="status" className="text-sm text-slate-600">
                            {text.nsfeImmutable}
                        </p>
                    ) : (
                        <form
                            className="grid gap-2"
                            encType="multipart/form-data"
                            onSubmit={(event) => {
                                event.preventDefault();
                                nsfe.transform((data) => ({
                                    nsfe_number: data.nsfe_number || null,
                                    nsfe_issued_on: data.nsfe_issued_on || null,
                                    nsfe_xml: data.nsfe_xml,
                                }));
                                nsfe.patch(`/erp/financeiro/faturamento/${invoice.id}/nsfe`, { preserveScroll: true });
                            }}
                        >
                            <label className="grid gap-1">
                                {text.nsfeNumber}
                                <input
                                    className={field}
                                    value={nsfe.data.nsfe_number}
                                    onChange={(event) => nsfe.setData('nsfe_number', event.target.value)}
                                />
                            </label>
                            <label className="grid gap-1">
                                {text.nsfeDate}
                                <input
                                    className={field}
                                    type="date"
                                    value={nsfe.data.nsfe_issued_on}
                                    onChange={(event) => nsfe.setData('nsfe_issued_on', event.target.value)}
                                />
                            </label>
                            <label className="grid gap-1">
                                {text.nsfeXml}
                                <input
                                    className={field}
                                    type="file"
                                    accept=".xml,application/xml,text/xml"
                                    onChange={(event) => nsfe.setData('nsfe_xml', event.target.files?.[0] ?? null)}
                                />
                            </label>
                            <button className={button} disabled={nsfe.processing}>
                                {text.recordNsfe}
                            </button>
                        </form>
                    )}
                    {invoice.has_nsfe_xml && (
                        <a className={button} href={`/erp/financeiro/faturamento/${invoice.id}/nsfe.xml`}>
                            {text.downloadNsfeXml}
                        </a>
                    )}
                </>
            )}
            <form
                className="grid gap-2"
                onSubmit={(event) => {
                    event.preventDefault();
                    cancel.post(`/erp/financeiro/faturamento/${invoice.id}/cancelamentos`, { preserveScroll: true });
                }}
            >
                <label className="grid gap-1">
                    {text.cancellationReason}
                    <input
                        className={field}
                        maxLength={160}
                        value={cancel.data.reason}
                        onChange={(event) => cancel.setData('reason', event.target.value)}
                    />
                </label>
                <button className={button} disabled={cancel.processing}>
                    {text.cancelInvoice}
                </button>
            </form>
        </>
    );
}

function DraftEditor({
    invoice,
    items,
    queue,
    expenseQueue,
    canAddManual,
}: {
    invoice: Invoice;
    items: DraftItem[];
    queue: QueueItem[];
    expenseQueue: ExpenseQueueItem[];
    canAddManual: boolean;
}) {
    const addTime = useForm({ time_entry_id: '' });
    const addExpense = useForm({ expense_id: '' });
    const manual = useForm({ description: '', amount_brl: '' });
    const refreshExpense = useForm({ expense_ids: [] as number[] });
    const total = items.reduce((sum, item) => sum + BigInt(item.amount_cents), 0n);
    return (
        <section className="grid gap-3 rounded-md bg-slate-50 p-3" aria-label={text.draftEditor(invoice.id)}>
            <div className="flex flex-wrap justify-between gap-2">
                <h3 className="font-semibold">{text.draftItems}</h3>
                <p className="text-sm">
                    {text.total}: {money(total.toString())}
                </p>
            </div>
            {items.length ? (
                <ul className="grid gap-2">
                    {items.map((item) => (
                        <li
                            key={item.id}
                            className="flex flex-wrap items-center justify-between gap-2 rounded border border-slate-200 bg-white p-2 text-sm"
                        >
                            <span>
                                {item.kind === 'manual'
                                    ? item.description
                                    : item.kind === 'despesa'
                                      ? text.reimbursementLine
                                      : `${text.legalServices} · ${hours(item.quantity_minutes ?? 0)}`}{' '}
                                — {money(item.amount_cents)}
                                {item.kind === 'manual' && (
                                    <span role="status" className="mt-1 block text-xs text-amber-800">
                                        {text.manualFreeTextWarning}
                                    </span>
                                )}
                            </span>
                            <div className="flex flex-wrap gap-2">
                                {item.kind === 'despesa' && (
                                    <button
                                        className={button}
                                        type="button"
                                        disabled={refreshExpense.processing}
                                        onClick={() =>
                                            refreshExpense.patch(
                                                `/erp/financeiro/faturamento/${invoice.id}/itens/${item.id}/despesa`,
                                                { preserveScroll: true },
                                            )
                                        }
                                    >
                                        {text.refreshExpenseAmount}
                                    </button>
                                )}
                                <button
                                    className={button}
                                    type="button"
                                    aria-label={
                                        item.kind === 'manual'
                                            ? text.removeManualItem(item.description)
                                            : item.kind === 'despesa'
                                              ? text.removeExpense
                                              : text.removeTimeItem
                                    }
                                    onClick={() =>
                                        router.delete(`/erp/financeiro/faturamento/${invoice.id}/itens/${item.id}`, {
                                            preserveScroll: true,
                                        })
                                    }
                                >
                                    {text.remove}
                                </button>
                            </div>
                            {refreshExpense.errors.expense_ids && item.kind === 'despesa' && (
                                <p role="alert" className="w-full text-sm text-red-700">
                                    {refreshExpense.errors.expense_ids}
                                </p>
                            )}
                        </li>
                    ))}
                </ul>
            ) : (
                <p className="text-sm text-slate-600">{text.noDraftItems}</p>
            )}
            <form
                className="grid gap-2 sm:grid-cols-[1fr_auto]"
                onSubmit={(event) => {
                    event.preventDefault();
                    addTime.post(`/erp/financeiro/faturamento/${invoice.id}/itens/tempo`, {
                        preserveScroll: true,
                        onSuccess: () => addTime.reset(),
                    });
                }}
            >
                <label className="grid gap-1 text-sm">
                    {text.addApprovedTime}
                    <select
                        className={field}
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
                    </select>
                </label>
                <button className={`${button} self-end`} disabled={addTime.processing || !queue.length}>
                    {text.addHour}
                </button>
            </form>
            {expenseQueue.length > 0 && (
                <form
                    className="grid gap-2 border-t border-slate-200 pt-3 sm:grid-cols-[1fr_auto]"
                    onSubmit={(event) => {
                        event.preventDefault();
                        addExpense.post(`/erp/financeiro/faturamento/${invoice.id}/itens/despesas`, {
                            preserveScroll: true,
                            onSuccess: () => addExpense.reset(),
                        });
                    }}
                >
                    <label className="grid gap-1 text-sm">
                        {text.addReimbursableExpense}
                        <select
                            className={field}
                            value={addExpense.data.expense_id}
                            onChange={(event) => addExpense.setData('expense_id', event.target.value)}
                            required
                        >
                            <option value="">{text.selectExpense}</option>
                            {expenseQueue.map((row) => (
                                <option key={row.expense_id} value={row.expense_id}>
                                    {row.case_label} · {row.incurred_on.split('-').reverse().join('/')} ·{' '}
                                    {money(row.amount_cents)}
                                </option>
                            ))}
                        </select>
                    </label>
                    <button className={`${button} self-end`} disabled={addExpense.processing}>
                        {text.addExpense}
                    </button>
                </form>
            )}
            {canAddManual && (
                <form
                    className="grid gap-2 border-t border-slate-200 pt-3"
                    onSubmit={(event) => {
                        event.preventDefault();
                        manual.post(`/erp/financeiro/faturamento/${invoice.id}/itens/manuais`, {
                            preserveScroll: true,
                            onSuccess: () => manual.reset(),
                        });
                    }}
                >
                    <h4 className="font-semibold">{text.manualItem}</h4>
                    <label className="grid gap-1 text-sm">
                        {text.description}
                        <input
                            className={field}
                            maxLength={140}
                            required
                            value={manual.data.description}
                            onChange={(event) => manual.setData('description', event.target.value)}
                        />
                    </label>
                    <label className="grid gap-1 text-sm">
                        {text.amountBrl}
                        <input
                            className={field}
                            inputMode="decimal"
                            placeholder={text.amountPlaceholder}
                            required
                            value={manual.data.amount_brl}
                            onChange={(event) => manual.setData('amount_brl', event.target.value)}
                        />
                    </label>
                    <button className={`${button} justify-self-start`} disabled={manual.processing}>
                        {text.addManualItem}
                    </button>
                </form>
            )}
        </section>
    );
}
