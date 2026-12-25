import { Head } from '@inertiajs/react';
import { useMemo, useState } from 'react';

import { today } from '../../../components/finance/part-b/dates';
import { ClockIcon } from '../../../components/finance/part-b/icons';
import { EntryDialog } from '../../../components/timesheets/EntryDialog';
import {
    type CaseOption,
    duration,
    type OlderDrafts,
    type TimeEntry,
    totalMinutes,
    weekName,
    weekOf,
} from '../../../components/timesheets/hours';
import { HoursNav } from '../../../components/timesheets/HoursNav';
import { WeekNav } from '../../../components/timesheets/WeekNav';
import { WeekEntries } from '../../../components/timesheets/WeekEntries';
import { WeekStrip } from '../../../components/timesheets/WeekStrip';
import { Button, EmptyState } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

type Props = {
    firm: { name: string };
    cases: CaseOption[];
    entries: TimeEntry[];
    is_admin: boolean;
    /** The Monday of the week on screen. */
    week: string;
    older_drafts: OlderDrafts | null;
};

/** "nesta semana", or "na semana de 14 a 20 de dezembro" for another one. */
const inWeek = (week: string) => (weekOf(week).includes(today()) ? 'nesta semana' : `na ${weekName(week, today())}`);

/** "12h30 nesta semana, 3h00 ainda em rascunho". */
function weekSummary(entries: TimeEntry[], week: string): string {
    if (entries.length === 0) return `Nenhuma hora registrada ${inWeek(week)}`;
    const drafts = totalMinutes(entries.filter(({ status }) => status === 'rascunho'));
    const rest = drafts > 0 ? `${duration(drafts)} ainda em rascunho` : 'tudo enviado para aprovação';
    return `${duration(totalMinutes(entries))} ${inWeek(week)}, ${rest}`;
}

/** The cases of the week come first: a report is most often about one of them. */
function useNamedCases({ entries, cases }: Pick<Props, 'entries' | 'cases'>): CaseOption[] {
    return useMemo(
        () => [...entries.map(({ legal_case_id: id, case_title: title }) => ({ id, title })), ...cases],
        [entries, cases],
    );
}

function NoHours({ week, onAdd }: { week: string; onAdd?: () => void }) {
    return (
        <EmptyState
            icon={<ClockIcon />}
            title={onAdd ? `Nenhuma hora registrada ${inWeek(week)}` : 'Nenhum processo para registrar horas'}
            action={onAdd && <Button onClick={onAdd}>Registrar horas</Button>}
        >
            {onAdd
                ? 'Registre o que fez em cada processo e envie para aprovação.'
                : 'As horas são sempre de um processo ativo que você acompanha.'}
        </EmptyState>
    );
}

/** `date` starts new hours on that day; `entry` changes the ones it names. */
type Task = { date?: string; entry?: TimeEntry } | null;

export default function TimesheetsIndex({ firm, cases, entries, week, older_drafts: older }: Props) {
    const [task, setTask] = useState<Task>(null);
    /* In another week new hours start on its first day, so they show where they were added. */
    const start = weekOf(week).includes(today()) ? today() : week;
    const add = cases.length > 0 ? () => setTask({ date: start }) : undefined;
    return (
        <ErpLayout
            firmName={firm.name}
            title="Horas"
            description={weekSummary(entries, week)}
            actions={add && <Button onClick={add}>Registrar horas</Button>}
        >
            <Head title="Horas · ActaZ" />
            <div className="space-y-6">
                <HoursNav current="mine" cases={useNamedCases({ entries, cases })} />
                <WeekNav week={week} today={today()} older={older} />
                <WeekStrip entries={entries} week={week} today={today()} onAdd={add && ((date) => setTask({ date }))} />
                {entries.length === 0 ? (
                    <NoHours week={week} onAdd={add} />
                ) : (
                    <WeekEntries entries={entries} today={today()} onEdit={(entry) => setTask({ entry })} />
                )}
            </div>
            {task && (
                <EntryDialog {...task} week={week} entries={entries} cases={cases} onClose={() => setTask(null)} />
            )}
        </ErpLayout>
    );
}
