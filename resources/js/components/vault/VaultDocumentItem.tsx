import { router } from '@inertiajs/react';

import { formatTimestampBR } from '../../i18n/cases';
import { formatVaultSizeBR, vaultPtBR as t } from '../../i18n/vault';
import { Badge, Button } from '../ui';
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

function toggleHold(doc: DocumentRow) {
    const url = `/erp/juridico/documentos/${doc.id}/bloqueio-legal`;
    if (doc.legal_hold) {
        router.post(url, { hold: false, expected_revision: doc.revision });
        return;
    }
    const reason = window.prompt(t.legalHoldReasonPrompt);
    if (!reason?.trim()) return;
    router.post(url, { hold: true, expected_revision: doc.revision, reason: reason.trim() });
}

function remove(doc: DocumentRow) {
    if (window.confirm(t.removeConfirmation(doc.title))) {
        router.delete(`/erp/juridico/documentos/${doc.id}`);
    }
}

function DocumentActions({ document, perms }: { document: DocumentRow; perms: VaultPermissions }) {
    return (
        <div className="flex shrink-0 flex-wrap items-center gap-3">
            <a
                href={`/erp/juridico/documentos/arquivos/${document.id}`}
                className="ax-focus-ring rounded-control text-sm font-semibold text-info-emphasis underline hover:text-foreground"
            >
                {t.download}
            </a>
            <Button
                size="sm"
                variant="secondary"
                onClick={() => router.post(`/erp/juridico/documentos/${document.id}/verificar-integridade`)}
            >
                {t.verifyIntegrity}
            </Button>
            {perms.canManageLifecycle && (
                <Button
                    size="sm"
                    variant="secondary"
                    className="text-warning-emphasis"
                    onClick={() => toggleHold(document)}
                >
                    {document.legal_hold ? t.toggleLegalHoldOff : t.toggleLegalHoldOn}
                </Button>
            )}
            {perms.canManage && document.can_delete && (
                <Button
                    size="sm"
                    variant="ghost"
                    className="text-danger hover:bg-danger-subtle"
                    onClick={() => remove(document)}
                >
                    {t.remove}
                </Button>
            )}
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
