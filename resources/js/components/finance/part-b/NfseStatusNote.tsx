import { router } from '@inertiajs/react';
import { useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { useSingleFlight } from '../../../lib/useSingleFlight';
import { Button, cn, Dialog } from '../../ui';
import type { NfseDocumentSummary } from './invoicing-types';
import { allowedActions, type NoteAction, type NoteContext, type NoteDetails, noteFor } from './nfse-notes';
import { CancelRetry } from './NfseCancelDialog';
import { CloseAttempt, DiscardAttempt } from './NfseCloseDialog';
import { ConflictResolve } from './NfseConflictDialog';
import { IssueDateEntry } from './NfseIssueDateDialog';

const t = text.nfse;

/** The same request both looks a note up and, without any network call, repairs the invoice. */
function QueryButton({ doc, label }: { doc: NfseDocumentSummary; label: string }) {
    const { run, sending } = useSingleFlight();
    const query = () =>
        void run((done) =>
            router.post(
                `/erp/financeiro/faturamento/${doc.invoice_id}/nfse/consulta`,
                { document_id: doc.id },
                { preserveScroll: true, preserveState: 'errors', onFinish: done },
            ),
        );
    return (
        <Button variant="secondary" loading={sending} onClick={query}>
            {label}
        </Button>
    );
}

function Details({ label, title, texts }: NoteDetails) {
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

type ActionProps = { doc: NfseDocumentSummary; onClosed?: () => void };

const ACTIONS: Record<NoteAction, (props: ActionProps) => React.ReactNode> = {
    reload: () => (
        <Button variant="secondary" onClick={() => router.reload()}>
            {t.reload}
        </Button>
    ),
    query: ({ doc }) => <QueryButton doc={doc} label={t.queryButton} />,
    sync: ({ doc }) => <QueryButton doc={doc} label={t.updateInvoice} />,
    retryCancel: ({ doc, onClosed }) => <CancelRetry invoiceId={doc.invoice_id} onClosed={onClosed} />,
    discard: DiscardAttempt,
    conflict: ConflictResolve,
    close: CloseAttempt,
    issueDate: IssueDateEntry,
};

type StatusProps = NoteContext & {
    doc: NfseDocumentSummary;
    /** A test note beside an active production one: only what names its own document is offered. */
    besideProduction?: boolean;
    onClosed?: () => void;
};

export function NfseStatusNote({ doc, besideProduction = false, onClosed, ...context }: StatusProps) {
    const note = noteFor(doc, context);
    if (!note) return null;
    const hasDetails = note.details?.texts.some(Boolean);
    return (
        <div className="grid gap-2">
            <p role="status" className={cn('text-xs', note.tone ?? 'text-foreground-muted')}>
                {note.line}
            </p>
            {allowedActions(note, context, besideProduction).map((action) => {
                const Action = ACTIONS[action];
                return <Action key={action} doc={doc} onClosed={onClosed} />;
            })}
            {note.details && hasDetails && <Details {...note.details} />}
        </div>
    );
}
