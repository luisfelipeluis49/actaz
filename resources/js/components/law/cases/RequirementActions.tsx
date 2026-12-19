import { router, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { Button, Input, Select } from '@/components/ui';

import { documentValidationPtBR as t } from '../../../i18n/documentValidation';
import type { CaseVaultOption, DocumentRequirementView } from '../CaseDocumentRequirements';

function xsrfToken() {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

const fieldLabel = 'block text-xs font-medium text-foreground';

/** Uploads a new file into the vault and links it to the requirement. */
export function UploadForm({ base }: { base: string }) {
    const uploadForm = useForm({ title: '', file: null as File | null });

    const handleUpload = (e: FormEvent) => {
        e.preventDefault();
        uploadForm.post(`${base}/upload`, {
            forceFormData: true,
            preserveScroll: true,
            headers: { 'X-XSRF-TOKEN': xsrfToken() },
            onSuccess: () => uploadForm.reset(),
        });
    };

    return (
        <form onSubmit={handleUpload} className="space-y-2">
            <span className={fieldLabel}>{t.uploadLabel}</span>
            <Input
                aria-label={t.uploadLabel}
                placeholder={t.uploadTitlePlaceholder}
                value={uploadForm.data.title}
                onChange={(e) => uploadForm.setData('title', e.target.value)}
            />
            <div className="flex flex-wrap items-center gap-2">
                <input
                    type="file"
                    accept=".pdf,.jpg,.jpeg,.png"
                    onChange={(e) => uploadForm.setData('file', e.target.files?.[0] ?? null)}
                    className="ax-focus-ring rounded-control text-xs text-foreground"
                />
                <Button type="submit" size="sm" disabled={!uploadForm.data.file || uploadForm.processing}>
                    {t.uploadButton}
                </Button>
            </div>
        </form>
    );
}

/** Links a document already in the case's vault. */
export function AttachForm({ base, vaultDocuments }: { base: string; vaultDocuments: CaseVaultOption[] }) {
    const [attachDocId, setAttachDocId] = useState('');

    const handleAttach = (e: FormEvent) => {
        e.preventDefault();
        if (!attachDocId) return;
        router.post(
            `${base}/vincular`,
            { vault_document_id: Number(attachDocId) },
            { preserveScroll: true, onSuccess: () => setAttachDocId('') },
        );
    };

    return (
        <form onSubmit={handleAttach} className="space-y-2">
            <span className={fieldLabel}>{t.attachLabel}</span>
            <div className="flex gap-2">
                <div className="grow">
                    <Select
                        aria-label={t.attachLabel}
                        value={attachDocId}
                        onChange={(e) => setAttachDocId(e.target.value)}
                        placeholder={t.attachPlaceholder}
                        options={vaultDocuments.map((doc) => ({ value: String(doc.id), label: doc.title }))}
                    />
                </div>
                <Button type="submit" variant="secondary" disabled={!attachDocId}>
                    {t.attachButton}
                </Button>
            </div>
        </form>
    );
}

interface DecisionProps {
    base: string;
    req: DocumentRequirementView;
    onToggleEdit: () => void;
}

function useDecision(base: string, req: DocumentRequirementView) {
    const [notes, setNotes] = useState('');
    const decide = (status: 'validado' | 'recusado') => {
        router.post(
            `${base}/decisao`,
            { status, notes: notes.trim() || null },
            { preserveScroll: true, onSuccess: () => setNotes('') },
        );
    };
    const revalidate = () => router.post(`${base}/validar`, {}, { preserveScroll: true });
    const remove = () => {
        if (window.confirm(t.removeConfirm(req.label))) router.delete(base, { preserveScroll: true });
    };
    return { notes, setNotes, decide, revalidate, remove };
}

/** Human decision (confirm / refuse with notes), re-validation, edit and removal. */
export function DecisionBar({ base, req, onToggleEdit }: DecisionProps) {
    const { notes, setNotes, decide, revalidate, remove } = useDecision(base, req);
    return (
        <div className="flex flex-wrap items-center gap-2">
            <Input
                aria-label={t.notesPlaceholder}
                placeholder={t.notesPlaceholder}
                className="h-8! w-auto! min-w-48 flex-1 text-xs!"
                value={notes}
                onChange={(e) => setNotes(e.target.value)}
            />
            <Button size="sm" onClick={() => decide('validado')}>
                {t.confirmButton}
            </Button>
            <Button variant="danger" size="sm" onClick={() => decide('recusado')}>
                {t.refuseButton}
            </Button>
            {req.vault_document_id && (
                <Button variant="secondary" size="sm" onClick={revalidate}>
                    {t.revalidateButton}
                </Button>
            )}
            <Button variant="secondary" size="sm" onClick={onToggleEdit}>
                {t.editButton}
            </Button>
            <Button variant="ghost" size="sm" className="text-danger" onClick={remove}>
                {t.removeButton}
            </Button>
        </div>
    );
}
