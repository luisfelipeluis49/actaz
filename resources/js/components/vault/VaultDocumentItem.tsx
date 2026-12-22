import { router } from '@inertiajs/react';
import { useState } from 'react';

import { formatTimestampBR } from '../../i18n/cases';
import { formatVaultSizeBR, vaultPtBR as t } from '../../i18n/vault';
import { Badge, Button, useConfirm } from '../ui';
import { LegalHoldDialog, legalHoldUrl } from './LegalHoldDialog';
import { type DocumentRow, formatDateBR } from './types';
import { VaultTransitionBar, VaultVersionHistory, VaultVersionUpload } from './VaultDocumentPanels';

export type VaultPermissions = { canManage: boolean; canManageLifecycle: boolean };

function DocumentBadges({ document }: { document: DocumentRow }) {
    return (
        <div className="flex flex-wrap items-center gap-2">
            <h3 className="truncate font-medium text-foreground">{document.title}</h3>
            <Badge tone="info">{t.lifecycleLabels[document.lifecycle_state] ?? document.lifecycle_state}</Badge>
            <Badge>v{document.current_version_number}</Badge>
            {document.legal_hold && <Badge tone="warning">{t.legalHoldActive}</Badge>}
            {document.last_integrity_status === 'ok' && <Badge tone="success">{t.integrityOk}</Badge>}
            {document.last_integrity_status === 'corrupted' && <Badge tone="danger">{t.integrityCorrupted}</Badge>}
        </div>
    );
}

function DocumentMeta({ document }: { document: DocumentRow }) {
    if (!document.kind || document.size_bytes === null || !document.created_at) {
        return null;
    }
    const retention = document.retention_ends_on
        ? ` · ${t.retentionEndsOn(formatDateBR(document.retention_ends_on))}`
        : '';
    return (
        <>
            <p className="mt-1 text-sm text-foreground-muted">
                {t.kindLabels[document.kind] ?? t.genericDocument} · {formatVaultSizeBR(document.size_bytes)} ·{' '}
                {formatTimestampBR(document.created_at)}
                {retention}
            </p>
            <p className="mt-1 truncate text-xs text-foreground-muted">
                {document.case_label ?? document.contact_name ?? t.noLinkedRecord}
                {document.uploaded_by ? ` · ${t.sentBy(document.uploaded_by)}` : ''}
            </p>
        </>
    );
}

function DocumentSummary({ document }: { document: DocumentRow }) {
    return (
        <div className="min-w-0">
            <DocumentBadges document={document} />
            <DocumentMeta document={document} />
            {document.document_origin === 'digitalizado' && (
                <p className="mt-1 text-xs text-foreground-muted">
                    Decreto 10.278/2020: {document.digitization_document_type} ·{' '}
                    {document.digitized_at ? formatDateBR(document.digitized_at) : ''} · {document.digitized_by_name} ·{' '}
                    {document.digitization_process}
                </p>
            )}
            {document.sha256 && (
                <p className="mt-1 text-xs break-all text-foreground-muted">{t.sha256(document.sha256)}</p>
            )}
        </div>
    );
}

/** Every change redirects to the unfiltered list: keep the page only when it comes back with errors. */
const VISIT = { preserveState: 'errors', preserveScroll: true } as const;

function HoldAction({ document }: { document: DocumentRow }) {
    const [asking, setAsking] = useState(false);
    const release = () =>
        router.post(legalHoldUrl(document.id), { hold: false, expected_revision: document.revision }, VISIT);
    return (
        <>
            <Button
                size="sm"
                variant="secondary"
                className="text-warning-emphasis"
                onClick={document.legal_hold ? release : () => setAsking(true)}
            >
                {document.legal_hold ? t.toggleLegalHoldOff : t.toggleLegalHoldOn}
            </Button>
            <LegalHoldDialog document={document} open={asking} onClose={() => setAsking(false)} />
        </>
    );
}

function RemoveAction({ document }: { document: DocumentRow }) {
    const confirm = useConfirm();
    const remove = async () => {
        const question = {
            title: t.removeConfirmation(document.title),
            description: t.removeConfirmationDetail,
            confirmLabel: t.remove,
            tone: 'danger' as const,
        };
        if (!(await confirm(question))) return;
        router.delete(`/erp/juridico/documentos/${document.id}`, VISIT);
    };
    return (
        <Button size="sm" variant="ghost" className="text-danger hover:bg-danger-subtle" onClick={remove}>
            {t.remove}
        </Button>
    );
}

function DocumentActions({ document, perms }: { document: DocumentRow; perms: VaultPermissions }) {
    const verify = () => router.post(`/erp/juridico/documentos/${document.id}/verificar-integridade`, {}, VISIT);
    return (
        <div className="flex shrink-0 flex-wrap items-center gap-3">
            <a
                href={`/erp/juridico/documentos/arquivos/${document.id}`}
                className="ax-focus-ring rounded-control text-sm font-semibold text-info-emphasis underline hover:text-foreground"
            >
                {t.download}
            </a>
            <Button size="sm" variant="secondary" onClick={verify}>
                {t.verifyIntegrity}
            </Button>
            {perms.canManageLifecycle && <HoldAction document={document} />}
            {perms.canManage && document.can_delete && <RemoveAction document={document} />}
        </div>
    );
}

export function VaultDocumentItem({ document, perms }: { document: DocumentRow; perms: VaultPermissions }) {
    const canUploadVersion =
        perms.canManage && document.lifecycle_state !== 'retencao' && document.lifecycle_state !== 'descartado';
    return (
        <li className="space-y-3 px-5 py-5">
            <div className="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
                <DocumentSummary document={document} />
                <DocumentActions document={document} perms={perms} />
            </div>
            {perms.canManageLifecycle && document.allowed_transitions.length > 0 && (
                <VaultTransitionBar document={document} />
            )}
            {canUploadVersion && <VaultVersionUpload document={document} />}
            {document.versions.length > 0 && <VaultVersionHistory document={document} canManage={perms.canManage} />}
        </li>
    );
}
