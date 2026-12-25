import type { InertiaFormProps } from '@inertiajs/react';

import { invoicingText as text } from '../../../i18n/invoicing';
import {
    Button,
    Card,
    CardDescription,
    CardTitle,
    FormField,
    Input,
    Select,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import {
    brDate,
    type ExpenseQueueItem,
    groupBy,
    hours,
    money,
    type QueueItem,
    type RestrictedExpenseRow,
    type RestrictedRow,
    shortMonth,
    sumCents,
} from './invoicing-types';
import { Notice } from './Notice';
import { useSimplesHint } from './useSimplesHint';

export type DraftCreateData = {
    client_id: number;
    time_entry_ids: number[];
    expense_ids: number[];
    competence_month: string;
    public_body_payer: boolean;
    client_is_company: boolean | null;
    client_is_simples_nacional: boolean | null;
    free_text: string;
};
export type DraftCreateForm = InertiaFormProps<DraftCreateData>;
export type Selection = {
    selected: number[];
    selectedExpenses: number[];
    toggleTime: (id: number, checked: boolean) => void;
    toggleExpense: (id: number, checked: boolean) => void;
};

const checkbox = 'ax-focus-ring size-5 accent-primary';
const tall = 'h-12 text-base';

function ClassificationField({ create }: { create: DraftCreateForm }) {
    const value = create.data.client_is_company === null ? '' : String(create.data.client_is_company);
    return (
        <FormField label={text.clientClassification} hint={text.classificationFutureNotice} className="max-w-sm">
            <Select
                className={tall}
                value={value}
                onChange={(event) => {
                    const next = event.target.value === '' ? null : event.target.value === 'true';
                    create.setData('client_is_company', next);
                    if (next === false) create.setData('client_is_simples_nacional', null);
                }}
            >
                <option value="">{text.keepClassification}</option>
                <option value="false">{text.individual}</option>
                <option value="true">{text.company}</option>
            </Select>
        </FormField>
    );
}

function SimplesField({ create }: { create: DraftCreateForm }) {
    const hint = useSimplesHint();
    const value = create.data.client_is_simples_nacional === null ? '' : String(create.data.client_is_simples_nacional);
    return (
        <FormField label={text.clientSimplesLabel} hint={hint} className="max-w-sm">
            <Select
                className={tall}
                value={value}
                onChange={(event) =>
                    create.setData(
                        'client_is_simples_nacional',
                        event.target.value === '' ? null : event.target.value === 'true',
                    )
                }
            >
                <option value="">{text.clientSimplesKeep}</option>
                <option value="false">{text.clientSimplesNo}</option>
                <option value="true">{text.clientSimplesYes}</option>
            </Select>
        </FormField>
    );
}

function DraftOptions({ create, canAddManual }: { create: DraftCreateForm; canAddManual: boolean }) {
    return (
        <>
            <FormField label={text.competence} className="max-w-xs">
                <Input
                    className={tall}
                    type="month"
                    value={shortMonth(create.data.competence_month)}
                    onChange={(event) => create.setData('competence_month', `${event.target.value}-01`)}
                />
            </FormField>
            <label className="flex items-start gap-3 text-sm text-foreground">
                <input
                    className={`${checkbox} mt-1`}
                    type="checkbox"
                    checked={create.data.public_body_payer}
                    onChange={(event) => create.setData('public_body_payer', event.target.checked)}
                />
                <span>
                    {text.publicPayer} <span className="block text-foreground-muted">{text.publicPayerNotice}</span>
                </span>
            </label>
            {canAddManual && <ClassificationField create={create} />}
            {create.data.client_is_company !== false && <SimplesField create={create} />}
            <FormField
                label={text.freeTextLabel}
                hint={<span className="text-warning-emphasis">{text.freeTextNotice}</span>}
                className="max-w-xl"
            >
                <Input
                    className={tall}
                    maxLength={255}
                    value={create.data.free_text}
                    onChange={(event) => create.setData('free_text', event.target.value)}
                />
            </FormField>
        </>
    );
}

function CaseRow({ row, selection }: { row: QueueItem; selection: Selection }) {
    return (
        <TableRow>
            <TableCell>
                <input
                    className={checkbox}
                    type="checkbox"
                    aria-label={text.includeActivity(row.time_entry_id)}
                    checked={selection.selected.includes(row.time_entry_id)}
                    onChange={(event) => selection.toggleTime(row.time_entry_id, event.target.checked)}
                />
            </TableCell>
            <TableCell className="tabular-nums">{hours(row.minutes)}</TableCell>
            <TableCell>{row.band_code}</TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">{money(row.amount_cents)}</TableCell>
        </TableRow>
    );
}

function CaseTable({ caseRows, selection }: { caseRows: QueueItem[]; selection: Selection }) {
    const label = caseRows[0]?.case_label ?? '';
    const caseTotal = sumCents(caseRows.filter((row) => selection.selected.includes(row.time_entry_id)));
    return (
        <div className="grid gap-2">
            <h4 className="text-sm font-semibold text-foreground">
                {text.caseSelectedTotal(label, money(caseTotal.toString()))}
            </h4>
            <Table caption={text.caseActivities(label)} captionHidden>
                <TableHead>
                    <tr>
                        <TableHeaderCell>
                            <span className="sr-only">{text.select}</span>
                        </TableHeaderCell>
                        <TableHeaderCell>{text.hours}</TableHeaderCell>
                        <TableHeaderCell>{text.band}</TableHeaderCell>
                        <TableHeaderCell>{text.amount}</TableHeaderCell>
                    </tr>
                </TableHead>
                <TableBody>
                    {caseRows.map((row) => (
                        <CaseRow key={row.time_entry_id} row={row} selection={selection} />
                    ))}
                </TableBody>
            </Table>
        </div>
    );
}

function ExpenseTable({ expenseRows, selection }: { expenseRows: ExpenseQueueItem[]; selection: Selection }) {
    return (
        <div className="grid gap-2">
            <h4 className="text-sm font-semibold text-foreground">{text.reimbursableExpenses}</h4>
            <Table caption={text.reimbursableExpenses} captionHidden>
                <TableHead>
                    <tr>
                        <TableHeaderCell>
                            <span className="sr-only">{text.select}</span>
                        </TableHeaderCell>
                        <TableHeaderCell>{text.case}</TableHeaderCell>
                        <TableHeaderCell>{text.incurredOn}</TableHeaderCell>
                        <TableHeaderCell>{text.amount}</TableHeaderCell>
                    </tr>
                </TableHead>
                <TableBody>
                    {expenseRows.map((row) => (
                        <TableRow key={row.expense_id}>
                            <TableCell>
                                <input
                                    className={checkbox}
                                    type="checkbox"
                                    aria-label={text.includeExpense(row.expense_id)}
                                    checked={selection.selectedExpenses.includes(row.expense_id)}
                                    onChange={(event) => selection.toggleExpense(row.expense_id, event.target.checked)}
                                />
                            </TableCell>
                            <TableCell>{row.case_label}</TableCell>
                            <TableCell className="tabular-nums">{brDate(row.incurred_on)}</TableCell>
                            <TableCell className="whitespace-nowrap tabular-nums">{money(row.amount_cents)}</TableCell>
                        </TableRow>
                    ))}
                </TableBody>
            </Table>
        </div>
    );
}

type ClientGroupProps = {
    rows: QueueItem[];
    expenseRows: ExpenseQueueItem[];
    selection: Selection;
    creating: boolean;
    onCreate: () => void;
};

function ClientGroup({ rows, expenseRows, selection, creating, onCreate }: ClientGroupProps) {
    const chosen = rows.filter((row) => selection.selected.includes(row.time_entry_id));
    const chosenExpenses = expenseRows.filter((row) => selection.selectedExpenses.includes(row.expense_id));
    const selectedTotal = sumCents(chosen) + sumCents(chosenExpenses);
    return (
        <div className="grid gap-3 border-t border-border pt-4">
            <div className="flex flex-wrap items-baseline justify-between gap-2">
                <h3 className="font-semibold text-foreground">{rows[0]?.client_name ?? expenseRows[0]?.client_name}</h3>
                <p className="text-sm tabular-nums">{text.clientSelectedTotal(money(selectedTotal.toString()))}</p>
            </div>
            {Object.entries(groupBy(rows, (row) => row.case_label)).map(([caseLabel, caseRows]) => (
                <CaseTable key={caseLabel} caseRows={caseRows} selection={selection} />
            ))}
            {expenseRows.length > 0 && <ExpenseTable expenseRows={expenseRows} selection={selection} />}
            <Button
                variant="secondary"
                className="justify-self-start"
                disabled={creating || (chosen.length === 0 && chosenExpenses.length === 0)}
                onClick={onCreate}
            >
                {text.createDraft}
            </Button>
        </div>
    );
}

function RestrictedList({
    restricted,
    restrictedExpenses,
}: {
    restricted: RestrictedRow[];
    restrictedExpenses: RestrictedExpenseRow[];
}) {
    const box = 'rounded-control border border-border bg-surface-subtle p-3 text-sm';
    return (
        <>
            {restricted.map((row, index) => (
                <div key={`${row.client_id}-${index}`} className={box}>
                    <strong>{row.client_name}</strong>
                    <span className="block">
                        {text.restrictedCount(row.count)} · {money(row.amount_cents)} {text.restrictedApprovedHours}
                    </span>
                </div>
            ))}
            {restrictedExpenses.map((row, index) => (
                <div key={`expense-${row.client_id}-${index}`} className={box}>
                    <strong>{row.client_name}</strong>
                    <span className="block">
                        {text.restrictedExpenseCount(row.count)} · {money(row.amount_cents)}
                    </span>
                </div>
            ))}
        </>
    );
}

export type QueueSectionProps = {
    queue: QueueItem[];
    expenseQueue: ExpenseQueueItem[];
    restricted: RestrictedRow[];
    restrictedExpenses: RestrictedExpenseRow[];
    legalForm: string;
    taxRegime: string;
    issFixo: boolean;
    canAddManual: boolean;
    create: DraftCreateForm;
    selection: Selection;
    creating: boolean;
    onCreate: (clientId: number, rows: QueueItem[], expenseRows: ExpenseQueueItem[]) => void;
};

function RegimeNotice({ legalForm, taxRegime }: { legalForm: string; taxRegime: string }) {
    if (legalForm === 'autonomo_pf')
        return (
            <Notice role="status" tone="warning">
                {text.autonomousNotice}
            </Notice>
        );
    if (taxRegime === 'simples_nacional')
        return (
            <Notice role="status" tone="warning">
                {text.simplesNotice}
            </Notice>
        );
    return null;
}

function ClientGroups(props: QueueSectionProps) {
    const queueByClient = groupBy(props.queue, (row) => row.client_id);
    const expensesByClient = groupBy(props.expenseQueue, (row) => row.client_id);
    const clientIds = [...new Set([...Object.keys(queueByClient), ...Object.keys(expensesByClient)])];
    return (
        <>
            {clientIds.map((clientId) => {
                const rows = queueByClient[clientId] ?? [];
                const expenseRows = expensesByClient[clientId] ?? [];
                return (
                    <ClientGroup
                        key={clientId}
                        rows={rows}
                        expenseRows={expenseRows}
                        selection={props.selection}
                        creating={props.creating}
                        onCreate={() => props.onCreate(Number(clientId), rows, expenseRows)}
                    />
                );
            })}
        </>
    );
}

export function QueueSection(props: QueueSectionProps) {
    const empty =
        !props.queue.length &&
        !props.expenseQueue.length &&
        !props.restricted.length &&
        !props.restrictedExpenses.length;
    return (
        <Card as="section" className="grid gap-4 p-4 sm:p-6" aria-labelledby="queue-title">
            <div>
                <CardTitle as="h2" id="queue-title">
                    {text.queueTitle}
                </CardTitle>
                <CardDescription>{text.queueDescription}</CardDescription>
            </div>
            <RegimeNotice legalForm={props.legalForm} taxRegime={props.taxRegime} />
            {props.issFixo && <p className="text-sm text-foreground">{text.issFixedShort}</p>}
            <DraftOptions create={props.create} canAddManual={props.canAddManual} />
            <ClientGroups {...props} />
            <RestrictedList restricted={props.restricted} restrictedExpenses={props.restrictedExpenses} />
            {empty && <p className="text-sm text-foreground-muted">{text.noQueue}</p>}
        </Card>
    );
}
