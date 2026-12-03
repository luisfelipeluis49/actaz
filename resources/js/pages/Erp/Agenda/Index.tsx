import { Head, Link, router, usePage } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';

import AppointmentDialog from '../../../components/agenda/AppointmentDialog';
import { ListView, WeekView } from '../../../components/agenda/AgendaViews';
import TaskBoard from '../../../components/agenda/TaskBoard';
import TaskDialog from '../../../components/agenda/TaskDialog';
import { addDays, formatPlainDate } from '../../../components/agenda/dates';
import { agendaStrings as t } from '../../../components/agenda/strings';
import type {
    AgendaFilters,
    AgendaItem,
    AgendaView,
    AppointmentItem,
    Area,
    CaseOption,
    MemberOption,
    TaskCard,
} from '../../../components/agenda/types';
import { buttonClass, controlClass } from '../../../components/agenda/ui';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    route_area: Area;
    filters: AgendaFilters;
    range: { start: string; end: string };
    today: string;
    tasks: TaskCard[];
    items: AgendaItem[];
    members: MemberOption[];
    cases: CaseOption[];
    current_user_id: number;
    permissions: { can_manage: boolean; can_view_cases: boolean };
}

const AREA_PATHS: Record<Area, string> = {
    crm: '/erp/crm/agenda',
    law: '/erp/juridico/agenda',
    adm: '/erp/adm/agenda',
};

type Query = Record<string, string>;

function queryFor(
    filters: AgendaFilters,
    routeArea: Area,
    overrides: Partial<Record<keyof AgendaFilters, string | null>> = {},
): Query {
    const merged: Record<string, string | number | null> = { ...filters, ...overrides };
    if (merged.area === routeArea) {
        merged.area = null;
    }
    if (merged.view === 'board') {
        merged.view = null;
    }
    return Object.fromEntries(
        Object.entries(merged).filter(
            (entry): entry is [string, string | number] => entry[1] !== null && entry[1] !== '',
        ),
    ) as Query;
}

type Dialog =
    | { type: 'task'; task: TaskCard | null }
    | { type: 'appointment'; appointment: AppointmentItem | null }
    | null;

export default function AgendaIndex({
    firm,
    route_area,
    filters,
    range,
    today,
    tasks,
    items,
    members,
    cases,
    current_user_id,
    permissions,
}: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;
    const path = AREA_PATHS[route_area];
    const [dialog, setDialog] = useState<Dialog>(null);
    const [draft, setDraft] = useState({
        area: filters.area,
        assignee: filters.assignee ?? '',
        from: filters.from ?? '',
        to: filters.to ?? '',
        legal_case_id: filters.legal_case_id ? String(filters.legal_case_id) : '',
    });

    const defaultArea: Area = filters.area === 'all' ? route_area : filters.area;
    const visit = (query: Query) => router.get(path, query, { preserveScroll: true });

    const applyFilters = (e: FormEvent) => {
        e.preventDefault();
        visit(
            queryFor(filters, route_area, {
                area: draft.area,
                assignee: draft.assignee || null,
                from: draft.from || null,
                to: draft.to || null,
                legal_case_id: draft.legal_case_id || null,
            }),
        );
    };

    const viewHref = (view: AgendaView) => {
        const params = new URLSearchParams(queryFor(filters, route_area, { view }));
        const search = params.toString();
        return search ? `${path}?${search}` : path;
    };

    return (
        <ErpLayout firmName={firm.name} title={t.title}>
            <Head title={`${t.title} — ActaZ`} />

            <div className="flex flex-col gap-6">
                {toast && (
                    <div
                        role="status"
                        className="rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                    >
                        {toast}
                    </div>
                )}

                <div className="flex flex-wrap items-center justify-between gap-3">
                    <nav
                        aria-label="Visualização"
                        className="inline-flex rounded-lg border border-slate-200 bg-white p-1"
                    >
                        {(Object.keys(t.views) as AgendaView[]).map((view) => (
                            <Link
                                key={view}
                                href={viewHref(view)}
                                preserveScroll
                                aria-current={filters.view === view ? 'page' : undefined}
                                className={`rounded-md px-3 py-1.5 text-sm font-medium focus-visible:outline-2 focus-visible:outline-indigo-600 ${
                                    filters.view === view
                                        ? 'bg-indigo-600 text-white'
                                        : 'text-slate-700 hover:bg-slate-100'
                                }`}
                            >
                                {t.views[view]}
                            </Link>
                        ))}
                    </nav>
                    {permissions.can_manage ? (
                        <div className="flex gap-2">
                            <button
                                type="button"
                                className={buttonClass.secondary}
                                onClick={() => setDialog({ type: 'appointment', appointment: null })}
                            >
                                {t.actions.newAppointment}
                            </button>
                            <button
                                type="button"
                                className={buttonClass.primary}
                                onClick={() => setDialog({ type: 'task', task: null })}
                            >
                                {t.actions.newTask}
                            </button>
                        </div>
                    ) : (
                        <p className="text-sm text-slate-600">{t.readOnly}</p>
                    )}
                </div>

                <form
                    onSubmit={applyFilters}
                    className="rounded-xl border border-slate-200 bg-white p-4"
                    aria-labelledby="agenda-filters"
                >
                    <h2 id="agenda-filters" className="sr-only">
                        {t.filters.legend}
                    </h2>
                    <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-6">
                        <div className="flex flex-col gap-1">
                            <label htmlFor="filter-area" className="text-xs font-medium text-slate-600">
                                {t.filters.area}
                            </label>
                            <select
                                id="filter-area"
                                className={controlClass}
                                value={draft.area}
                                onChange={(e) => setDraft({ ...draft, area: e.target.value as AgendaFilters['area'] })}
                            >
                                <option value="all">{t.allAreas}</option>
                                {(Object.keys(t.areas) as Area[]).map((area) => (
                                    <option key={area} value={area}>
                                        {t.areas[area]}
                                    </option>
                                ))}
                            </select>
                        </div>
                        <div className="flex flex-col gap-1">
                            <label htmlFor="filter-assignee" className="text-xs font-medium text-slate-600">
                                {t.filters.assignee}
                            </label>
                            <select
                                id="filter-assignee"
                                className={controlClass}
                                value={draft.assignee}
                                onChange={(e) => setDraft({ ...draft, assignee: e.target.value })}
                            >
                                <option value="">{t.filters.everyone}</option>
                                <option value="me">{t.filters.mine}</option>
                                {members
                                    .filter((member) => member.id !== current_user_id)
                                    .map((member) => (
                                        <option key={member.id} value={member.id}>
                                            {member.name}
                                        </option>
                                    ))}
                            </select>
                        </div>
                        <div className="flex flex-col gap-1">
                            <label htmlFor="filter-from" className="text-xs font-medium text-slate-600">
                                {t.filters.from}
                            </label>
                            <input
                                id="filter-from"
                                type="date"
                                className={controlClass}
                                value={draft.from}
                                onChange={(e) => setDraft({ ...draft, from: e.target.value })}
                            />
                        </div>
                        <div className="flex flex-col gap-1">
                            <label htmlFor="filter-to" className="text-xs font-medium text-slate-600">
                                {t.filters.to}
                            </label>
                            <input
                                id="filter-to"
                                type="date"
                                className={controlClass}
                                value={draft.to}
                                onChange={(e) => setDraft({ ...draft, to: e.target.value })}
                            />
                        </div>
                        {permissions.can_view_cases && (
                            <div className="flex flex-col gap-1">
                                <label htmlFor="filter-case" className="text-xs font-medium text-slate-600">
                                    {t.filters.case}
                                </label>
                                <select
                                    id="filter-case"
                                    className={controlClass}
                                    value={draft.legal_case_id}
                                    onChange={(e) => setDraft({ ...draft, legal_case_id: e.target.value })}
                                >
                                    <option value="">{t.filters.anyCase}</option>
                                    {cases.map((legalCase) => (
                                        <option key={legalCase.id} value={legalCase.id}>
                                            {legalCase.case_number ?? legalCase.title}
                                        </option>
                                    ))}
                                </select>
                            </div>
                        )}
                        <div className="flex items-end gap-2">
                            <button type="submit" className={buttonClass.primary}>
                                {t.filters.apply}
                            </button>
                            <Link href={path} className={buttonClass.secondary}>
                                {t.filters.clear}
                            </Link>
                        </div>
                    </div>
                </form>

                {filters.view === 'board' && (
                    <TaskBoard
                        tasks={tasks}
                        canManage={permissions.can_manage}
                        onEdit={(task) => setDialog({ type: 'task', task })}
                    />
                )}

                {filters.view !== 'board' && (
                    <section aria-labelledby="agenda-period" className="flex flex-col gap-3">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <h2 id="agenda-period" className="text-sm font-semibold text-slate-800">
                                {t.agenda.period(formatPlainDate(range.start), formatPlainDate(range.end))}
                            </h2>
                            {filters.view === 'week' && (
                                <div className="flex gap-2">
                                    <button
                                        type="button"
                                        className={buttonClass.small}
                                        onClick={() =>
                                            visit(queryFor(filters, route_area, { week: addDays(range.start, -7) }))
                                        }
                                    >
                                        {t.actions.previousWeek}
                                    </button>
                                    <button
                                        type="button"
                                        className={buttonClass.small}
                                        onClick={() => visit(queryFor(filters, route_area, { week: today }))}
                                    >
                                        {t.actions.thisWeek}
                                    </button>
                                    <button
                                        type="button"
                                        className={buttonClass.small}
                                        onClick={() =>
                                            visit(queryFor(filters, route_area, { week: addDays(range.start, 7) }))
                                        }
                                    >
                                        {t.actions.nextWeek}
                                    </button>
                                </div>
                            )}
                        </div>
                        {filters.view === 'week' ? (
                            <WeekView
                                items={items}
                                start={range.start}
                                end={range.end}
                                today={today}
                                canManage={permissions.can_manage}
                                onEditAppointment={(appointment) => setDialog({ type: 'appointment', appointment })}
                            />
                        ) : (
                            <ListView
                                items={items}
                                start={range.start}
                                end={range.end}
                                today={today}
                                canManage={permissions.can_manage}
                                onEditAppointment={(appointment) => setDialog({ type: 'appointment', appointment })}
                            />
                        )}
                    </section>
                )}
            </div>

            {dialog?.type === 'task' && (
                <TaskDialog
                    key={dialog.task?.id ?? 'new'}
                    task={dialog.task}
                    defaultArea={defaultArea}
                    members={members}
                    cases={cases}
                    canViewCases={permissions.can_view_cases}
                    onClose={() => setDialog(null)}
                />
            )}
            {dialog?.type === 'appointment' && (
                <AppointmentDialog
                    key={dialog.appointment?.id ?? 'new'}
                    appointment={dialog.appointment}
                    defaultArea={defaultArea}
                    defaultStart={today}
                    currentUserId={current_user_id}
                    members={members}
                    cases={cases}
                    canViewCases={permissions.can_view_cases}
                    onClose={() => setDialog(null)}
                />
            )}
        </ErpLayout>
    );
}
