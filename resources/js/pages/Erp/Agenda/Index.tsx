import { Head, router } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import { AgendaFilterBar, useAgendaFilters } from '../../../components/agenda/AgendaFilterBar';
import { AgendaList } from '../../../components/agenda/AgendaList';
import { AgendaActions, AgendaToolbar } from '../../../components/agenda/AgendaToolbar';
import AppointmentDialog from '../../../components/agenda/AppointmentDialog';
import { addDays } from '../../../components/agenda/dates';
import { asItem, ItemDialog } from '../../../components/agenda/ItemDialog';
import { itemsInWords } from '../../../components/agenda/kinds';
import { agendaStrings as t } from '../../../components/agenda/strings';
import TaskBoard from '../../../components/agenda/TaskBoard';
import TaskDialog from '../../../components/agenda/TaskDialog';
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
import { WeekView } from '../../../components/agenda/week/WeekView';
import { FlashStatus } from '../../../components/deadlines/surface';
import { Button, EmptyState, type Filters } from '../../../components/ui';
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

/** What is open over the page. Without a record, the form makes a new one. */
type Open =
    | { form: 'task'; task: TaskCard | null }
    | { form: 'appointment'; appointment: AppointmentItem | null }
    | { form: null; item: AgendaItem };

/** Forms for what is edited here; everything else, and everyone who may only read, gets the facts. */
function openingOf(item: AgendaItem, { tasks, permissions }: Props): Open {
    if (!permissions.can_manage) return { form: null, item };
    if (item.kind === 'appointment') return { form: 'appointment', appointment: item };
    const task = item.kind === 'task' && tasks.find(({ id }) => id === item.id);
    return task ? { form: 'task', task } : { form: null, item };
}

function AgendaDialogs({ props, open, onClose }: { props: Props; open: Open | null; onClose: () => void }) {
    const { filters, route_area, members, cases, today, tasks, current_user_id, permissions } = props;
    if (!open) return null;
    if (open.form === null) {
        const task = tasks.find(({ id }) => open.item.kind === 'task' && id === open.item.id);
        return <ItemDialog item={open.item} task={task} onClose={onClose} />;
    }
    const defaultArea: Area = filters.area === 'all' ? route_area : filters.area;
    const shared = { defaultArea, members, cases, canViewCases: permissions.can_view_cases, onClose };
    if (open.form === 'task') return <TaskDialog key={open.task?.id ?? 'new'} task={open.task} {...shared} />;
    return (
        <AppointmentDialog
            key={open.appointment?.id ?? 'new'}
            appointment={open.appointment}
            defaultStart={today}
            currentUserId={current_user_id}
            {...shared}
        />
    );
}

/** Moving between views and weeks. What was filtered goes along; the week keeps its own days. */
function useAgendaVisits({ filters, route_area, range, today }: Props) {
    const path = AREA_PATHS[route_area];
    const bar = useAgendaFilters(path, route_area, filters);
    const [pending, setPending] = useState<AgendaView | null>(null);

    const visit = (view: AgendaView, week: string | null) => {
        const { area, from, to, ...who } = bar.values;
        const days = view === 'week' ? { week } : { from, to, week };
        const asked = { ...who, ...days, area: area === route_area ? '' : area, view: view === 'board' ? '' : view };
        const query = Object.fromEntries(Object.entries(asked).filter(([, value]) => value)) as Record<string, string>;
        setPending(view);
        router.get(path, query, {
            preserveScroll: true,
            preserveState: true,
            onFinish: ({ interrupted }) => {
                if (!interrupted) setPending(null);
            },
        });
    };
    const onWeek = {
        previous: () => visit('week', addDays(range.start, -7)),
        next: () => visit('week', addDays(range.start, 7)),
        today: () => visit('week', today),
    };
    return { bar, chosen: pending ?? filters.view, choose: (view: AgendaView) => visit(view, filters.week), onWeek };
}

/** "5 em aberto, 1 atrasada, 1 vence hoje" */
function tasksInWords(tasks: TaskCard[], today: string): string {
    const open = tasks.filter(({ status }) => status !== 'done');
    const late = open.filter(({ due_on }) => due_on !== null && due_on < today).length;
    const now = open.filter(({ due_on }) => due_on === today).length;
    return [
        `${open.length} ${t.board.open}`,
        late > 0 && `${late} ${t.board.late(late)}`,
        now > 0 && `${now} ${t.board.today(now)}`,
    ]
        .filter(Boolean)
        .join(', ');
}

function summaryOf({ filters, tasks, items, today }: Props): string {
    if (filters.view === 'board') return tasks.length === 0 ? t.board.none : tasksInWords(tasks, today);
    if (items.length > 0) return itemsInWords(items);
    return filters.view === 'week' ? t.agenda.emptyWeek : t.agenda.empty;
}

function NothingListed({ filters }: { filters: Filters }) {
    const clear = filters.active && (
        <Button variant="secondary" onClick={filters.clear}>
            {t.filters.clear}
        </Button>
    );
    return <EmptyState title={t.agenda.empty} action={clear} />;
}

function AgendaContent({
    props,
    bar,
    onOpen,
}: {
    props: Props;
    bar: Filters;
    onOpen: (open: Open) => void;
}): ReactNode {
    const { filters, tasks, items, range, today, permissions } = props;
    if (filters.view === 'board') {
        return (
            <TaskBoard
                tasks={tasks}
                today={today}
                showArea={filters.area === 'all'}
                canManage={permissions.can_manage}
                onOpen={(task) => onOpen(openingOf(asItem(task), props))}
            />
        );
    }
    const view = { items, ...range, today, onOpen: (item: AgendaItem) => onOpen(openingOf(item, props)) };
    if (filters.view === 'week') return <WeekView {...view} />;
    return items.length === 0 ? <NothingListed filters={bar} /> : <AgendaList {...view} />;
}

export default function AgendaIndex(props: Props) {
    const { firm, filters, range, members, cases, current_user_id, permissions } = props;
    const { bar, chosen, choose, onWeek } = useAgendaVisits(props);
    const [open, setOpen] = useState<Open | null>(null);
    const { view } = filters;
    const actions = (
        <AgendaActions
            canManage={permissions.can_manage}
            onNewAppointment={() => setOpen({ form: 'appointment', appointment: null })}
            onNewTask={() => setOpen({ form: 'task', task: null })}
        />
    );
    const period = view === 'board' ? undefined : { ...range, onWeek: view === 'week' ? onWeek : undefined };

    return (
        <ErpLayout firmName={firm.name} title={t.title} description={summaryOf(props)} actions={actions}>
            <Head title={`${t.title} — ActaZ`} />
            <div className="space-y-4">
                <FlashStatus className="" />
                <AgendaToolbar chosen={chosen} onChoose={choose} period={period} />
                <AgendaFilterBar
                    filters={bar}
                    view={view}
                    members={members}
                    cases={cases}
                    currentUserId={current_user_id}
                    canViewCases={permissions.can_view_cases}
                />
                {/* A view of its own: the last one leaves as the next comes in where it stood. */}
                <div key={view}>
                    <AgendaContent props={props} bar={bar} onOpen={setOpen} />
                </div>
            </div>
            <AgendaDialogs props={props} open={open} onClose={() => setOpen(null)} />
        </ErpLayout>
    );
}
