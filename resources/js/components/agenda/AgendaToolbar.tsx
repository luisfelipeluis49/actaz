import { Button, SegmentedLinks } from '../ui';
import { agendaStrings as t } from './strings';
import type { AgendaView } from './types';

/** Board, week or list. Links, so each view keeps its address. */
export function AgendaViewSwitcher({
    currentView,
    viewHref,
}: {
    currentView: AgendaView;
    viewHref: (view: AgendaView) => string;
}) {
    const items = (Object.keys(t.views) as AgendaView[]).map((view) => ({
        href: viewHref(view),
        label: t.views[view],
        current: view === currentView,
    }));
    return <SegmentedLinks label="Visualização" name="agenda-view" items={items} />;
}

export function AgendaActions({
    canManage,
    onNewAppointment,
    onNewTask,
}: {
    canManage: boolean;
    onNewAppointment: () => void;
    onNewTask: () => void;
}) {
    if (!canManage) return <p className="text-sm text-foreground-muted">{t.readOnly}</p>;
    return (
        <>
            <Button variant="secondary" onClick={onNewAppointment}>
                {t.actions.newAppointment}
            </Button>
            <Button onClick={onNewTask}>{t.actions.newTask}</Button>
        </>
    );
}
