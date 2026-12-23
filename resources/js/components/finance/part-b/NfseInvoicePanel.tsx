import { invoicingText as text } from '../../../i18n/invoicing';
import { Badge, type BadgeTone, buttonClasses } from '../../ui';
import type { Invoice, NfseDocumentSummary } from './invoicing-types';
import { NfseCancelSection } from './NfseCancelDialog';
import { NfsePreviewSection } from './NfsePreviewDialog';
import { isConflict, NfseStatusNote } from './NfseStatusNote';

const t = text.nfse;

const nfseTone: Record<string, BadgeTone> = {
    preparada: 'neutral',
    enviando: 'warning',
    autorizada: 'success',
    rejeitada: 'danger',
    incerta: 'warning',
    nao_localizada: 'warning',
    cancelando: 'warning',
    cancelada: 'neutral',
    validada_teste: 'neutral',
    encerrada_conflito: 'neutral',
};

function NfseDownloadLinks({ invoiceId, doc }: { invoiceId: number; doc: NfseDocumentSummary }) {
    if (!['autorizada', 'cancelada', 'cancelando'].includes(doc.status)) {
        return null;
    }
    return (
        <div className="flex flex-wrap gap-2">
            <a
                className={buttonClasses('secondary')}
                href={`/erp/financeiro/faturamento/${invoiceId}/nfse/danfse`}
                target="_blank"
                rel="noreferrer"
            >
                {t.openDanfse}
            </a>
            {doc.has_authorized_xml && (
                <a className={buttonClasses('secondary')} href={`/erp/financeiro/faturamento/${invoiceId}/nfse/xml`}>
                    {t.downloadAuthorizedXml}
                </a>
            )}
        </div>
    );
}

function StatusBadges({ doc }: { doc: NfseDocumentSummary }) {
    /* After a conflict the number on the document is the other system's note, not the firm's. */
    const found = isConflict(doc) || doc.status === 'encerrada_conflito';
    return (
        <div className="flex flex-wrap items-center gap-2 text-xs">
            <Badge tone={nfseTone[doc.status] ?? 'neutral'}>{t.statuses[doc.status] ?? doc.status}</Badge>
            {doc.nfse_number && <span>{found ? t.foundBadge(doc.nfse_number) : `nº ${doc.nfse_number}`}</span>}
            {doc.environment === 'homologacao' ? (
                <Badge tone="warning">{t.testBadge}</Badge>
            ) : (
                <span className="text-foreground-muted">{t.productionBadge}</span>
            )}
        </div>
    );
}

/** A note in the target environment blocks a new one, except a `preparada` whose request died. */
function blocksPreview(doc: NfseDocumentSummary | undefined) {
    if (!doc) return false;
    if (doc.status === 'preparada') return !doc.is_stale;
    return ['enviando', 'autorizada', 'incerta', 'cancelando'].includes(doc.status);
}

const OPEN = ['preparada', 'enviando', 'incerta', 'nao_localizada', 'cancelando'];

/** The server takes the production note first: while that one can be looked up, the test note cannot. */
function serverWouldPickAnother(doc: NfseDocumentSummary) {
    if (doc.invoice_out_of_sync || ['incerta', 'cancelando'].includes(doc.status)) return true;
    return doc.status === 'enviando' && doc.is_stale;
}

type NoteContext = { enabled: boolean; environment: string; canManage: boolean; isAdmin: boolean };

/** A test note still open beside a production one. It never gets cancellation or downloads. */
function TestNote({ doc, actions, context }: { doc: NfseDocumentSummary; actions: boolean; context: NoteContext }) {
    return (
        <section aria-label={t.testNoteTitle} className="grid gap-2 border-t border-border pt-2">
            <p className="text-xs font-semibold text-foreground">{t.testNoteTitle}</p>
            <StatusBadges doc={doc} />
            <NfseStatusNote doc={doc} actions={actions} retry={false} {...context} />
        </section>
    );
}

export function NfseInvoicePanel({
    invoice,
    doc,
    testDoc,
    onClosed,
    ...context
}: NoteContext & {
    invoice: Invoice;
    doc: NfseDocumentSummary | undefined;
    testDoc: NfseDocumentSummary | undefined;
    onClosed: () => void;
}) {
    const { canManage, enabled, environment } = context;
    const target = [doc, testDoc].find((note) => note?.environment === environment);
    const canStart = canManage && invoice.status === 'emitida' && enabled && !blocksPreview(target);
    const beside = doc?.environment === 'producao' && testDoc && OPEN.includes(testDoc.status) ? testDoc : null;

    return (
        <div className="grid gap-2">
            {doc && <StatusBadges doc={doc} />}
            {doc && <NfseStatusNote doc={doc} onClosed={onClosed} {...context} />}
            {doc && <NfseDownloadLinks invoiceId={invoice.id} doc={doc} />}
            <NfseCancelSection
                invoiceId={invoice.id}
                canCancel={doc?.status === 'autorizada' && canManage}
                onClosed={onClosed}
            />
            {doc && beside && <TestNote doc={beside} actions={!serverWouldPickAnother(doc)} context={context} />}
            <NfsePreviewSection invoiceId={invoice.id} previous={target} canStart={canStart} onClosed={onClosed} />
        </div>
    );
}
