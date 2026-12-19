import { formatDateTimeBR, outboxStatus } from '../../../i18n/notifications';
import { scheduleText } from '../../../i18n/relatorios';
import {
    Badge,
    Card,
    CardContent,
    CardDescription,
    CardHeader,
    CardTitle,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import { sanitizeError } from '../../notifications/OutboxFailuresCard';
import type { ScheduleOutboxFailure } from './schedule-format';

const columns = scheduleText.failureColumns;

function FailureRow({ failure }: { failure: ScheduleOutboxFailure }) {
    const status = outboxStatus(failure.status);
    return (
        <TableRow>
            <TableCell>
                <Badge tone={status.tone}>{status.label}</Badge>
            </TableCell>
            <TableCell className="tabular-nums">
                {failure.attempts}/{failure.max_attempts}
            </TableCell>
            <TableCell className="max-w-xs break-words text-foreground-muted">
                {sanitizeError(failure.last_error)}
            </TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">{formatDateTimeBR(failure.updated_at)}</TableCell>
        </TableRow>
    );
}

/** Scheduled-report e-mails the outbox could not deliver. Solid card and table; hidden when empty. */
export function ScheduleOutboxFailures({ failures }: { failures: ScheduleOutboxFailure[] }) {
    if (failures.length === 0) return null;
    return (
        <Card as="section" aria-labelledby="agendamentos-falhas" data-schedule="failures">
            <CardHeader>
                <CardTitle as="h3" id="agendamentos-falhas">
                    {scheduleText.failuresTitle}
                </CardTitle>
                <CardDescription>{scheduleText.failuresIntro}</CardDescription>
            </CardHeader>
            <CardContent>
                <Table caption={scheduleText.failuresTitle} captionHidden>
                    <TableHead>
                        <tr>
                            <TableHeaderCell>{columns.status}</TableHeaderCell>
                            <TableHeaderCell>{columns.attempts}</TableHeaderCell>
                            <TableHeaderCell>{columns.error}</TableHeaderCell>
                            <TableHeaderCell>{columns.updated}</TableHeaderCell>
                        </tr>
                    </TableHead>
                    <TableBody>
                        {failures.map((failure) => (
                            <FailureRow key={failure.id} failure={failure} />
                        ))}
                    </TableBody>
                </Table>
            </CardContent>
        </Card>
    );
}
