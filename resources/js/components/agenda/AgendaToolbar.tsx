import { Link } from '@inertiajs/react';

import { Button, cn } from '../ui';
import { agendaStrings as t } from './strings';
import type { AgendaView } from './types';

interface Props {
    currentView: AgendaView;
    viewHref: (view: AgendaView) => string;
    canManage: boolean;
    onNewAppointment: () => void;
    onNewTask: () => void;
}

function ViewSwitcher({ currentView, viewHref }: Pick<Props, 'currentView' | 'viewHref'>) {
    return (
        <nav aria-label="Visualização" className="inline-flex rounded-control border border-border bg-surface p-1">
            {(Object.keys(t.views) as AgendaView[]).map((view) => (
                <Link
                    key={view}
                    href={viewHref(view)}
                    preserveScroll
                    aria-current={currentView === view ? 'page' : undefined}
                    className={cn(
                        'ax-focus-ring rounded-control px-3 py-1.5 text-sm font-medium',
                        currentView === view
                            ? 'bg-primary text-primary-foreground'
                            : 'text-foreground hover:bg-surface-subtle',
                    )}
                >
                    {t.views[view]}
                </Link>
            ))}
        </nav>
    );
}

/** View switcher (links, so each view keeps its URL) and the create actions. */
export function AgendaToolbar({ currentView, viewHref, canManage, onNewAppointment, onNewTask }: Props) {
    return (
        <div className="flex flex-wrap items-center justify-between gap-3">
            <ViewSwitcher currentView={currentView} viewHref={viewHref} />
            {canManage ? (
                <div className="flex gap-2">
                    <Button variant="secondary" onClick={onNewAppointment}>
                        {t.actions.newAppointment}
                    </Button>
                    <Button onClick={onNewTask}>{t.actions.newTask}</Button>
                </div>
            ) : (
                <p className="text-sm text-foreground-muted">{t.readOnly}</p>
            )}
        </div>
    );
}
