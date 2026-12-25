import { type RefObject, useRef, useState } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { Button, Dialog, Notice } from '../../ui';
import type { NfseDocumentSummary, NfsePreview } from './invoicing-types';
import { resendOf } from './nfse-resend';
import { NfseNoteQuestions } from './NfseNoteQuestions';
import { PreviewAmounts, PreviewFacts, PreviewFeeSplit } from './NfsePreviewFields';
import { PurchaseFields } from './NfsePurchaseFields';
import { ClientDetailsSection, TakerDocumentForm } from './NfseTakerForm';
import { type PreviewState, useNfsePreview } from './useNfsePreview';

const t = text.nfse;

function isValidateOnly(preview: NfsePreview) {
    return preview.environment === 'homologacao' && preview.test_mode_capability === 'validate_only';
}

function confirmLabel(preview: NfsePreview | null, previous: NfseDocumentSummary | undefined) {
    if (!preview) return t.confirmIssue;
    if (isValidateOnly(preview)) return t.confirmValidateOnly;
    return resendOf(preview, previous)?.button ?? t.confirmIssue;
}

function PreviewWarnings({ preview, errors }: { preview: NfsePreview | null; errors: string[] }) {
    const notes = preview?.withholding_notes ?? [];
    return (
        <>
            {preview?.environment === 'homologacao' && (
                <Notice tone="warning">
                    <p className="font-semibold">{t.homologacaoBanner}</p>
                    {isValidateOnly(preview) && <p className="mt-1">{t.validateOnlyNotice}</p>}
                </Notice>
            )}
            {notes.length > 0 && (
                <Notice tone="info" role="status">
                    {notes.map((note) => (
                        <p key={note}>{note}</p>
                    ))}
                </Notice>
            )}
            {preview?.public_body_payer && notes.length === 0 && (
                <Notice tone="warning" role="status">
                    {text.publicPayerClientNotice}
                </Notice>
            )}
            {errors.length > 0 && (
                <Notice tone="danger" role="alert">
                    {errors.map((error) => (
                        <p key={error}>{error}</p>
                    ))}
                </Notice>
            )}
        </>
    );
}

function BlockingIssues({ issues }: { issues: string[] }) {
    if (issues.length === 0) return null;
    return (
        <Notice tone="danger" role="alert">
            <ul className="list-disc pl-4">
                {issues.map((issue) => (
                    <li key={issue}>{issue}</li>
                ))}
            </ul>
        </Notice>
    );
}

type BodyProps = Previous & { invoiceId: number; state: PreviewState; topRef: RefObject<HTMLDivElement | null> };

type Previous = { previous: NfseDocumentSummary | undefined };

type BodyContentProps = Previous & {
    invoiceId: number;
    preview: NfsePreview;
    state: PreviewState;
    onSaved: () => void;
};

function PreviewContent({ invoiceId, preview, previous, state, onSaved }: BodyContentProps) {
    const resend = resendOf(preview, previous);
    return (
        <>
            {resend && <p className="text-sm font-medium">{resend.notice}</p>}
            <BlockingIssues issues={preview.blocking_issues} />
            <NfseNoteQuestions preview={preview} state={state} />
            <PreviewAmounts preview={preview} />
            {preview.fee_split && <PreviewFeeSplit split={preview.fee_split} invoiceNet={preview.net_cents} />}
            {!preview.taker_document_masked && <TakerDocumentForm invoiceId={invoiceId} onSaved={onSaved} />}
            {preview.client_details && (
                <ClientDetailsSection
                    invoiceId={invoiceId}
                    details={preview.client_details}
                    questions={preview.client_questions}
                    onSaved={onSaved}
                />
            )}
            {preview.client_questions.purchase && (
                <PurchaseFields purchase={state.purchase} onChange={state.setPurchase} />
            )}
            <PreviewFacts preview={preview} />
        </>
    );
}

function PreviewBody({ invoiceId, previous, state, topRef }: BodyProps) {
    const { preview, loading, loadError, serverErrors, load } = state;
    /* The taker form goes away once saved: the focus goes to the top of the refreshed preview. */
    const reloadAfterSave = () => void load().then(() => topRef.current?.focus());
    return (
        <div ref={topRef} tabIndex={-1} className="grid gap-4 outline-none">
            <PreviewWarnings preview={preview} errors={serverErrors} />
            {(loading || state.sending) && (
                <p role="status" className="text-sm text-foreground-muted">
                    {state.sending ? t.issuing : t.loadingPreview}
                </p>
            )}
            {loadError && (
                <Notice
                    tone="danger"
                    role="alert"
                    action={
                        <Button variant="secondary" size="sm" onClick={() => void load()}>
                            {t.retryPreview}
                        </Button>
                    }
                >
                    {loadError}
                </Notice>
            )}
            {preview && (
                <PreviewContent
                    invoiceId={invoiceId}
                    preview={preview}
                    previous={previous}
                    state={state}
                    onSaved={reloadAfterSave}
                />
            )}
        </div>
    );
}

function PreviewFooter({ previous, state, onClose }: Previous & { state: PreviewState; onClose: () => void }) {
    const { preview, current, sending, confirm } = state;
    return (
        <>
            <Button variant="secondary" onClick={onClose} disabled={sending}>
                {t.hidePreview}
            </Button>
            <Button
                loading={sending}
                loadingLabel={t.issuing}
                disabled={!sending && !(current && preview?.can_issue)}
                onClick={confirm}
            >
                {confirmLabel(preview, previous)}
            </Button>
        </>
    );
}

type PreviewDialogProps = Previous & { invoiceId: number; open: boolean; state: PreviewState; onClose: () => void };

function PreviewDialog({ invoiceId, previous, open, state, onClose }: PreviewDialogProps) {
    const topRef = useRef<HTMLDivElement>(null);
    return (
        <Dialog
            open={open}
            onClose={onClose}
            busy={state.sending}
            closeOnBackdrop={false}
            title={t.previewTitle}
            description={t.previewNotice}
            footer={<PreviewFooter previous={previous} state={state} onClose={onClose} />}
        >
            <PreviewBody invoiceId={invoiceId} previous={previous} state={state} topRef={topRef} />
        </Dialog>
    );
}

/** The trigger stays mounted apart from the dialog: a status change must not take an open preview away. */
export function NfsePreviewSection({
    invoiceId,
    previous,
    canStart,
    onClosed,
}: Previous & {
    invoiceId: number;
    canStart: boolean;
    onClosed: () => void;
}) {
    const [open, setOpen] = useState(false);
    const close = () => {
        setOpen(false);
        state.reset();
        onClosed();
    };
    const state = useNfsePreview(invoiceId, close);
    const start = () => {
        setOpen(true);
        void state.load();
    };
    return (
        <>
            {canStart && (
                <Button variant="secondary" onClick={start}>
                    {t.previewButton}
                </Button>
            )}
            <PreviewDialog invoiceId={invoiceId} previous={previous} open={open} state={state} onClose={close} />
        </>
    );
}
