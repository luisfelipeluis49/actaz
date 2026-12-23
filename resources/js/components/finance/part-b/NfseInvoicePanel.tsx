import { useRef } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { Badge, type BadgeTone, buttonClasses } from '../../ui';
import type { Invoice, NfseDocumentSummary } from './invoicing-types';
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
    return (
        <div className="flex flex-wrap items-center gap-2 text-xs">
            <Badge tone={nfseTone[doc.status] ?? 'neutral'}>{t.statuses[doc.status] ?? doc.status}</Badge>
            {doc.nfse_number && <span>nº {doc.nfse_number}</span>}
            {doc.environment === 'homologacao' ? (
                <Badge tone="warning">{t.testBadge}</Badge>
            ) : (
                <span className="text-foreground-muted">{t.productionBadge}</span>
            )}
        </div>
    );
}

/** A note in the target environment blocks a new one, except a `preparada` whose request died. */
function blocksPreview(doc: NfseDocumentSummary | undefined, environment: string) {
    if (!doc || doc.environment !== environment) return false;
    if (doc.status === 'preparada') return !doc.is_stale;
    return ['enviando', 'autorizada', 'incerta', 'cancelando'].includes(doc.status);
}

/** When the button that opened a dialog is gone, the focus stays in this cell. */
function useFocusFallback() {
    const ref = useRef<HTMLDivElement>(null);
    /* After a moment: the dialog gives the focus back only once React has closed it. */
    const focusCell = () =>
        setTimeout(() => {
            if (document.activeElement === document.body) ref.current?.focus({ preventScroll: true });
        }, 100);
    return { ref, focusCell };
}

export function NfseInvoicePanel({
    invoice,
    doc,
    nfseEnabled,
    nfseEnvironment,
    canManage,
}: {
    invoice: Invoice;
    doc: NfseDocumentSummary | undefined;
    nfseEnabled: boolean;
    nfseEnvironment: 'homologacao' | 'producao';
    canManage: boolean;
}) {
    const { ref, focusCell } = useFocusFallback();
    const canStart = canManage && invoice.status === 'emitida' && nfseEnabled && !blocksPreview(doc, nfseEnvironment);

    return (
        <div ref={ref} tabIndex={-1} className="ax-focus-ring grid gap-2 rounded-control">
            {doc && <StatusBadges doc={doc} />}
            {doc && (
                <NfseStatusNote doc={doc} canManage={canManage} enabled={nfseEnabled} environment={nfseEnvironment} />
            )}
            {doc && <NfseDownloadLinks invoiceId={invoice.id} doc={doc} />}
            <NfseCancelSection
                invoiceId={invoice.id}
                canCancel={doc?.status === 'autorizada' && canManage}
                onClosed={focusCell}
            />
            <NfsePreviewSection invoiceId={invoice.id} previous={doc} canStart={canStart} onClosed={focusCell} />
        </div>
    );
}
