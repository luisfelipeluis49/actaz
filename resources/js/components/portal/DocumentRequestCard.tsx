import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { formatIsoDateBR } from '../../i18n/cases';
import { portalStrings } from '../../i18n/portal';
import { useUploadCheck } from '../../lib/useUploadCheck';
import { Badge, Button } from '../ui';

export interface DocumentRequestView {
    id: number;
    label: string;
    expected_kind_label: string;
    instruction: string | null;
    due_on: string | null;
    status_label: string;
    client_message: string | null;
    can_upload: boolean;
}

const FILE_INPUT =
    'ax-focus-ring block rounded-control text-xs text-foreground file:mr-3 file:rounded-control file:border file:border-border-strong file:bg-surface file:px-3 file:py-1.5 file:text-xs file:font-medium file:text-foreground hover:file:bg-surface-subtle';

function UploadForm({ req }: { req: DocumentRequestView }) {
    const form = useForm<{ file: File | null }>({ file: null });
    const check = useUploadCheck('document');
    const error = check.problem ?? form.errors.file;

    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.post(`/portal/solicitacoes/${req.id}/upload`, {
            forceFormData: true,
            preserveScroll: true,
            onHttpException: check.onHttpException,
            onSuccess: () => form.reset(),
        });
    };

    return (
        <form onSubmit={submit} className="mt-4 space-y-2 border-t border-border pt-3">
            <label htmlFor={`portal-upload-${req.id}`} className="block text-xs font-medium text-foreground">
                {portalStrings.cases.uploadLabel}
            </label>
            <div className="flex flex-wrap items-center gap-3">
                <input
                    id={`portal-upload-${req.id}`}
                    type="file"
                    accept=".pdf,.jpg,.jpeg,.png,application/pdf,image/jpeg,image/png"
                    onChange={(e) => form.setData('file', check.take(e.target))}
                    className={FILE_INPUT}
                />
                <Button type="submit" size="sm" disabled={form.processing || !form.data.file}>
                    {form.processing ? portalStrings.cases.uploadSubmitting : portalStrings.cases.uploadSubmit}
                </Button>
            </div>
            {error && (
                <p className="text-xs font-medium text-danger" role="alert">
                    {error}
                </p>
            )}
        </form>
    );
}

/** A document the firm asked the client for, with the upload form while it is open. Solid. */
export function DocumentRequestCard({ req }: { req: DocumentRequestView }) {
    return (
        <li className="rounded-card border border-border bg-surface p-4">
            <div className="flex flex-wrap items-start justify-between gap-2">
                <div>
                    <h3 className="text-sm font-semibold text-foreground">{req.label}</h3>
                    <p className="text-xs text-foreground-muted">{req.expected_kind_label}</p>
                </div>
                <Badge>{req.status_label}</Badge>
            </div>
            {req.instruction && <p className="mt-2 text-sm text-foreground">{req.instruction}</p>}
            {req.due_on && (
                <p className="mt-1 text-xs text-foreground-muted tabular-nums">
                    {portalStrings.cases.dueOn}: {formatIsoDateBR(req.due_on)}
                </p>
            )}
            {req.client_message && (
                <p className="mt-2 rounded-control border border-warning bg-warning-subtle px-3 py-2 text-sm text-warning-emphasis">
                    {req.client_message}
                </p>
            )}
            {req.can_upload && <UploadForm req={req} />}
        </li>
    );
}
