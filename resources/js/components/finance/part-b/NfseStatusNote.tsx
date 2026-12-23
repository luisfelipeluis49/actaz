import { router } from '@inertiajs/react';
import { useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { useSingleFlight } from '../../../lib/useSingleFlight';
import { Button, cn, Dialog } from '../../ui';
import type { NfseDocumentSummary } from './invoicing-types';
import { CancelRetry } from './NfseCancelDialog';
import { ConflictResolve } from './NfseConflictDialog';

const t = text.nfse;

type Note = {
    line: string;
    tone?: string;
    action?: 'reload' | 'query' | 'sync' | 'conflict' | 'stuckCancel';
    details?: { label: string; title: string; texts: (string | null)[] };
};

type Context = { enabled: boolean; environment: string; canManage: boolean; isAdmin: boolean };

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

/** The server refuses a lookup in the first two minutes: until then the page is only reloaded. */
function cancellingNote(doc: NfseDocumentSummary): Note {
    if (!doc.is_stale) return { line: t.cancelInFlight, action: 'reload' };
    return explained(t.cancelStuckLine, t.cancelPendingTitle, [t.cancelPendingExplain], 'stuckCancel');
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

export const isConflict = (doc: NfseDocumentSummary | undefined) =>
    doc?.status === 'incerta' && doc.rejection_code === 'CONFLITO_NOTA';

function uncertainNote(doc: NfseDocumentSummary, { isAdmin }: Context): Note {
    if (!isConflict(doc)) {
        return explained(t.uncertainLine, t.uncertainTitle, [doc.rejection_message ?? t.uncertainExplain], 'query');
    }
    const texts = [doc.rejection_message, doc.rejection_guidance];
    const line = isAdmin ? t.conflictLine : t.conflictAskAdmin;
    return explained(line, t.conflictTitle, texts, isAdmin ? 'conflict' : undefined);
}

/** What the cell says about a note: an invoice left behind by an authorized note comes first. */
function noteFor(doc: NfseDocumentSummary, context: Context): Note | undefined {
    if (doc.invoice_out_of_sync && context.canManage) {
        return { line: t.outOfSyncLine, tone: WARNING, action: 'sync' };
    }
    return NOTES[doc.status]?.(doc, context);
}

const NOTES: Record<string, (doc: NfseDocumentSummary, context: Context) => Note> = {
    preparada: preparedNote,
    enviando: sendingNote,
    rejeitada: rejectedNote,
    incerta: uncertainNote,
    encerrada_conflito: (doc) => ({
        line: t.closedConflictLine,
        details: { label: t.details, title: t.statuses.encerrada_conflito, texts: [doc.rejection_guidance] },
    }),
    cancelando: cancellingNote,
    nao_localizada: () => explained(t.notFoundLine, t.notFoundTitle, [t.notFoundExplain]),
    validada_teste: (doc) => ({
        line: t.validatedLine,
        details: { label: t.details, title: t.validatedOnlyTitle, texts: [doc.rejection_message] },
    }),
};

/** The same request both looks a note up and, without any network call, repairs the invoice. */
function QueryButton({ invoiceId, label }: { invoiceId: number; label: string }) {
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
            {label}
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

type ActionProps = {
    doc: NfseDocumentSummary;
    action: Note['action'];
    /** Retrying a cancellation: never for a test note beside a production one. */
    retry: boolean;
    onClosed?: () => void;
};

function NoteAction({ doc, action, retry, onClosed }: ActionProps) {
    if (action === 'reload') {
        return (
            <Button variant="secondary" onClick={() => router.reload()}>
                {t.reload}
            </Button>
        );
    }
    if (action === 'conflict') return <ConflictResolve doc={doc} onClosed={onClosed} />;
    if (action === 'sync') return <QueryButton invoiceId={doc.invoice_id} label={t.updateInvoice} />;
    if (action === 'query') return <QueryButton invoiceId={doc.invoice_id} label={t.queryButton} />;
    if (action !== 'stuckCancel') return null;
    return (
        <>
            <QueryButton invoiceId={doc.invoice_id} label={t.queryButton} />
            {retry && <CancelRetry invoiceId={doc.invoice_id} onClosed={onClosed} />}
        </>
    );
}

type StatusProps = Context & {
    doc: NfseDocumentSummary;
    /** Off when the server would act on another note of this invoice: no button is offered. */
    actions?: boolean;
    retry?: boolean;
    onClosed?: () => void;
};

export function NfseStatusNote({ doc, actions = true, retry = true, onClosed, ...context }: StatusProps) {
    const note = noteFor(doc, context);
    if (!note) return null;
    const hasDetails = note.details?.texts.some(Boolean);
    const allowed = note.action === 'reload' || (actions && context.canManage);
    /* Resolving a conflict is the administrator's, whether or not they also manage finance. */
    const shown = allowed || (actions && note.action === 'conflict');
    return (
        <div className="grid gap-2">
            <p role="status" className={cn('text-xs', note.tone ?? 'text-foreground-muted')}>
                {note.line}
            </p>
            {shown && <NoteAction doc={doc} action={note.action} retry={retry} onClosed={onClosed} />}
            {note.details && hasDetails && <Details {...note.details} />}
        </div>
    );
}
