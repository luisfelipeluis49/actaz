import { router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { formatVaultSizeBR, vaultPtBR as t } from '../../i18n/vault';
import { useUploadCheck } from '../../lib/useUploadCheck';
import { FileInput } from '../law/tools/FileInput';
import { Button, Input } from '../ui';
import { type DocumentRow, xsrfToken } from './types';

export function VaultTransitionBar({ document }: { document: DocumentRow }) {
    const [reason, setReason] = useState('');
    const transition = (toState: string) => {
        router.post(
            `/erp/juridico/documentos/${document.id}/ciclo`,
            {
                to_state: toState,
                expected_revision: document.revision,
                reason: reason || null,
                outside_platform_signed: toState === 'assinado',
            },
            { preserveState: 'errors' },
        );
    };
    return (
        <div className="flex flex-wrap items-center gap-2 rounded-control bg-surface-subtle p-3">
            <Input
                placeholder={t.transitionReasonPlaceholder}
                aria-label={t.transitionReasonPlaceholder}
                value={reason}
                onChange={(e) => setReason(e.target.value)}
                className="h-8 min-w-[220px] flex-1 text-xs"
            />
            {document.allowed_transitions.map((nextState) => (
                <Button key={nextState} size="sm" onClick={() => transition(nextState)}>
                    {t.transitionTo}: {t.lifecycleLabels[nextState] ?? nextState}
                </Button>
            ))}
        </div>
    );
}

function sendVersion(
    document: DocumentRow,
    file: File,
    note: string,
    onHttpException: (r: { status: number }) => false | undefined,
) {
    const data = new FormData();
    data.append('file', file);
    data.append('expected_revision', String(document.revision));
    if (note) {
        data.append('change_note', note);
    }
    router.post(`/erp/juridico/documentos/${document.id}/versoes`, data, {
        forceFormData: true,
        preserveState: 'errors',
        headers: { 'X-XSRF-TOKEN': xsrfToken() },
        onHttpException,
    });
}

export function VaultVersionUpload({ document }: { document: DocumentRow }) {
    const [file, setFile] = useState<File | null>(null);
    const [note, setNote] = useState('');
    const check = useUploadCheck('document');
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (file) sendVersion(document, file, note, check.onHttpException);
    };
    return (
        <form onSubmit={submit} className="flex flex-wrap items-center gap-2 text-xs">
            <FileInput
                accept="application/pdf,image/jpeg,image/png"
                aria-label={t.uploadNewVersion}
                onChange={(e) => setFile(check.take(e.currentTarget))}
                className="w-auto text-xs"
            />
            <Input
                placeholder={t.changeNotePlaceholder}
                aria-label={t.changeNotePlaceholder}
                value={note}
                onChange={(e) => setNote(e.target.value)}
                className="h-8 w-auto text-xs"
            />
            <Button type="submit" size="sm" variant="secondary">
                {t.uploadNewVersion}
            </Button>
            {check.problem && (
                <p role="alert" className="w-full text-sm font-medium text-danger">
                    {check.problem}
                </p>
            )}
        </form>
    );
}

export function VaultVersionHistory({ document, canManage }: { document: DocumentRow; canManage: boolean }) {
    const restore = (versionId: number) =>
        router.post(
            `/erp/juridico/documentos/${document.id}/versoes/${versionId}/restaurar`,
            { expected_revision: document.revision },
            { preserveState: 'errors' },
        );
    return (
        <details className="text-xs text-foreground-muted">
            <summary className="ax-focus-ring cursor-pointer rounded-control font-medium text-foreground">
                {t.versionsTitle} ({document.versions.length})
            </summary>
            <ul className="mt-2 space-y-1 pl-4">
                {document.versions.map((ver) => (
                    <li key={ver.id} className="flex flex-wrap items-center gap-2">
                        <span className="font-semibold">v{ver.version_number}</span>
                        <span className="tabular-nums">{formatVaultSizeBR(ver.size_bytes)}</span>
                        <span className="font-mono">{ver.sha256.slice(0, 12)}…</span>
                        {ver.change_note && <span>— {ver.change_note}</span>}
                        <a
                            href={`/erp/juridico/documentos/${document.id}/versoes/${ver.id}`}
                            className="text-info-emphasis underline"
                        >
                            {t.downloadVersion}
                        </a>
                        {canManage && ver.version_number !== document.current_version_number && (
                            <button
                                type="button"
                                onClick={() => restore(ver.id)}
                                className="ax-focus-ring rounded-control text-info-emphasis underline"
                            >
                                {t.restoreVersion}
                            </button>
                        )}
                    </li>
                ))}
            </ul>
        </details>
    );
}
