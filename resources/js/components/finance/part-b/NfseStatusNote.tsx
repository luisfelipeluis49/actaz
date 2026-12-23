import { router } from '@inertiajs/react';
import { useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { useSingleFlight } from '../../../lib/useSingleFlight';
import { Button, cn, Dialog } from '../../ui';
import type { NfseDocumentSummary } from './invoicing-types';

const t = text.nfse;

type Note = {
    line: string;
    tone?: string;
    action?: 'reload' | 'query';
    details?: { label: string; title: string; texts: (string | null)[] };
};

type Context = { enabled: boolean; environment: string };

const WARNING = 'text-warning-emphasis';

function preparedNote(doc: NfseDocumentSummary, { enabled, environment }: Context): Note {
    if (!doc.is_stale) return { line: t.inFlight, action: 'reload' };
    if (!enabled) return { line: t.interruptedDisabled, tone: WARNING };
    return { line: doc.environment === environment ? t.interruptedResume : t.interrupted, tone: WARNING };
}

function sendingNote(doc: NfseDocumentSummary): Note {
    if (!doc.is_stale) return { line: t.inFlight, action: 'reload' };
    return { line: t.unknownResult, tone: WARNING, action: 'query' };
}

function rejectedNote(doc: NfseDocumentSummary): Note {
    const guidance = doc.rejection_guidance ? `${t.rejectionFix}: ${doc.rejection_guidance}` : null;
    const title = t.rejectedLine(doc.rejection_code);
    return {
        line: title,
        tone: 'text-danger-emphasis',
        details: { label: t.rejectionDetails, title, texts: [doc.rejection_message, guidance] },
    };
}

/** A short line for the table cell; the long explanation opens in a dialog. */
function explained(line: string, title: string, texts: (string | null)[], action?: Note['action']): Note {
    return { line, tone: WARNING, action, details: { label: t.details, title, texts } };
}

const NOTES: Record<string, (doc: NfseDocumentSummary, context: Context) => Note> = {
    preparada: preparedNote,
    enviando: sendingNote,
    rejeitada: rejectedNote,
    incerta: (doc) =>
        explained(t.uncertainLine, t.uncertainTitle, [doc.rejection_message ?? t.uncertainExplain], 'query'),
    cancelando: () => explained(t.cancelPendingLine, t.cancelPendingTitle, [t.cancelPendingExplain], 'query'),
    nao_localizada: () => explained(t.notFoundLine, t.notFoundTitle, [t.notFoundExplain]),
    validada_teste: (doc) => ({
        line: t.validatedLine,
        details: { label: t.details, title: t.validatedOnlyTitle, texts: [doc.rejection_message] },
    }),
};

function QueryButton({ invoiceId }: { invoiceId: number }) {
    const { run, sending } = useSingleFlight();
    const query = () =>
        void run((done) =>
            router.post(
                `/erp/financeiro/faturamento/${invoiceId}/nfse/consulta`,
                {},
                { preserveScroll: true, preserveState: 'errors', onFinish: done },
            ),
        );
    return (
        <Button variant="secondary" loading={sending} onClick={query}>
            {t.queryButton}
        </Button>
    );
}

function Details({ label, title, texts }: NonNullable<Note['details']>) {
    const [open, setOpen] = useState(false);
    const close = () => setOpen(false);
    const footer = (
        <Button variant="secondary" onClick={close}>
            {t.closeDetails}
        </Button>
    );
    return (
        <>
            <Button variant="ghost" onClick={() => setOpen(true)}>
                {label}
            </Button>
            <Dialog open={open} onClose={close} title={title} footer={footer}>
                <div className="grid gap-2 text-sm text-foreground">
                    {texts.filter(Boolean).map((paragraph) => (
                        <p key={paragraph}>{paragraph}</p>
                    ))}
                </div>
            </Dialog>
        </>
    );
}

export function NfseStatusNote({
    doc,
    canManage,
    ...context
}: { doc: NfseDocumentSummary; canManage: boolean } & Context) {
    const note = NOTES[doc.status]?.(doc, context);
    if (!note) return null;
    const hasDetails = note.details?.texts.some(Boolean);
    return (
        <div className="grid gap-2">
            <p role="status" className={cn('text-xs', note.tone ?? 'text-foreground-muted')}>
                {note.line}
            </p>
            {note.action === 'reload' && (
                <Button variant="secondary" onClick={() => router.reload()}>
                    {t.reload}
                </Button>
            )}
            {note.action === 'query' && canManage && <QueryButton invoiceId={doc.invoice_id} />}
            {note.details && hasDetails && <Details {...note.details} />}
        </div>
    );
}
