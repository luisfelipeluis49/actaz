import { Head, router, useForm, usePage } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { buttonClass, controlClass } from '../../../../components/agenda/ui';
import { formatDueDateBR, vencimentosStrings as t } from '../../../../i18n/vencimentos';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Row {
    id: number;
    kind: string;
    kind_label: string;
    title: string;
    notes: string | null;
    legal_case_id: number | null;
    vault_document_id: number | null;
    due_on: string;
    occurrence_index: number;
    recurrence_kind: string;
    lead_days: number[];
    responsible_user_id: number | null;
    status: string;
    snoozed_until: string | null;
    snooze_count: number;
    revision: number;
    days_until: number;
    group: 'overdue' | 'week' | 'thirty' | 'later' | 'closed';
    case_label: string | null;
    responsible_name: string | null;
    can_act: boolean;
    can_reassign: boolean;
}

interface Filters {
    kind: string | null;
    responsible: string | null;
    case: string | null;
    status: string | null;
}

interface Props {
    firm: { id: number; name: string };
    rows: Row[];
    total: number;
    truncated: boolean;
    filters: Filters;
    kinds: { value: string; label: string }[];
    members: { id: number; name: string }[];
    cases: { id: number; label: string }[];
    can_manage: boolean;
    today: string;
}

const GROUP_ORDER: Row['group'][] = ['overdue', 'week', 'thirty', 'later', 'closed'];
const selectClass = controlClass;

export default function VencimentosIndex({
    firm,
    rows,
    total,
    truncated,
    filters,
    kinds,
    members,
    cases,
    can_manage,
}: Props) {
    const { status, errors } = usePage<{ status?: string; errors?: Record<string, string> }>().props;
    const toast = typeof status === 'string' ? status : null;
    const [statusFilter, setStatusFilter] = useState(filters.status ?? 'aberta');
    const [kindFilter, setKindFilter] = useState(filters.kind ?? '');
    const [responsibleFilter, setResponsibleFilter] = useState(filters.responsible ?? '');
    const [caseFilter, setCaseFilter] = useState(filters.case ?? '');

    const exportQuery = new URLSearchParams({
        status: statusFilter,
        ...(kindFilter ? { kind: kindFilter } : {}),
        ...(responsibleFilter ? { responsible: responsibleFilter } : {}),
        ...(caseFilter ? { case: caseFilter } : {}),
    });

    const applyFilters = (event: FormEvent) => {
        event.preventDefault();
        const query: Record<string, string> = { status: statusFilter };
        if (kindFilter) query.kind = kindFilter;
        if (responsibleFilter) query.responsible = responsibleFilter;
        if (caseFilter) query.case = caseFilter;
        router.get('/erp/juridico/vencimentos', query, { preserveState: true });
    };

    const grouped = GROUP_ORDER.map((group) => ({ group, items: rows.filter((row) => row.group === group) })).filter(
        (section) => section.items.length > 0,
    );

    return (
        <ErpLayout firmName={firm.name} title={t.title}>
            <Head title={`${t.title} — ActaZ`} />

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}

            <div className="mb-4 flex flex-wrap items-start justify-between gap-4">
                <p className="max-w-3xl text-sm text-slate-600">{t.intro}</p>
                <a
                    href={`/erp/juridico/vencimentos/exportar.csv?${exportQuery.toString()}`}
                    className={buttonClass.secondary}
                >
                    {t.exportCsv}
                </a>
            </div>

            <form
                onSubmit={applyFilters}
                aria-label={t.filters.label}
                className="mb-4 flex flex-wrap items-end gap-3 rounded-xl border border-slate-200 bg-white p-4"
            >
                <div className="flex flex-col gap-1">
                    <label htmlFor="ob-kind" className="text-sm font-medium text-slate-700">
                        {t.filters.kind}
                    </label>
                    <select
                        id="ob-kind"
                        className={selectClass}
                        value={kindFilter}
                        onChange={(e) => setKindFilter(e.target.value)}
                    >
                        <option value="">{t.filters.anyKind}</option>
                        {kinds.map((kind) => (
                            <option key={kind.value} value={kind.value}>
                                {kind.label}
                            </option>
                        ))}
                    </select>
                </div>
                <div className="flex flex-col gap-1">
                    <label htmlFor="ob-responsible" className="text-sm font-medium text-slate-700">
                        {t.filters.responsible}
                    </label>
                    <select
                        id="ob-responsible"
                        className={selectClass}
                        value={responsibleFilter}
                        onChange={(e) => setResponsibleFilter(e.target.value)}
                    >
                        <option value="">{t.filters.anyResponsible}</option>
                        <option value="me">{t.filters.me}</option>
                        <option value="none">{t.filters.none}</option>
                        {members.map((member) => (
                            <option key={member.id} value={String(member.id)}>
                                {member.name}
                            </option>
                        ))}
                    </select>
                </div>
                <div className="flex flex-col gap-1">
                    <label htmlFor="ob-case" className="text-sm font-medium text-slate-700">
                        {t.filters.case}
                    </label>
                    <select
                        id="ob-case"
                        className={selectClass}
                        value={caseFilter}
                        onChange={(e) => setCaseFilter(e.target.value)}
                    >
                        <option value="">{t.filters.anyCase}</option>
                        {cases.map((item) => (
                            <option key={item.id} value={String(item.id)}>
                                {item.label}
                            </option>
                        ))}
                    </select>
                </div>
                <div className="flex flex-col gap-1">
                    <label htmlFor="ob-status" className="text-sm font-medium text-slate-700">
                        {t.filters.status}
                    </label>
                    <select
                        id="ob-status"
                        className={selectClass}
                        value={statusFilter}
                        onChange={(e) => setStatusFilter(e.target.value)}
                    >
                        <option value="aberta">{t.filters.open}</option>
                        <option value="todas">{t.filters.all}</option>
                    </select>
                </div>
                <button type="submit" className={buttonClass.primary}>
                    {t.filters.apply}
                </button>
            </form>

            {can_manage && <CreateForm kinds={kinds} members={members} cases={cases} />}

            {truncated && <p className="mb-3 text-sm text-amber-800">{t.truncated(rows.length, total)}</p>}

            {grouped.length === 0 && (
                <p className="rounded-xl border border-slate-200 bg-white p-6 text-center text-sm text-slate-500">
                    {t.empty}
                </p>
            )}

            {grouped.map((section) => (
                <section key={section.group} aria-labelledby={`group-${section.group}`} className="mb-6">
                    <h2 id={`group-${section.group}`} className="mb-2 text-sm font-semibold text-slate-800">
                        {t.groups[section.group]} ({section.items.length})
                    </h2>
                    <div className="overflow-x-auto rounded-xl border border-slate-200 bg-white">
                        <table className="min-w-full divide-y divide-slate-200 text-sm">
                            <caption className="sr-only">{t.groups[section.group]}</caption>
                            <thead className="bg-slate-50 text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                                <tr>
                                    <th scope="col" className="px-4 py-3">
                                        {t.columns.item}
                                    </th>
                                    <th scope="col" className="px-4 py-3">
                                        {t.columns.due}
                                    </th>
                                    <th scope="col" className="px-4 py-3">
                                        {t.columns.responsible}
                                    </th>
                                    <th scope="col" className="px-4 py-3">
                                        {t.columns.status}
                                    </th>
                                    <th scope="col" className="px-4 py-3">
                                        <span className="sr-only">{t.columns.actions}</span>
                                    </th>
                                </tr>
                            </thead>
                            <tbody className="divide-y divide-slate-200">
                                {section.items.map((row) => (
                                    <ObligationRowView key={row.id} row={row} members={members} />
                                ))}
                            </tbody>
                        </table>
                    </div>
                </section>
            ))}
            {errors && Object.keys(errors).length > 0 && (
                <p role="alert" className="mb-3 text-sm text-red-700">
                    {Object.values(errors).join(' ')}
                </p>
            )}
        </ErpLayout>
    );
}

function ObligationRowView({ row, members }: { row: Row; members: { id: number; name: string }[] }) {
    return (
        <tr id={`obligation-${row.id}`}>
            <td className="px-4 py-3">
                <span className="block font-medium text-slate-900">{row.title}</span>
                <span className="block text-xs text-slate-500">{row.kind_label}</span>
                {row.case_label && <span className="block text-xs text-slate-600">{row.case_label}</span>}
                {row.notes && <span className="mt-1 block text-xs text-slate-600">{row.notes}</span>}
            </td>
            <td className="px-4 py-3 whitespace-nowrap">
                {formatDueDateBR(row.due_on)}
                {row.status === 'aberta' && (
                    <span className="block text-xs text-slate-600">{t.daysText(row.days_until)}</span>
                )}
                {row.snoozed_until && (
                    <span className="block text-xs text-amber-800">
                        {t.snoozedUntil(formatDueDateBR(row.snoozed_until))}
                    </span>
                )}
            </td>
            <td className="px-4 py-3">
                {row.responsible_name ?? <span className="text-amber-800">{t.noResponsibleBadge}</span>}
            </td>
            <td className="px-4 py-3">{t.statusLabel[row.status] ?? row.status}</td>
            <td className="px-4 py-3">
                {row.can_act && <RowActions row={row} />}
                {row.can_reassign && <ReassignForm row={row} members={members} />}
            </td>
        </tr>
    );
}

function RowActions({ row }: { row: Row }) {
    const [open, setOpen] = useState<'cancel' | 'renew' | 'snooze' | null>(null);
    const [reason, setReason] = useState('');
    const [nextDueOn, setNextDueOn] = useState('');
    const [until, setUntil] = useState('');
    const [error, setError] = useState<string | null>(null);
    const base = `/erp/juridico/vencimentos/${row.id}`;
    const revision = String(row.revision);

    const send = (url: string, data: Record<string, string>) => {
        setError(null);
        router.post(url, data, {
            preserveScroll: true,
            onSuccess: () => setOpen(null),
            onError: (errors) => setError(Object.values(errors).join(' ') || t.actions.reasonRequired),
        });
    };

    return (
        <div className="flex flex-col gap-2">
            <div className="flex flex-wrap gap-2">
                <button
                    type="button"
                    className={buttonClass.small}
                    onClick={() => send(`${base}/acao`, { action: 'cumprida', revision })}
                >
                    {t.actions.done}
                </button>
                <button
                    type="button"
                    className={buttonClass.small}
                    onClick={() => setOpen(open === 'renew' ? null : 'renew')}
                >
                    {t.actions.renew}
                </button>
                <button
                    type="button"
                    className={buttonClass.small}
                    onClick={() => setOpen(open === 'snooze' ? null : 'snooze')}
                >
                    {t.actions.snooze}
                </button>
                <button
                    type="button"
                    className={buttonClass.small}
                    onClick={() => setOpen(open === 'cancel' ? null : 'cancel')}
                >
                    {t.actions.cancel}
                </button>
            </div>
            {open === 'renew' && (
                <form
                    className="flex flex-wrap items-end gap-2"
                    onSubmit={(event) => {
                        event.preventDefault();
                        send(`${base}/acao`, { action: 'renovada', revision, next_due_on: nextDueOn });
                    }}
                >
                    {row.recurrence_kind === 'none' && (
                        <label className="flex flex-col text-xs text-slate-700">
                            {t.actions.nextDue}
                            <input
                                type="date"
                                required
                                className={controlClass}
                                value={nextDueOn}
                                onChange={(e) => setNextDueOn(e.target.value)}
                            />
                            <span className="text-slate-500">{t.actions.nextDueHint}</span>
                        </label>
                    )}
                    <button type="submit" className={buttonClass.small}>
                        {t.actions.save}
                    </button>
                </form>
            )}
            {open === 'cancel' && (
                <form
                    className="flex flex-wrap items-end gap-2"
                    onSubmit={(event) => {
                        event.preventDefault();
                        send(`${base}/acao`, { action: 'cancelada', revision, reason });
                    }}
                >
                    <label className="flex flex-col text-xs text-slate-700">
                        {t.actions.reason}
                        <input
                            required
                            maxLength={255}
                            className={controlClass}
                            value={reason}
                            onChange={(e) => setReason(e.target.value)}
                        />
                    </label>
                    <button type="submit" className={buttonClass.small}>
                        {t.actions.cancel}
                    </button>
                </form>
            )}
            {open === 'snooze' && (
                <form
                    className="flex flex-wrap items-end gap-2"
                    onSubmit={(event) => {
                        event.preventDefault();
                        send(`${base}/adiamento`, { revision, until, reason });
                    }}
                >
                    <label className="flex flex-col text-xs text-slate-700">
                        {t.actions.until}
                        <input
                            type="date"
                            required
                            className={controlClass}
                            value={until}
                            onChange={(e) => setUntil(e.target.value)}
                        />
                    </label>
                    <label className="flex flex-col text-xs text-slate-700">
                        {t.actions.reason}
                        <input
                            required
                            maxLength={255}
                            className={controlClass}
                            value={reason}
                            onChange={(e) => setReason(e.target.value)}
                        />
                    </label>
                    <button type="submit" className={buttonClass.small}>
                        {t.actions.save}
                    </button>
                </form>
            )}
            {error && (
                <p role="alert" className="text-xs text-red-700">
                    {error}
                </p>
            )}
        </div>
    );
}

function ReassignForm({ row, members }: { row: Row; members: { id: number; name: string }[] }) {
    const [responsible, setResponsible] = useState(row.responsible_user_id ? String(row.responsible_user_id) : '');
    return (
        <form
            className="mt-2 flex flex-wrap items-end gap-2"
            onSubmit={(event: FormEvent) => {
                event.preventDefault();
                router.post(
                    `/erp/juridico/vencimentos/${row.id}/responsavel`,
                    { revision: String(row.revision), responsible_user_id: responsible },
                    { preserveScroll: true },
                );
            }}
        >
            <label className="flex flex-col text-xs text-slate-700">
                {t.actions.newResponsible}
                <select className={controlClass} value={responsible} onChange={(e) => setResponsible(e.target.value)}>
                    {members.map((member) => (
                        <option key={member.id} value={String(member.id)}>
                            {member.name}
                        </option>
                    ))}
                </select>
            </label>
            <button type="submit" className={buttonClass.small}>
                {t.actions.reassign}
            </button>
        </form>
    );
}

function CreateForm({
    kinds,
    members,
    cases,
}: {
    kinds: { value: string; label: string }[];
    members: { id: number; name: string }[];
    cases: { id: number; label: string }[];
}) {
    const form = useForm({
        kind: kinds[0]?.value ?? 'outro',
        title: '',
        notes: '',
        due_on: '',
        recurrence_kind: 'none',
        recurrence_interval_days: '',
        recurrence_ends_on: '',
        lead_days: '30,15,7,1',
        legal_case_id: '',
        responsible_user_id: '',
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post('/erp/juridico/vencimentos', {
            preserveScroll: true,
            onSuccess: () => form.reset('title', 'notes', 'due_on'),
        });
    };
    return (
        <details className="mb-4 rounded-xl border border-slate-200 bg-white p-4" open>
            <summary className="cursor-pointer text-sm font-semibold text-slate-800">{t.create.heading}</summary>
            <form onSubmit={submit} className="mt-3 grid gap-3 md:grid-cols-2">
                <label className="flex flex-col gap-1 text-sm text-slate-700">
                    {t.create.kind}
                    <select
                        className={controlClass}
                        value={form.data.kind}
                        onChange={(e) => form.setData('kind', e.target.value)}
                    >
                        {kinds.map((kind) => (
                            <option key={kind.value} value={kind.value}>
                                {kind.label}
                            </option>
                        ))}
                    </select>
                </label>
                <label className="flex flex-col gap-1 text-sm text-slate-700">
                    {t.create.title}
                    <input
                        required
                        maxLength={255}
                        placeholder={t.create.titlePlaceholder}
                        className={controlClass}
                        value={form.data.title}
                        onChange={(e) => form.setData('title', e.target.value)}
                    />
                </label>
                <label className="flex flex-col gap-1 text-sm text-slate-700">
                    {t.create.dueOn}
                    <input
                        type="date"
                        required
                        className={controlClass}
                        value={form.data.due_on}
                        onChange={(e) => form.setData('due_on', e.target.value)}
                    />
                </label>
                <label className="flex flex-col gap-1 text-sm text-slate-700">
                    {t.create.recurrence}
                    <select
                        className={controlClass}
                        value={form.data.recurrence_kind}
                        onChange={(e) => form.setData('recurrence_kind', e.target.value)}
                    >
                        <option value="none">{t.create.recurrenceNone}</option>
                        <option value="monthly">{t.create.recurrenceMonthly}</option>
                        <option value="yearly">{t.create.recurrenceYearly}</option>
                        <option value="custom_days">{t.create.recurrenceCustom}</option>
                    </select>
                </label>
                {form.data.recurrence_kind === 'custom_days' && (
                    <label className="flex flex-col gap-1 text-sm text-slate-700">
                        {t.create.interval}
                        <input
                            type="number"
                            min={1}
                            max={3660}
                            required
                            className={controlClass}
                            value={form.data.recurrence_interval_days}
                            onChange={(e) => form.setData('recurrence_interval_days', e.target.value)}
                        />
                    </label>
                )}
                {form.data.recurrence_kind !== 'none' && (
                    <label className="flex flex-col gap-1 text-sm text-slate-700">
                        {t.create.endsOn}
                        <input
                            type="date"
                            className={controlClass}
                            value={form.data.recurrence_ends_on}
                            onChange={(e) => form.setData('recurrence_ends_on', e.target.value)}
                        />
                    </label>
                )}
                <label className="flex flex-col gap-1 text-sm text-slate-700">
                    {t.create.leadDays}
                    <input
                        className={controlClass}
                        value={form.data.lead_days}
                        onChange={(e) => form.setData('lead_days', e.target.value)}
                    />
                </label>
                <label className="flex flex-col gap-1 text-sm text-slate-700">
                    {t.create.case}
                    <select
                        className={controlClass}
                        value={form.data.legal_case_id}
                        onChange={(e) => form.setData('legal_case_id', e.target.value)}
                    >
                        <option value="">{t.create.noCase}</option>
                        {cases.map((item) => (
                            <option key={item.id} value={String(item.id)}>
                                {item.label}
                            </option>
                        ))}
                    </select>
                </label>
                <label className="flex flex-col gap-1 text-sm text-slate-700">
                    {t.create.responsible}
                    <select
                        className={controlClass}
                        value={form.data.responsible_user_id}
                        onChange={(e) => form.setData('responsible_user_id', e.target.value)}
                    >
                        <option value="">{t.create.noResponsible}</option>
                        {members.map((member) => (
                            <option key={member.id} value={String(member.id)}>
                                {member.name}
                            </option>
                        ))}
                    </select>
                </label>
                <label className="flex flex-col gap-1 text-sm text-slate-700 md:col-span-2">
                    {t.create.notes}
                    <textarea
                        maxLength={2000}
                        rows={2}
                        className={controlClass}
                        value={form.data.notes}
                        onChange={(e) => form.setData('notes', e.target.value)}
                    />
                </label>
                <div className="md:col-span-2">
                    <button type="submit" className={buttonClass.primary} disabled={form.processing}>
                        {t.create.submit}
                    </button>
                </div>
            </form>
        </details>
    );
}
