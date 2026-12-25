import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { formatIsoDateBR, formatTimestampBR } from '../../i18n/cases';
import { portalStrings } from '../../i18n/portal';
import { useUploadCheck } from '../../lib/useUploadCheck';
import { Badge, Button } from '../ui';

export interface OwnFileView {
    id: number;
    sent_at: string;
    format: string;
    status_label: string;
}

export interface DocumentRequestView {
    id: number;
    label: string;
    expected_kind_label: string;
    instruction: string | null;
    due_on: string | null;
    status_label: string;
    client_message: string | null;
    can_upload: boolean;
    /** What the client already sent for this request, newest first. */
    own_files: OwnFileView[];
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

/** The client's own files. A plain link, because the answer is a file and not a page. */
function OwnFiles({ req }: { req: DocumentRequestView }) {
    const strings = portalStrings.cases;
    if (req.own_files.length === 0) return null;
    return (
        <div className="mt-4 border-t border-border pt-3">
            <h4 className="text-xs font-medium text-foreground">{strings.ownFilesHeading}</h4>
            <ul className="mt-1 divide-y divide-border">
                {req.own_files.map((file) => (
                    <li
                        key={file.id}
                        className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 py-2 text-sm"
                    >
                        <span className="text-foreground tabular-nums">
                            {strings.ownFileSentAt(formatTimestampBR(file.sent_at), file.format)}
                        </span>
                        <span className="flex items-center gap-3">
                            <span className="text-xs text-foreground-muted">{file.status_label}</span>
                            <a
                                href={`/portal/documentos/${file.id}/download`}
                                aria-label={strings.ownFileDownloadLabel(req.label, formatTimestampBR(file.sent_at))}
                                className="ax-focus-ring rounded-control py-1 font-medium text-foreground underline underline-offset-2 hover:no-underline"
                            >
                                {strings.ownFileDownload}
                            </a>
                        </span>
                    </li>
                ))}
            </ul>
        </div>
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
            <OwnFiles req={req} />
            {req.can_upload && <UploadForm req={req} />}
        </li>
    );
}
