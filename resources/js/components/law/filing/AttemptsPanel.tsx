import { router } from '@inertiajs/react';
import { useState } from 'react';

import {
    attemptErrorLabel,
    attemptStatusLabels,
    channelLabel,
    formatDateTime,
    shortSha,
    filingText as t,
} from '../../../i18n/filingPackages';
import {
    Badge,
    Button,
    Dialog,
    Table,
    TableBody,
    TableCell,
    TableEmpty,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import { useSubmitOnce } from '../useSubmitOnce';
import { SectionCard } from '../../deadlines/surface';
import type { AttemptView } from './types';

const COLUMNS = [
    t.attempts.when,
    t.attempts.channel,
    t.attempts.actor,
    t.attempts.status,
    t.attempts.error,
    t.attempts.courtNumbers,
    t.attempts.receipt,
];

const ATTEMPT_TONES = { submitted: 'success', failed: 'danger', handoff_required: 'warning' } as const;

function AttemptRow({ attempt }: { attempt: AttemptView }) {
    const tone = ATTEMPT_TONES[attempt.status as keyof typeof ATTEMPT_TONES] ?? 'neutral';
    return (
        <TableRow data-attempt-id={attempt.id}>
            <TableCell className="tabular-nums">{formatDateTime(attempt.created_at)}</TableCell>
            <TableCell>{channelLabel(attempt.filer_channel)}</TableCell>
            <TableCell>{attempt.actor_name ?? t.unknown}</TableCell>
            <TableCell>
                <Badge tone={tone}>{attemptStatusLabels[attempt.status] ?? attempt.status}</Badge>
            </TableCell>
            <TableCell className="text-xs" title={attempt.error_code ?? undefined}>
                {attemptErrorLabel(attempt.error_code)}
            </TableCell>
            <TableCell className="font-mono text-xs tabular-nums" data-attempt="court-numbers">
                {attempt.court_numbers?.join(', ') || t.unknown}
                {attempt.court_filed_at && (
                    <span className="mt-1 block font-sans text-foreground-muted">
                        {t.attempts.courtTime(formatDateTime(attempt.court_filed_at))}
                    </span>
                )}
            </TableCell>
            <TableCell className="font-mono text-xs" title={attempt.receipt_sha256 ?? undefined}>
                {shortSha(attempt.receipt_sha256)}
            </TableCell>
        </TableRow>
    );
}

export function AttemptsPanel({ attempts }: { attempts: AttemptView[] }) {
    return (
        <SectionCard id="filing-attempts" title={t.attempts.title}>
            <Table caption={t.attempts.caption} captionHidden>
                <TableHead>
                    <TableRow>
                        {COLUMNS.map((label) => (
                            <TableHeaderCell key={label}>{label}</TableHeaderCell>
                        ))}
                    </TableRow>
                </TableHead>
                <TableBody>
                    {attempts.length === 0 ? (
                        <TableEmpty colSpan={COLUMNS.length}>{t.attempts.empty}</TableEmpty>
                    ) : (
                        attempts.map((attempt) => <AttemptRow key={attempt.id} attempt={attempt} />)
                    )}
                </TableBody>
            </Table>
        </SectionCard>
    );
}

/** "Cancelar pacote": confirmation dialog posting the current revision (stale tabs get a 409). */
export function CancelPackage({ packageId, revision }: { packageId: number; revision: number }) {
    const [open, setOpen] = useState(false);
    const { submitting, start, finish } = useSubmitOnce();
    const cancel = () => {
        if (!start()) return;
        router.post(
            `/erp/juridico/peticionamento/${packageId}/cancelar`,
            { revision },
            {
                preserveScroll: true,
                onFinish: () => {
                    finish();
                    setOpen(false);
                },
            },
        );
    };
    const footer = (
        <>
            <Button type="button" variant="secondary" onClick={() => setOpen(false)}>
                {t.cancel.keep}
            </Button>
            <Button type="button" variant="danger" onClick={cancel} disabled={submitting} data-filing="cancel-confirm">
                {t.cancel.confirm}
            </Button>
        </>
    );
    return (
        <>
            <Button type="button" variant="secondary" onClick={() => setOpen(true)}>
                {t.cancel.open}
            </Button>
            <Dialog open={open} onClose={() => setOpen(false)} title={t.cancel.title} footer={footer} size="sm">
                <p className="text-sm text-foreground">{t.cancel.description}</p>
            </Dialog>
        </>
    );
}
