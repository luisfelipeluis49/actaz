import { Badge, Card, CardContent, CardDescription, CardHeader, CardTitle } from '../ui';
import { Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../ui';
import { formatDateTimeBR, outboxCategoryLabels, outboxStatus } from '../../i18n/notifications';
import type { OutboxFailure } from './types';

const MAX_ERROR_LENGTH = 160;

/** Masks e-mail addresses and control characters and caps the length: errors are shown, never trusted. */
export function sanitizeError(error: string | null): string {
    if (!error) return '—';
    const clean = error
        .replace(/[\p{Cc}]+/gu, ' ')
        .replace(/[^\s@<>"']+@[^\s@<>"']+/g, '[e-mail oculto]')
        .replace(/\s+/g, ' ')
        .trim();
    if (!clean) return '—';
    return clean.length > MAX_ERROR_LENGTH ? `${clean.slice(0, MAX_ERROR_LENGTH - 1)}…` : clean;
}

function FailureRow({ failure }: { failure: OutboxFailure }) {
    const status = outboxStatus(failure.status);
    return (
        <TableRow>
            <TableCell>{outboxCategoryLabels[failure.category] ?? 'Outro'}</TableCell>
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

/** Recent e-mail delivery failures from the encrypted outbox (#101). Solid table, never glass. */
export function OutboxFailuresCard({ failures }: { failures: OutboxFailure[] }) {
    if (failures.length === 0) return null;
    return (
        <Card as="section" aria-labelledby="outbox-title">
            <CardHeader>
                <CardTitle as="h2" id="outbox-title">
                    Falhas recentes de envio por e-mail
                </CardTitle>
                <CardDescription>
                    O ActaZ tenta reenviar automaticamente. Os avisos continuam disponíveis no aplicativo.
                </CardDescription>
            </CardHeader>
            <CardContent>
                <Table caption="Falhas recentes de envio por e-mail" captionHidden>
                    <TableHead>
                        <TableRow>
                            <TableHeaderCell>Categoria</TableHeaderCell>
                            <TableHeaderCell>Situação</TableHeaderCell>
                            <TableHeaderCell>Tentativas</TableHeaderCell>
                            <TableHeaderCell>Erro</TableHeaderCell>
                            <TableHeaderCell>Atualizado em</TableHeaderCell>
                        </TableRow>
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
