import { Swap } from '../motion';
import { Button, Segmented } from '../ui';
import { periodInWords } from './dates';
import { ChevronIcon } from './icons';
import { agendaStrings as t } from './strings';
import type { AgendaView } from './types';

const VIEWS = (Object.keys(t.views) as AgendaView[]).map((value) => ({ value, label: t.views[value] }));

export type PeriodProps = {
    start: string;
    end: string;
    /** Only the week moves on by itself; the other period comes from the filters. */
    onWeek?: { previous: () => void; next: () => void; today: () => void };
};

function StepButton({ to, label, onClick }: { to: 'left' | 'right'; label: string; onClick: () => void }) {
    return (
        <Button variant="secondary" size="sm" aria-label={label} title={label} onClick={onClick} className="w-8 !px-0">
            <ChevronIcon to={to} />
        </Button>
    );
}

/** Which days are on the screen. The text comes first, so the buttons stay under the pointer as it changes. */
function Period({ start, end, onWeek }: PeriodProps) {
    return (
        <div className="ml-auto flex items-center gap-3">
            <h2 className="text-sm font-semibold whitespace-nowrap text-foreground tabular-nums">
                <Swap value={`${start}-${end}`}>{periodInWords(start, end)}</Swap>
            </h2>
            {onWeek && (
                <div className="flex items-center gap-1.5">
                    <Button variant="secondary" size="sm" onClick={onWeek.today}>
                        {t.actions.thisWeek}
                    </Button>
                    <StepButton to="left" label={t.actions.previousWeek} onClick={onWeek.previous} />
                    <StepButton to="right" label={t.actions.nextWeek} onClick={onWeek.next} />
                </div>
            )}
        </div>
    );
}

type ToolbarProps = {
    /** The view just chosen: the mark moves at once, the content follows. */
    chosen: AgendaView;
    onChoose: (view: AgendaView) => void;
    /** The board has no period of its own. */
    period?: PeriodProps;
};

export function AgendaToolbar({ chosen, onChoose, period }: ToolbarProps) {
    return (
        <div className="flex flex-wrap items-center gap-x-6 gap-y-3">
            <Segmented label={t.viewLabel} value={chosen} options={VIEWS} onChange={onChoose} />
            {period && <Period {...period} />}
        </div>
    );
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
