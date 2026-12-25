import { invoicingText as text } from '../../../i18n/invoicing';
import { nfseTaxText } from '../../../i18n/nfse-tax';
import { Badge, type BadgeTone, buttonClasses, Notice } from '../../ui';
import { type Invoice, money, type NfseDocumentSummary } from './invoicing-types';
import {
    forbidsNewNote,
    isConflict,
    isNoteSeen,
    isTestWithoutRecord,
    type NoteContext,
    testNamesNote,
} from './nfse-notes';
import { isActiveProductionNfse } from './InvoicingForms';
import { NfseCancelSection } from './NfseCancelDialog';
import { NfsePreviewSection } from './NfsePreviewDialog';
import { NfseStatusNote } from './NfseStatusNote';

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
    descartada: 'neutral',
    encerrada_sem_nota: 'neutral',
    encerrada_nota_manual: 'neutral',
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
    /* A number the authority named, but not (yet) the firm's own note. */
    const found = isConflict(doc) || isNoteSeen(doc) || doc.status === 'encerrada_conflito';
    const label = isTestWithoutRecord(doc) ? t.testKeepsNothing : (t.statuses[doc.status] ?? doc.status);
    return (
        <div className="flex flex-wrap items-center gap-2 text-xs">
            <Badge tone={nfseTone[doc.status] ?? 'neutral'}>{label}</Badge>
            {doc.nfse_number && <span>{found ? t.foundBadge(doc.nfse_number) : `nº ${doc.nfse_number}`}</span>}
            {doc.environment === 'homologacao' ? (
                <Badge tone="warning">{t.testBadge}</Badge>
            ) : (
                <span className="text-foreground-muted">{t.productionBadge}</span>
            )}
        </div>
    );
}

/** A note in the target environment blocks a new one, except a `preparada` that was never sent. */
function blocksPreview(doc: NfseDocumentSummary | undefined) {
    if (!doc) return false;
    if (forbidsNewNote(doc)) return true;
    if (doc.status === 'preparada') return !doc.is_stale;
    return ['enviando', 'autorizada', 'incerta', 'cancelando'].includes(doc.status);
}

const OPEN = ['preparada', 'enviando', 'incerta', 'nao_localizada', 'cancelando'];

/** The test document that must not disappear behind `doc`: an open one, or one whose answer named a note. */
function testBeside(doc: NfseDocumentSummary | undefined, testDoc: NfseDocumentSummary | undefined) {
    if (!doc || !testDoc || testDoc.id === doc.id) return null;
    const isOpen = doc.environment === 'producao' && OPEN.includes(testDoc.status);
    return isOpen || testNamesNote(testDoc) ? testDoc : null;
}

type TestNoteProps = { doc: NfseDocumentSummary; besideActive: boolean; context: NoteContext };

/** A test note beside a newer or a production one. It never gets the first cancellation or downloads. */
function TestNote({ doc, besideActive, context }: TestNoteProps) {
    return (
        <section aria-label={t.testNoteTitle} className="grid gap-2 border-t border-border pt-2">
            <p className="text-xs font-semibold text-foreground">{t.testNoteTitle}</p>
            <StatusBadges doc={doc} />
            <NfseStatusNote doc={doc} besideProduction={besideActive} {...context} />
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
    const beside = testBeside(doc, testDoc);

    return (
        <div className="grid gap-2">
            {doc && <StatusBadges doc={doc} />}
            {doc && <NfseStatusNote doc={doc} onClosed={onClosed} {...context} />}
            {doc?.differing_total_cents && (
                <Notice tone="warning">{nfseTaxText.differingTotal(money(doc.differing_total_cents))}</Notice>
            )}
            {doc?.differing_iss_cents && (
                <Notice tone="warning">
                    {nfseTaxText.differingIss(money(doc.differing_iss_cents), money(doc.announced_iss_cents ?? '0'))}
                </Notice>
            )}
            {doc && <NfseDownloadLinks invoiceId={invoice.id} doc={doc} />}
            <NfseCancelSection
                invoiceId={invoice.id}
                canCancel={doc?.status === 'autorizada' && canManage}
                onClosed={onClosed}
            />
            {doc && beside && <TestNote doc={beside} besideActive={isActiveProductionNfse(doc)} context={context} />}
            <NfsePreviewSection invoiceId={invoice.id} previous={target} canStart={canStart} onClosed={onClosed} />
        </div>
    );
}
