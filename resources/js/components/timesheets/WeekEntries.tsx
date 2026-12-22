import { router } from '@inertiajs/react';
import { Fragment, useState } from 'react';

import { timeEntryStatusLabels as LABELS } from '../../i18n/timesheets';
import { shortDate } from '../finance/part-b/dates';
import { staying } from '../finance/part-b/forms/staying';
import { money } from '../finance/part-b/money';
import { NameCell } from '../finance/part-b/NameCell';
import {
    Badge,
    type BadgeTone,
    Button,
    Menu,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
    useConfirm,
    useToast,
} from '../ui';
import { dayName, duration, HOURS_URL, type TimeEntry, totalMinutes } from './hours';

const TONES: Record<string, BadgeTone> = { enviado: 'info', aprovado: 'success' };

/** What is approved or invoiced no longer changes. */
const isEditable = ({ status }: TimeEntry) => status === 'rascunho' || status === 'enviado';

/** Sending and removing happen at once; a refusal is told, and the row stays. */
function useEntryActions() {
    const { notify } = useToast();
    const confirm = useConfirm();
    const [busy, setBusy] = useState<number | null>(null);
    const options = (failure: string) => ({
        ...staying(),
        onError: (errors: Record<string, string>) =>
            notify({ tone: 'danger', title: failure, description: Object.values(errors).join(' ') }),
        onFinish: () => setBusy(null),
    });
    const send = ({ id }: TimeEntry) => {
        setBusy(id);
        router.post(`${HOURS_URL}/${id}/enviar`, {}, options('As horas não foram enviadas'));
    };
    const remove = async ({ id, minutes, case_title: name, worked_on: day }: TimeEntry) => {
        const agreed = await confirm({
            title: 'Excluir estas horas?',
            description: `${duration(minutes)} em ${name}, em ${shortDate(day)}. Não dá para desfazer.`,
            confirmLabel: 'Excluir horas',
            tone: 'danger',
        });
        if (agreed) router.delete(`${HOURS_URL}/${id}`, options('As horas não foram excluídas'));
    };
    return { send, remove, busy };
}

type RowProps = { entry: TimeEntry; onEdit: (entry: TimeEntry) => void };

function EntryActions({ entry, onEdit }: RowProps) {
    const { send, remove, busy } = useEntryActions();
    const name = `${duration(entry.minutes)} em ${entry.case_title}`;
    return (
        <div className="flex items-center justify-end gap-1">
            {entry.status === 'rascunho' && (
                <Button
                    size="sm"
                    variant="secondary"
                    loading={busy === entry.id}
                    aria-label={`Enviar para aprovação ${name}`}
                    onClick={() => send(entry)}
                >
                    Enviar
                </Button>
            )}
            <Menu
                label={`Ações de ${name}`}
                items={[
                    isEditable(entry) && { label: 'Editar', onSelect: () => onEdit(entry) },
                    isEditable(entry) && {
                        label: 'Excluir',
                        tone: 'danger',
                        separated: true,
                        onSelect: () => void remove(entry),
                    },
                ]}
            />
        </div>
    );
}

function EntryRow({ entry, onEdit }: RowProps) {
    const { case_title: name, description, status, minutes, billable, amount_cents: amount } = entry;
    const note = billable ? amount && money(amount) : 'Não faturável';
    return (
        <TableRow>
            <NameCell>
                <p className="truncate font-medium" title={name}>
                    {name}
                </p>
                <p className="mt-0.5 line-clamp-2 text-xs text-foreground-muted" title={description}>
                    {description}
                </p>
            </NameCell>
            <TableCell>
                <Badge tone={TONES[status] ?? 'neutral'}>{LABELS[status] ?? status}</Badge>
            </TableCell>
            <TableCell className="text-right whitespace-nowrap tabular-nums">
                <p className="font-medium">{duration(minutes)}</p>
                {note && <p className="mt-0.5 text-xs text-foreground-muted">{note}</p>}
            </TableCell>
            <TableCell className="py-2">
                <EntryActions entry={entry} onEdit={onEdit} />
            </TableCell>
        </TableRow>
    );
}

function DayRow({ date, today, minutes }: { date: string; today: string; minutes: number }) {
    const name = dayName(date);
    return (
        <tr className="bg-surface-subtle">
            <th scope="colgroup" colSpan={2} className="px-4 py-2 text-left font-semibold first-letter:uppercase">
                {date === today ? `Hoje, ${name}` : name}
            </th>
            <td className="px-4 py-2 text-right font-semibold tabular-nums">{duration(minutes)}</td>
            <td />
        </tr>
    );
}

type WeekEntriesProps = { entries: TimeEntry[]; today: string; onEdit: (entry: TimeEntry) => void };

/** The week's hours under their days, the latest day first. */
export function WeekEntries({ entries, today, onEdit }: WeekEntriesProps) {
    const days = [...new Set(entries.map(({ worked_on: day }) => day))];
    return (
        <Table caption="Horas da semana por dia: processo, situação e duração" captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>Processo e atividade</TableHeaderCell>
                    <TableHeaderCell>Situação</TableHeaderCell>
                    <TableHeaderCell className="text-right">Duração</TableHeaderCell>
                    <TableHeaderCell>
                        <span className="sr-only">Ações</span>
                    </TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {days.map((date) => {
                    const own = entries.filter(({ worked_on: day }) => day === date);
                    return (
                        <Fragment key={date}>
                            <DayRow date={date} today={today} minutes={totalMinutes(own)} />
                            {own.map((entry) => (
                                <EntryRow key={entry.id} entry={entry} onEdit={onEdit} />
                            ))}
                        </Fragment>
                    );
                })}
            </TableBody>
        </Table>
    );
}
