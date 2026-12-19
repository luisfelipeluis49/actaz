import { scheduleText } from '../../../i18n/relatorios';
import { Badge, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../../ui';
import { sanitizeError } from '../../notifications/OutboxFailuresCard';
import { formatCivilDate, runStatus, type ScheduleRecipient, type ScheduleRun } from './schedule-format';

/** Recipients, with opted-out members shown in neutral tone and a text tag (not color alone). */
export function RecipientList({ recipients }: { recipients: ScheduleRecipient[] }) {
    return (
        <ul className="flex flex-wrap gap-1.5" aria-label={scheduleText.recipientsLabel}>
            {recipients.map((recipient) => (
                <li key={recipient.user_id}>
                    {recipient.unsubscribed_at === null ? (
                        <Badge tone="info">{recipient.name}</Badge>
                    ) : (
                        <Badge tone="neutral" data-unsubscribed="true">
                            {recipient.name} ({scheduleText.unsubscribedTag})
                        </Badge>
                    )}
                </li>
            ))}
        </ul>
    );
}

function RunRow({ run }: { run: ScheduleRun }) {
    const status = runStatus(run.status);
    return (
        <TableRow>
            <th scope="row" className="px-4 py-3 text-left align-top font-normal whitespace-nowrap tabular-nums">
                {formatCivilDate(run.run_for_date)}
            </th>
            <TableCell>
                <Badge tone={status.tone}>{status.label}</Badge>
            </TableCell>
            <TableCell className="tabular-nums">{run.recipients_enqueued}</TableCell>
            <TableCell className="tabular-nums">{run.recipients_skipped}</TableCell>
            <TableCell className="max-w-xs break-words text-foreground-muted">
                {sanitizeError(run.last_error)}
            </TableCell>
        </TableRow>
    );
}

/** Recent executions of one schedule: always a solid table. */
export function RunHistory({ name, runs }: { name: string; runs: ScheduleRun[] }) {
    if (runs.length === 0) {
        return <p className="text-sm text-foreground-muted">{scheduleText.runsEmpty}</p>;
    }
    return (
        <Table caption={scheduleText.runsTitle(name)} captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>{scheduleText.runDate}</TableHeaderCell>
                    <TableHeaderCell>{scheduleText.runStatus}</TableHeaderCell>
                    <TableHeaderCell>{scheduleText.runEnqueued}</TableHeaderCell>
                    <TableHeaderCell>{scheduleText.runSkipped}</TableHeaderCell>
                    <TableHeaderCell>{scheduleText.runError}</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {runs.map((run) => (
                    <RunRow key={run.id} run={run} />
                ))}
            </TableBody>
        </Table>
    );
}
