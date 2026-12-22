import { router } from '@inertiajs/react';
import { useRef, useState } from 'react';

import { shortDate } from '../finance/part-b/dates';
import { staying } from '../finance/part-b/forms/staying';
import { NEXT_ROW, useFocusOnNext } from '../finance/part-b/forms/useFocusOnNext';
import { FLEXIBLE, NameCell } from '../finance/part-b/NameCell';
import {
    Avatar,
    Button,
    DateBlock,
    FilterBar,
    FilterGroup,
    type Filters,
    FilterSelect,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
    useToast,
} from '../ui';
import { duration, HOURS_URL, type TimeEntry, totalMinutes } from './hours';

/** Only administrators are told who worked, so for the others there is nobody to choose. */
const optionsOf = (names: (string | undefined)[]) =>
    [...new Set(names.filter((name) => name !== undefined))]
        .toSorted((a, b) => a.localeCompare(b, 'pt-BR'))
        .map((name) => ({ value: name, label: name }));

export const activityCount = (count: number) => (count === 1 ? '1 atividade' : `${count} atividades`);

export function matchesApproval({ member_name: member, case_title: name }: TimeEntry, { values }: Filters): boolean {
    return (!values.person || member === values.person) && (!values.case || name === values.case);
}

type BarProps = { filters: Filters; entries: TimeEntry[]; shown: TimeEntry[] };

export function ApprovalFilterBar({ filters, entries, shown }: BarProps) {
    const people = optionsOf(entries.map(({ member_name: name }) => name));
    const cases = optionsOf(entries.map(({ case_title: name }) => name));
    const summary = `${duration(totalMinutes(shown))} em ${activityCount(shown.length)}`;
    return (
        <FilterBar label="Filtrar aprovações" filters={filters} summary={summary}>
            <FilterGroup>
                {people.length > 0 && <FilterSelect name="person" label="Pessoa" empty="Todas" options={people} />}
                <FilterSelect name="case" label="Processo" empty="Todos" options={cases} />
            </FilterGroup>
        </FilterBar>
    );
}

function useApprove() {
    const { notify } = useToast();
    const [busy, setBusy] = useState<number | null>(null);
    const approve = ({ id }: TimeEntry) => {
        setBusy(id);
        router.post(
            `${HOURS_URL}/${id}/aprovacao`,
            {},
            {
                ...staying(),
                onError: (errors) =>
                    notify({
                        tone: 'danger',
                        title: 'As horas não foram aprovadas',
                        description: Object.values(errors).join(' '),
                    }),
                onFinish: () => setBusy(null),
            },
        );
    };
    return { approve, busy };
}

function Work({ entry }: { entry: TimeEntry }) {
    const { member_name: name, description } = entry;
    if (!name) {
        return (
            <p className="line-clamp-2 font-medium" title={description}>
                {description}
            </p>
        );
    }
    return (
        <div className="flex items-center gap-3">
            <Avatar name={name} size="md" />
            <div className="min-w-0">
                <p className="truncate font-medium">{name}</p>
                <p className="mt-0.5 line-clamp-2 text-xs text-foreground-muted" title={description}>
                    {description}
                </p>
            </div>
        </div>
    );
}

type RowProps = { entry: TimeEntry; busy: boolean; onApprove: () => void };

function ApprovalRow({ entry, busy, onApprove }: RowProps) {
    const { member_name: member, case_title: name, worked_on: day, minutes, billable } = entry;
    const what = [duration(minutes), member && `de ${member}`, `em ${name}`, `em ${shortDate(day)}`].filter(Boolean);
    return (
        <TableRow>
            <TableCell className="pr-0">
                <DateBlock date={day} />
            </TableCell>
            <NameCell share="w-1/2">
                <Work entry={entry} />
            </NameCell>
            <TableCell className={`w-1/2 ${FLEXIBLE}`}>
                <p className="line-clamp-2" title={name}>
                    {name}
                </p>
            </TableCell>
            <TableCell className="text-right whitespace-nowrap tabular-nums">
                <p className="font-medium">{duration(minutes)}</p>
                {!billable && <p className="mt-0.5 text-xs text-foreground-muted">Não faturável</p>}
            </TableCell>
            <TableCell className="py-2 text-right">
                <Button
                    {...NEXT_ROW}
                    size="sm"
                    variant="secondary"
                    loading={busy}
                    aria-label={`Aprovar ${what.join(' ')}`}
                    onClick={onApprove}
                >
                    Aprovar
                </Button>
            </TableCell>
        </TableRow>
    );
}

/** Hours that wait for a decision, the oldest first. */
export function ApprovalsTable({ entries }: { entries: TimeEntry[] }) {
    const box = useRef<HTMLDivElement>(null);
    const { approve, busy } = useApprove();
    useFocusOnNext(box, entries);
    return (
        <div ref={box}>
            <Table caption="Horas enviadas para aprovação: dia, atividade, processo e duração" captionHidden>
                <TableHead>
                    <tr>
                        <TableHeaderCell className="pr-0">Dia</TableHeaderCell>
                        <TableHeaderCell>Atividade</TableHeaderCell>
                        <TableHeaderCell>Processo</TableHeaderCell>
                        <TableHeaderCell className="text-right">Duração</TableHeaderCell>
                        <TableHeaderCell>
                            <span className="sr-only">Ações</span>
                        </TableHeaderCell>
                    </tr>
                </TableHead>
                <TableBody>
                    {entries.map((entry) => (
                        <ApprovalRow
                            key={entry.id}
                            entry={entry}
                            busy={busy === entry.id}
                            onApprove={() => approve(entry)}
                        />
                    ))}
                </TableBody>
            </Table>
        </div>
    );
}
