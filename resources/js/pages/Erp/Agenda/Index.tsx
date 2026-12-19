import { Head, router, usePage } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';

import { AgendaFilterForm, initialDraft } from '../../../components/agenda/AgendaFilterForm';
import { AgendaToolbar } from '../../../components/agenda/AgendaToolbar';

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
import { buttonClass } from '../../../components/agenda/ui';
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

type SetDialog = (dialog: Dialog) => void;

interface PeriodProps {
    props: Props;
    visit: (query: Query) => void;
    setDialog: SetDialog;
}

function WeekNav({ props, visit }: Omit<PeriodProps, 'setDialog'>) {
    const { filters, route_area, range, today } = props;
    const go = (week: string) => visit(queryFor(filters, route_area, { week }));
    return (
        <div className="flex gap-2">
            <button type="button" className={buttonClass.small} onClick={() => go(addDays(range.start, -7))}>
                {t.actions.previousWeek}
            </button>
            <button type="button" className={buttonClass.small} onClick={() => go(today)}>
                {t.actions.thisWeek}
            </button>
            <button type="button" className={buttonClass.small} onClick={() => go(addDays(range.start, 7))}>
                {t.actions.nextWeek}
            </button>
        </div>
    );
}

/** Week grid or day list for the selected period. */
function PeriodSection({ props, visit, setDialog }: PeriodProps) {
    const { filters, range, today, items, permissions } = props;
    const viewProps = {
        items,
        start: range.start,
        end: range.end,
        today,
        canManage: permissions.can_manage,
        onEditAppointment: (appointment: AppointmentItem) => setDialog({ type: 'appointment', appointment }),
    };
    return (
        <section aria-labelledby="agenda-period" className="flex flex-col gap-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 id="agenda-period" className="text-sm font-semibold text-foreground tabular-nums">
                    {t.agenda.period(formatPlainDate(range.start), formatPlainDate(range.end))}
                </h2>
                {filters.view === 'week' && <WeekNav props={props} visit={visit} />}
            </div>
            {filters.view === 'week' ? <WeekView {...viewProps} /> : <ListView {...viewProps} />}
        </section>
    );
}

function AgendaDialogs({ props, dialog, setDialog }: { props: Props; dialog: Dialog; setDialog: SetDialog }) {
    const { filters, route_area, members, cases, today, current_user_id, permissions } = props;
    const defaultArea: Area = filters.area === 'all' ? route_area : filters.area;
    const shared = { defaultArea, members, cases, canViewCases: permissions.can_view_cases };
    const onClose = () => setDialog(null);
    if (dialog?.type === 'task') {
        return <TaskDialog key={dialog.task?.id ?? 'new'} task={dialog.task} {...shared} onClose={onClose} />;
    }
    if (dialog?.type === 'appointment') {
        return (
            <AppointmentDialog
                key={dialog.appointment?.id ?? 'new'}
                appointment={dialog.appointment}
                defaultStart={today}
                currentUserId={current_user_id}
                {...shared}
                onClose={onClose}
            />
        );
    }
    return null;
}

function StatusNotice() {
    const { status } = usePage<{ status?: string }>().props;
    if (typeof status !== 'string' || !status) {
        return null;
    }
    return (
        <div
            role="status"
            className="rounded-card border border-success bg-success-subtle px-4 py-3 text-sm text-success-emphasis"
        >
            {status}
        </div>
    );
}

function useAgendaNavigation(props: Props) {
    const { filters, route_area } = props;
    const path = AREA_PATHS[route_area];
    const [draft, setDraft] = useState(() => initialDraft(filters));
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
        const search = new URLSearchParams(queryFor(filters, route_area, { view })).toString();
        return search ? `${path}?${search}` : path;
    };

    return { path, draft, setDraft, visit, applyFilters, viewHref };
}

function AgendaContent({ props, visit, setDialog }: PeriodProps) {
    if (props.filters.view !== 'board') {
        return <PeriodSection props={props} visit={visit} setDialog={setDialog} />;
    }
    return (
        <TaskBoard
            tasks={props.tasks}
            canManage={props.permissions.can_manage}
            onEdit={(task) => setDialog({ type: 'task', task })}
        />
    );
}

export default function AgendaIndex(props: Props) {
    const { firm, filters, members, cases, current_user_id, permissions } = props;
    const nav = useAgendaNavigation(props);
    const [dialog, setDialog] = useState<Dialog>(null);

    return (
        <ErpLayout firmName={firm.name} title={t.title}>
            <Head title={`${t.title} — ActaZ`} />
            <div className="flex flex-col gap-6">
                <StatusNotice />
                <AgendaToolbar
                    currentView={filters.view}
                    viewHref={nav.viewHref}
                    canManage={permissions.can_manage}
                    onNewAppointment={() => setDialog({ type: 'appointment', appointment: null })}
                    onNewTask={() => setDialog({ type: 'task', task: null })}
                />
                <AgendaFilterForm
                    draft={nav.draft}
                    setDraft={nav.setDraft}
                    onSubmit={nav.applyFilters}
                    clearHref={nav.path}
                    members={members}
                    cases={cases}
                    currentUserId={current_user_id}
                    canViewCases={permissions.can_view_cases}
                />
                <AgendaContent props={props} visit={nav.visit} setDialog={setDialog} />
            </div>
            <AgendaDialogs props={props} dialog={dialog} setDialog={setDialog} />
        </ErpLayout>
    );
}
