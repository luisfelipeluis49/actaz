import { Head } from '@inertiajs/react';
import { useMemo, useState } from 'react';

import { today } from '../../../components/finance/part-b/dates';
import { ClockIcon } from '../../../components/finance/part-b/icons';
import { EntryDialog } from '../../../components/timesheets/EntryDialog';
import { type CaseOption, duration, type TimeEntry, totalMinutes } from '../../../components/timesheets/hours';
import { HoursNav } from '../../../components/timesheets/HoursNav';
import { WeekEntries } from '../../../components/timesheets/WeekEntries';
import { WeekStrip } from '../../../components/timesheets/WeekStrip';
import { Button, EmptyState } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

type Props = { firm: { name: string }; cases: CaseOption[]; entries: TimeEntry[]; is_admin: boolean };

/** "12h30 nesta semana, 3h00 ainda em rascunho". */
function weekSummary(entries: TimeEntry[]): string {
    if (entries.length === 0) return 'Nenhuma hora registrada nesta semana';
    const drafts = totalMinutes(entries.filter(({ status }) => status === 'rascunho'));
    const rest = drafts > 0 ? `${duration(drafts)} ainda em rascunho` : 'tudo enviado para aprovação';
    return `${duration(totalMinutes(entries))} nesta semana, ${rest}`;
}

/** The cases of the week come first: a report is most often about one of them. */
function useNamedCases({ entries, cases }: Pick<Props, 'entries' | 'cases'>): CaseOption[] {
    return useMemo(
        () => [...entries.map(({ legal_case_id: id, case_title: title }) => ({ id, title })), ...cases],
        [entries, cases],
    );
}

function NoHours({ onAdd }: { onAdd?: () => void }) {
    return (
        <EmptyState
            icon={<ClockIcon />}
            title={onAdd ? 'Nenhuma hora registrada nesta semana' : 'Nenhum processo para registrar horas'}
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

export default function TimesheetsIndex({ firm, cases, entries }: Props) {
    const [task, setTask] = useState<Task>(null);
    const add = cases.length > 0 ? () => setTask({}) : undefined;
    return (
        <ErpLayout
            firmName={firm.name}
            title="Horas"
            description={weekSummary(entries)}
            actions={add && <Button onClick={add}>Registrar horas</Button>}
        >
            <Head title="Horas · ActaZ" />
            <div className="space-y-6">
                <HoursNav current="mine" cases={useNamedCases({ entries, cases })} />
                <WeekStrip entries={entries} today={today()} onAdd={add && ((date) => setTask({ date }))} />
                {entries.length === 0 ? (
                    <NoHours onAdd={add} />
                ) : (
                    <WeekEntries entries={entries} today={today()} onEdit={(entry) => setTask({ entry })} />
                )}
            </div>
            {task && <EntryDialog {...task} entries={entries} cases={cases} onClose={() => setTask(null)} />}
        </ErpLayout>
    );
}
